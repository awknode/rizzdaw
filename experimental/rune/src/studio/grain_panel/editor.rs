//! Exact source-frame controls for verified project captures only. Edits reuse
//! the existing full-window peak bins, including while previewing typed text.
use super::frames::{Edge, History, Span};
use super::{CloudModel, Origin, Studio, Tokens, button, interrupt};
use crate::design::{CAPTION, LABEL, NUMBER};
use rune::{El, Key, TextEdit, el, row, text, text_input};

pub(super) struct Entry {
    edge: Edge,
    edit: TextEdit,
}

pub(super) fn current(s: &Studio, revision: u64) -> bool {
    s.grain_panel
        .capture
        .as_ref()
        .is_some_and(|c| c.preview.data_revision == revision && c.current(s))
}

fn history(s: &Studio, revision: u64) -> Option<&History> {
    if !current(s, revision) {
        return None;
    }
    match &s.grain_panel.capture.as_ref()?.origin {
        Origin::Clip { crop, .. } => Some(crop),
        Origin::Reference { .. } => None,
    }
}

fn begin(s: &mut Studio, revision: u64, edge: Edge) {
    let Some(crop) = history(s, revision) else {
        return;
    };
    let seed = crop.current.value(edge).to_string();
    let mut edit = TextEdit::new(&seed);
    edit.set_selection(0, seed.len());
    interrupt(s);
    s.grain_panel.entry = Some(Entry { edge, edit });
}

pub(super) fn pending(s: &Studio, crop: &History) -> Option<Span> {
    let entry = s.grain_panel.entry.as_ref()?;
    crop.parse(entry.edge, &entry.edit.text)
}

fn commit(s: &mut Studio, revision: u64, change: impl FnOnce(&mut History) -> bool) {
    if !current(s, revision) {
        return;
    }
    let Some(c) = &mut s.grain_panel.capture else {
        return;
    };
    let Origin::Clip { crop, .. } = &mut c.origin else {
        return;
    };
    if change(crop) {
        (c.preview.crop_start, c.preview.crop_end) = crop.current.normalized(crop.bounds);
    }
    // End this entry/drag and retire its callbacks even on unchanged Enter.
    interrupt(s);
}

fn submit(s: &mut Studio, revision: u64) {
    let Some(next) = history(s, revision).and_then(|crop| pending(s, crop)) else {
        return;
    };
    commit(s, revision, |crop| crop.set(next));
}

fn cancel(s: &mut Studio, revision: u64) {
    if current(s, revision) {
        interrupt(s);
    }
}

fn nudge(s: &mut Studio, revision: u64, edge: Edge, delta: i64) {
    if s.grain_panel.entry.is_some() {
        return;
    }
    let Some(crop) = history(s, revision) else {
        return;
    };
    let (min, max) = crop.limits(edge);
    let value = crop
        .current
        .value(edge)
        .saturating_add_signed(delta)
        .clamp(min, max);
    if let Some(next) = crop.replace(edge, value)
        && next != crop.current
    {
        commit(s, revision, |crop| crop.set(next));
    }
}

fn shown(crop: &History, m: &CloudModel) -> Span {
    crop.bounds
        .from_cloud(m.crop_start, m.crop_end)
        .unwrap_or(crop.current)
}

