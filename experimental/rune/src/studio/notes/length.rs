//! Exact tick entry adapted from WI-LENGTH-58. A draft targets one immutable
//! placement and selection, never whichever note is current on submit.
use super::*;
use rune::{TextEdit, TextStyle};

struct Target {
    clip: Weak<Clip>,
    revision: u64,
    group: Vec<usize>,
    max: i64,
}

impl Target {
    fn resolve(&self, s: &Studio) -> Option<Arc<Clip>> {
        let clip = current(s)?;
        (s.song.ctl.document_revision() == self.revision
            && Arc::ptr_eq(clip, &self.clip.upgrade()?)
            && batch::indices(s, clip) == self.group)
            .then(|| clip.clone())
    }
}

#[derive(Default)]
pub(super) struct Entry {
    edit: TextEdit,
    target: Option<Target>,
    error: bool,
    message: String,
}

pub(super) fn cancel(s: &mut Studio) {
    let entry = &mut s.notes.length;
    if entry.target.take().is_some() && s.notice == entry.message {
        s.notice.clear();
    }
}

pub(super) fn open(s: &mut Studio, tx: &mut Tx) {
    if s.notes.drag.is_some() || s.notes.create.is_some() || s.notes.stroke.is_some() {
        s.notice = "Finish the note gesture first".into();
        return;
    }
    let Some(clip) = current(s) else { return };
    let Ok(grid) = Controller::midi_grid(clip) else {
        return;
    };
    let group = batch::indices(s, clip);
    let Ok(max) = grid.length_limit(&group, s.song.ctl.midi_window(clip)) else {
        return;
    };
    let duration = grid.notes[group[0]].duration;
    let same = group.iter().all(|&i| grid.notes[i].duration == duration);
    let mut edit = TextEdit::new(if same {
        duration.to_string()
    } else {
        String::new()
    });
    edit.anchor = 0;
    edit.focus = edit.text.len();
    let target = Target {
        clip: Arc::downgrade(clip),
        revision: s.song.ctl.document_revision(),
        group,
        max,
    };
    s.notice = format!(
        "Set {} selected to 1–{max} ticks · Enter to apply",
        target.group.len()
    );
    s.notes.length = Entry {
        edit,
        target: Some(target),
        error: false,
        message: s.notice.clone(),
    };
    tx.focus("notes-length-entry", false);
    tx.select_all_text("notes-length-entry");
}

fn submit(s: &mut Studio, tx: &mut Tx) {
    let Some(target) = s.notes.length.target.as_ref() else {
        return;
    };
    let Some(source) = target.resolve(s) else {
        cancel(s);
        s.notice = "Selection changed · reopen exact length".into();
        return;
    };
    let max = target.max;
    let value = s.notes.length.edit.text.trim().parse::<i64>().ok();
    let Some(duration) = value.filter(|n| (1..=max).contains(n)) else {
        s.notice = format!("Length is whole ticks in 1..={max} · nothing was written");
        s.notes.length.error = true;
        s.notes.length.message.clone_from(&s.notice);
        tx.focus("notes-length-entry", false);
        return;
    };
    cancel(s);
    batch::edit_selection(s, &source, |ctl, indices| {
        ctl.set_note_lengths(&source, indices, duration)
    });
    s.notes.toolbar_cursor = Some("notes-length".into());
    tx.focus("notes-toolbar", false);
}

pub(super) fn field(s: &Studio, p: &Palette) -> Option<El> {
    let entry = &s.notes.length;
    let target = entry.target.as_ref()?;
    target.resolve(s)?;
    let border = if entry.error {
        rune::Color::srgb_u8(244, 113, 99)
    } else {
        p.accent
    };
    Some(
        rune::text_input(&entry.edit, TextStyle::new(11., 600.).mono().lh(14.))
            .key("notes-length-entry")
            .label(format!(
                "Length for {} notes, 1 to {} ticks",
                target.group.len(),
                target.max
            ))
            .single_line()
            .size(62. * p.scale, 22. * p.scale)
            .padding(3.)
            .color(p.ink)
            .fill(p.bg)
            .radius(3.)
            .border(1., border)
            .focus_ring(2., 1., border)
            .help("Enter sets every selected note to this duration. Escape cancels.")
            .on_edit(|s: &mut Studio| &mut s.notes.length.edit)
            .on_submit(submit)
            .on_focus_change(|s: &mut Studio, focused, _| {
                if !focused {
                    cancel(s);
                }
            })
            .on_key_preview(|s: &mut Studio, event, tx: &mut Tx| {
                if event.key != rune::Key::Escape {
                    return false;
                }
                cancel(s);
                tx.focus("notes-toolbar", false);
                true
            }),
    )
}
