//! Tick and repeat entry adapted from WI-LENGTH-58 and WI-REPEAT-60. A draft targets one immutable
//! placement and selection, never whichever note is current on submit.
use super::*;
use rune::{TextEdit, TextStyle};

struct Target {
    clip: Weak<Clip>,
    revision: u64,
    group: Vec<usize>,
    command: Command,
}

#[derive(Clone, Copy)]
enum Command {
    Length(i64),
    Repeat,
    Ratchet,
}

fn strike_count(text: &str) -> Option<usize> {
    let digits = text.trim();
    (digits.len() <= 4 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

// Interpret decimal beats exactly; pasted text must not overflow or round
// to a different grid location. Bound the input before parsing integers.
fn parse_repeat(text: &str) -> Option<(usize, i64)> {
    if text.len() > 48 {
        return None;
    }
    let mut fields = text.split_whitespace();
    let count = fields.next()?;
    let beats = fields.next()?;
    let (whole, frac) = beats.split_once('.').unwrap_or((beats, ""));
    if fields.next().is_some()
        || whole.is_empty()
        || frac.len() > 6
        || beats.ends_with('.')
        || !count
            .bytes()
            .chain(whole.bytes())
            .chain(frac.bytes())
            .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let count = count.parse::<usize>().ok()?;
    let scale = 10i64.pow(frac.len() as u32);
    let fraction = if frac.is_empty() {
        0
    } else {
        frac.parse().ok()?
    };
    let ticks = whole
        .parse::<i64>()
        .ok()?
        .checked_mul(scale)?
        .checked_add(fraction)?
        .checked_mul(BAR / 4)?;
    (count > 0 && ticks > 0 && ticks % scale == 0).then_some((count, ticks / scale))
}

#[test]
fn repeat_notes_requires_exact_whole_tick_intervals() {
    assert_eq!(parse_repeat(" 3  0.03125 "), Some((3, 30)));
    assert_eq!(parse_repeat("2 1.250000"), Some((2, 1200)));
    for bad in [
        "2 0.001",
        "3 1.000001",
        "2 1.",
        "-3 2",
        "3 2 1",
        "1 9223372036854775807.1",
    ] {
        assert_eq!(parse_repeat(bad), None, "{bad}");
    }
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
        command: Command::Length(max),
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

pub(super) fn pattern_entry(s: &mut Studio, tx: &mut Tx, ratchet: bool) {
    if s.notes.drag.is_some() || s.notes.create.is_some() || s.notes.stroke.is_some() {
        s.notice = "Finish the note gesture first".into();
        return;
    }
    let Some(clip) = current(s) else { return };
    let group = batch::indices(s, clip);
    if ratchet && group.len() != 1 {
        s.notice = "Select one note to subdivide".into();
        return;
    }
    if group.is_empty() {
        s.notice = "Select notes to repeat".into();
        return;
    }
    // A locked or linked recipe may still be inspected, but must never
    // advertise editable ghosts. The revision guard covers later changes.
    if let Err(err) = s.song.ctl.ensure_midi_batch_ready() {
        s.notice = err.to_string();
        return;
    }
    if let Err(err) = Controller::editable_midi_grid(&s.song.doc().tracks()[s.track], clip) {
        s.notice = err.to_string();
        return;
    }
    let target = Target {
        clip: Arc::downgrade(clip),
        revision: s.song.ctl.document_revision(),
        group,
        command: if ratchet {
            Command::Ratchet
        } else {
            Command::Repeat
        },
    };
    s.notice = if ratchet {
        "Ratchet · enter the total strike count · Enter applies".into()
    } else {
        format!(
            "Repeat {} notes · count and beats, e.g. 3 1 or 2 0.5 · Enter applies",
            target.group.len()
        )
    };
    s.notes.length = Entry {
        target: Some(target),
        message: s.notice.clone(),
        ..Default::default()
    };
    tx.focus(
        if ratchet {
            "notes-ratchet-entry"
        } else {
            "notes-repeat-entry"
        },
        false,
    );
}

pub(super) fn preview(s: &Studio, grid: &rizzdaw_rune::controller::Grid) -> Option<Vec<MidiNote>> {
    let entry = &s.notes.length;
    let target = entry.target.as_ref()?;
    if matches!(target.command, Command::Length(_)) {
        return None;
    }
    let source = target.resolve(s)?;
    s.song.ctl.ensure_midi_batch_ready().ok()?;
    if matches!(target.command, Command::Ratchet) {
        return grid
            .ratchet_plan(
                *target.group.first()?,
                s.song.ctl.midi_window(&source),
                strike_count(&entry.edit.text)?,
            )
            .ok();
    }
    let (count, interval) = parse_repeat(&entry.edit.text)?;
    grid.repeat_plan(
        &target.group,
        s.song.ctl.midi_window(&source),
        count,
        interval,
    )
    .ok()
}

fn submit(s: &mut Studio, tx: &mut Tx) {
    let Some(target) = s.notes.length.target.as_ref() else {
        return;
    };
    let Some(source) = target.resolve(s) else {
        cancel(s);
        s.notice = "Selection changed · reopen the entry".into();
        return;
    };
    if let Command::Ratchet = target.command {
        if let Some(count) = strike_count(&s.notes.length.edit.text) {
            batch::edit_selection(s, &source, |ctl, group| {
                let [index] = group else {
                    anyhow::bail!("Select one note to subdivide")
                };
                ctl.ratchet_note(&source, *index, count)
            });
            if s.notice.is_empty() {
                cancel(s);
                s.notice = format!("Ratchet · {count} strikes");
                tx.focus("notes-grid", false);
                return;
            }
        } else {
            s.notice = "Enter a whole strike count".into();
        }
        s.notes.length.error = true;
        s.notes.length.message.clone_from(&s.notice);
        tx.focus("notes-ratchet-entry", false);
        return;
    }
    let Command::Length(max) = target.command else {
        if let Some((count, interval)) = parse_repeat(&s.notes.length.edit.text) {
            let mut added = 0;
            batch::edit_selection(s, &source, |ctl, indices| {
                added = ctl.repeat_notes(&source, indices, count, interval)?;
                Ok(())
            });
            if s.notice.is_empty() {
                cancel(s);
                s.notice = format!("Repeated {count} times · {added} notes added");
                tx.focus("notes-grid", false);
                return;
            }
        } else {
            s.notice = "Enter a count and beats in whole ticks, e.g. 2 0.5".into();
        }
        s.notes.length.error = true;
        s.notes.length.message.clone_from(&s.notice);
        tx.focus("notes-repeat-entry", false);
        return;
    };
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

pub(super) fn field(s: &Studio, p: &Palette, repeat: bool) -> Option<El> {
    let entry = &s.notes.length;
    let target = entry.target.as_ref()?;
    let count = target.group.len();
    let (key, label, help, back) = match target.command {
        Command::Length(max) if !repeat => (
            "notes-length-entry",
            format!("Length for {count} notes, 1 to {max} ticks"),
            "Enter sets every selected note to this duration. Escape cancels.",
            "notes-toolbar",
        ),
        Command::Repeat if repeat => (
            "notes-repeat-entry",
            format!("Repeat {count} selected notes: count and beat interval"),
            "Type 3 1 for three copies a beat apart. Enter applies. Escape cancels.",
            "notes-grid",
        ),
        Command::Ratchet if repeat => (
            "notes-ratchet-entry",
            "Subdivide the selection into this many strikes".into(),
            "Type a whole count. Earlier strikes take residual ticks. Enter applies. Escape cancels.",
            "notes-grid",
        ),
        _ => return None,
    };
    target.resolve(s)?;
    let border = if entry.error {
        rune::Color::srgb_u8(244, 113, 99)
    } else {
        p.accent
    };
    Some(
        rune::text_input(&entry.edit, TextStyle::new(11., 600.).mono().lh(14.))
            .key(key)
            .label(label)
            .single_line()
            .size(62. * p.scale, 22. * p.scale)
            .padding(3.)
            .color(p.ink)
            .fill(p.bg)
            .radius(3.)
            .border(1., border)
            .focus_ring(2., 1., border)
            .help(help)
            .on_edit(|s: &mut Studio| &mut s.notes.length.edit)
            .on_input_change(|s: &mut Studio, _| {
                let entry = &mut s.notes.length;
                if entry.error && s.notice == entry.message {
                    s.notice.clear();
                }
                entry.error = false;
            })
            .on_submit(submit)
            .on_focus_change(|s: &mut Studio, focused, _| {
                if !focused {
                    cancel(s);
                }
            })
            .on_key_preview(move |s: &mut Studio, event, tx: &mut Tx| {
                if event.key != rune::Key::Escape {
                    return false;
                }
                cancel(s);
                tx.focus(back, false);
                true
            }),
    )
}