pub(super) fn field(
    s: &Studio,
    crop: &History,
    m: &CloudModel,
    t: Tokens,
    width: f32,
    edge: Edge,
) -> El {
    let revision = m.data_revision;
    let (key, label) = match edge {
        Edge::Start => ("start", "Start"),
        Edge::End => ("end", "End excl."),
    };
    let (min, max) = crop.limits(edge);
    let mut line = row()
        .size(width, 28.)
        .gap(4.)
        .center_y()
        .child(text(label).font(LABEL).color(t.secondary).w(width - 172.));
    if let Some(entry) = s.grain_panel.entry.as_ref().filter(|e| e.edge == edge) {
        let valid = pending(s, crop).is_some();
        let entry_key = match edge {
            Edge::Start => "grain-entry-start",
            Edge::End => "grain-entry-end",
        };
        let input = text_input(&entry.edit, NUMBER)
            .key(entry_key)
            .label(format!("{label} native source frame, {min} to {max}"))
            .single_line()
            .on_mount(move |_: &mut Studio, tx| tx.focus(entry_key, false))
            .size(96., 28.)
            .padding(4.)
            .fill(t.background)
            .color(t.text)
            .border(1., if valid { t.accent } else { t.danger })
            .on_edit_opt(move |s: &mut Studio| {
                if !current(s, revision) {
                    return None;
                }
                s.grain_panel
                    .entry
                    .as_mut()
                    .filter(|e| e.edge == edge)
                    .map(|e| &mut e.edit)
            })
            .on_submit(move |s: &mut Studio, tx| {
                submit(s, revision);
                tx.instant();
            })
            .on_input_key(move |s: &mut Studio, ev, tx| {
                if ev.key != Key::Escape {
                    return false;
                }
                cancel(s, revision);
                tx.instant();
                true
            });
        return line
            .child(input)
            .child(button(
                t,
                "grain-entry-accept",
                "OK",
                "Accept preview crop",
                32.,
                move |s| submit(s, revision),
            ))
            .child(button(
                t,
                "grain-entry-cancel",
                "×",
                "Cancel frame entry",
                32.,
                move |s| cancel(s, revision),
            ));
    }
    let value = shown(crop, m).value(edge);
    let face = button(t, &format!("grain-value-{key}"), &value.to_string(),
        &format!("{label} source frame {value}. Enter an integer from {min} to {max}"), 96., move |s| begin(s,revision,edge))
        .help("Type an absolute native source frame. Arrows step one frame, Shift steps 100. Home/End select the allowed limits.")
        .on_key_preview(move |s: &mut Studio, ev, tx| {
            if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {return false;}
            let step = if ev.mods.shift {100} else {1};
            let delta = match ev.key {
                Key::Left | Key::Down => -step,
                Key::Right | Key::Up => step,
                Key::Home => i64::MIN,
                Key::End => i64::MAX,
                _ => return false,
            };
            nudge(s,revision,edge,delta);
            tx.instant();
            true
        });
    line = line.child(face);
    for (suffix, face, delta) in [("less", "−", -1), ("more", "+", 1)] {
        line = line.child(button(
            t,
            &format!("grain-{key}-{suffix}"),
            face,
            &format!("{label} {suffix} by one frame"),
            32.,
            move |s| nudge(s, revision, edge, delta),
        ));
    }
    line
}

pub(super) fn footer(
    s: &Studio,
    crop: &History,
    m: &CloudModel,
    t: Tokens,
    width: f32,
    rate: u32,
) -> El {
    let revision = m.data_revision;
    let span = shown(crop, m);
    let length = span.frames();
    let mut footer = el().size(width - 76., 82.);
    if crop.can_undo() {
        footer = footer.child(
            button(
                t,
                "grain-undo",
                "Undo crop",
                "Undo the last local crop",
                100.,
                move |s| commit(s, revision, History::undo),
            )
            .absolute(0., 0.),
        );
    } else {
        footer = footer.child(
            text("Source frames")
                .font(CAPTION)
                .color(t.secondary)
                .absolute(0., 6.),
        );
    }
    let (hint, color) = if let Some(entry) = &s.grain_panel.entry {
        let (min, max) = crop.limits(entry.edge);
        if pending(s, crop).is_some() {
            (format!("Preview · {min} to {max}"), t.accent)
        } else {
            (format!("Enter {min} to {max}"), t.danger)
        }
    } else {
        ("Click a frame to type · Min 2 frames".into(), t.secondary)
    };
    footer
        .child(
            text(format!(
                "{length} fr · {:.3} ms",
                length as f64 * 1000. / f64::from(rate)
            ))
            .key("grain-crop-length")
            .font(NUMBER)
            .color(t.text)
            .w(width)
            .absolute(0., 34.),
        )
        .child(
            text(hint)
                .key("grain-crop-hint")
                .font(CAPTION)
                .color(color)
                .w(width)
                .absolute(0., 55.),
        )
}
