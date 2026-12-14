//! One source bar at a time. The view never owns a mutable copy of the roll.
use super::{Controller, Page, Palette, Studio};
use rizz_core::{Clip, ClipId, time::TICKS_PER_BAR as BAR};
use rune::{El, FileDialogOptions, Tx, el};
use std::sync::{Arc, Weak};

#[derive(Default)]
pub struct State {
    window: Option<(ClipId, i64, u8)>,
    selected: Option<(Weak<Clip>, usize)>,
    new_velocity: Option<u8>,
    fine: bool,
    stroke: Option<Stroke>,
    drag: Option<Drag>,
}

struct Drag {
    source: Weak<Clip>,
    index: usize,
    start: i64,
    duration: i64,
    key: u8,
}

struct Stroke {
    source: Weak<Clip>,
    bar: i64,
    low: u8,
    last: (usize, u8),
    values: Vec<Option<u8>>,
}

impl Stroke {
    fn matches(&self, clip: &Arc<Clip>, bar: i64, low: u8) -> bool {
        self.bar == bar
            && self.low == low
            && self.source.upgrade().is_some_and(|c| Arc::ptr_eq(&c, clip))
    }
}

// Interpolate skipped columns on quick sweeps, including reverse strokes.
fn paint(values: &mut [Option<u8>], from: (usize, u8), to: (usize, u8)) {
    let (a, b) = if from.0 <= to.0 {
        (from, to)
    } else {
        (to, from)
    };
    if a.0 == b.0 {
        values[to.0] = Some(to.1);
        return;
    }
    let span = b.0 - a.0;
    for (i, slot) in values[a.0..=b.0].iter_mut().enumerate() {
        *slot =
            Some(((usize::from(a.1) * (span - i) + usize::from(b.1) * i + span / 2) / span) as u8);
    }
}

fn current(s: &Studio) -> Option<&Arc<Clip>> {
    s.song.doc().tracks().get(s.track)?.clips().get(s.clip)
}

pub fn import(s: &mut Studio, tx: &mut Tx) {
    super::link::before_chooser(s);
    let Some(track) = s.song.doc().tracks().get(s.track) else {
        s.notice = "Add a track before importing MIDI".into();
        return;
    };
    let id = track.id();
    let session = s.session_id;
    let snapshot = Arc::downgrade(s.song.doc());
    let opts = FileDialogOptions {
        title: "Append MIDI notes at project tempo".into(),
        ..Default::default()
    }
    .filter("Standard MIDI", &["mid", "midi"]);
    tx.open_file(opts, move |s: &mut Studio, answer, tx| {
        if session != s.session_id || s.prompt.is_some() {
            return;
        }
        match answer {
            Ok(Some(path)) => {
                if !snapshot.ptr_eq(&Arc::downgrade(s.song.doc()))
                    || s.song
                        .doc()
                        .tracks()
                        .get(s.track)
                        .is_none_or(|t| t.id() != id)
                    || s.record.active()
                {
                    s.notice = "Session changed · retry MIDI import".into();
                    return;
                }
                let mut added = None;
                s.run(|ctl| {
                    added = Some(ctl.import_midi(id, &path)?);
                    Ok(())
                });
                if let Some(cid) = added
                    && let Some(index) = s.song.doc().tracks()[s.track]
                        .clips()
                        .iter()
                        .position(|c| c.id() == cid)
                {
                    s.select_clip(s.track, index);
                    s.notes = State::default();
                    s.switch(Page::Notes);
                    s.notice = "Imported MIDI notes at project tempo".into();
                    tx.instant();
                }
            }
            Ok(None) => {}
            Err(e) => s.notice = format!("Import MIDI: {e}"),
        }
    });
}

pub fn export(s: &mut Studio, tx: &mut Tx) {
    super::link::before_chooser(s);
    let Some(source) = current(s)
        .filter(|c| Controller::midi_grid(c).is_ok_and(|g| !g.notes.is_empty()))
        .cloned()
    else {
        s.notice = "Select a synth pattern with notes to export".into();
        return;
    };
    let session = s.session_id;
    let snapshot = Arc::downgrade(s.song.doc());
    let opts = FileDialogOptions {
        title: "Export full MIDI pattern to a new file".into(),
        file_name: Some("Pattern.mid".into()),
        ..Default::default()
    }
    .filter("Standard MIDI", &["mid", "midi"]);
    tx.save_file(opts, move |s: &mut Studio, answer, _| {
        if session != s.session_id || s.prompt.is_some() {
            return;
        }
        match answer {
            Ok(Some(mut path)) => {
                if !snapshot.ptr_eq(&Arc::downgrade(s.song.doc()))
                    || current(s).is_none_or(|c| !Arc::ptr_eq(c, &source))
                {
                    s.notice = "Selection changed · retry MIDI export".into();
                    return;
                }
                if path.extension().is_none() {
                    path.set_extension("mid");
                }
                s.notice = match s.song.ctl.export_midi(&source, &path) {
                    Ok(()) => format!("Exported MIDI · {}", path.display()),
                    Err(e) => format!("Export MIDI: {e:#}"),
                };
            }
            Ok(None) => {}
            Err(e) => s.notice = format!("Export MIDI: {e}"),
        }
    });
}

fn select(s: &mut Studio, index: usize) {
    s.notes.selected = current(s).map(|c| (Arc::downgrade(c), index));
}

// Only follow an index across a successful, order-preserving edit of its
// exact source. Undo, clip replacement and stale callbacks invalidate it.
fn edit(
    s: &mut Studio,
    source: &Arc<Clip>,
    index: Option<usize>,
    command: impl FnOnce(&mut Controller) -> anyhow::Result<()>,
) {
    if current(s).is_none_or(|c| !Arc::ptr_eq(c, source)) {
        return;
    }
    s.run(command);
    if s.notice.is_empty()
        && let Some(i) = index
        && let Some(clip) = current(s).filter(|c| c.id() == source.id())
        && let Ok(grid) = Controller::midi_grid(clip)
        && let Some(note) = grid.notes.get(i)
    {
        s.notes.window = Some((source.id(), note.start / BAR, note.key / 12 * 12));
        select(s, i);
    }
}

fn neighbors(
    mut order: Vec<(i64, u8, usize)>,
    selected: Option<usize>,
) -> [Option<(i64, u8, usize)>; 2] {
    if order.is_empty() {
        return [None; 2];
    }
    order.sort_unstable();
    let len = order.len();
    let pos = order.iter().position(|&(_, _, i)| Some(i) == selected);
    [
        Some(order[pos.map_or(len - 1, |i| (i + len - 1) % len)]),
        Some(order[pos.map_or(0, |i| (i + 1) % len)]),
    ]
}

fn pitch(key: u8) -> String {
    let names = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", names[(key % 12) as usize], (key / 12) as i8 - 1)
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let mut panel = el().key("notes-editor").size(w, h).fill(p.bg);
    let Some(track) = s.song.doc().tracks().get(s.track) else {
        return panel.child(
            p.label("Add a track to create MIDI", 15., 600., p.dim)
                .absolute(22., 24.),
        );
    };
    let tid = track.id();
    let title = format!(
        "{:02}    {}    /    {}",
        s.track + 1,
        track.name().chars().take(18).collect::<String>(),
        current(s).map_or_else(
            || "No clip".to_owned(),
            |c| c.name().chars().take(20).collect()
        )
    );
    panel = panel.child(
        p.label(title, 14., 650., p.accent)
            .absolute(16. * u, 16. * u),
    );
    if rizz_engine::freeze::is_frozen(track) {
        return panel.child(
            p.label(
                "Frozen track   /   Unfreeze before editing notes",
                14.,
                600.,
                p.dim,
            )
            .absolute(16. * u, 64. * u),
        );
    }
    panel = panel
        .child(
            p.control("notes-import", "Import .mid", 94., false, |_| {})
                .on_press(import)
                .absolute(w - 338. * u, 10. * u),
        )
        .child(
            p.control("notes-new", "+ MIDI at end", 122., false, move |s| {
                if s.song
                    .doc()
                    .tracks()
                    .get(s.track)
                    .is_none_or(|t| t.id() != tid)
                {
                    return;
                }
                let mut added = None;
                s.run(|ctl| {
                    added = Some(ctl.append_midi(tid)?);
                    Ok(())
                });
                if let Some(id) = added
                    && let Some(index) = s
                        .song
                        .doc()
                        .tracks()
                        .get(s.track)
                        .and_then(|t| t.clips().iter().position(|c| c.id() == id))
                {
                    s.select_clip(s.track, index);
                    s.notes = State::default();
                }
            })
            .absolute(w - 138. * u, 10. * u),
        );
    let Some(clip) = current(s) else {
        return panel.child(
            p.label(
                "Start a one-bar MIDI pattern with + MIDI at end",
                15.,
                600.,
                p.dim,
            )
            .absolute(16. * u, 64. * u),
        );
    };
    let grid = match Controller::midi_grid(clip) {
        Ok(grid) => grid,
        Err(e) => {
            return panel.child(
                p.label(e.to_string(), 15., 600., p.dim)
                    .absolute(16. * u, 64. * u),
            );
        }
    };
    let id = clip.id();
    let (_, bar, low) = s
        .notes
        .window
        .filter(|&(cid, b, _)| cid == id && b < grid.bars)
        .unwrap_or_else(|| {
            let first = grid.notes.iter().min_by_key(|n| n.start);
            (
                id,
                first.map_or(0, |n| n.start / BAR),
                first.map_or(60, |n| n.key / 12 * 12),
            )
        });
    let selected = s
        .notes
        .selected
        .as_ref()
        .and_then(|(source, i)| Arc::ptr_eq(&source.upgrade()?, clip).then_some(*i));
    panel = panel
        .child(
            p.control("notes-export", "Export .mid", 94., false, |_| {})
                .on_press(export)
                .disabled(grid.notes.is_empty())
                .absolute(w - 238. * u, 10. * u),
        )
        .child(
            p.label(
                format!(
                    "{}    ·    {} notes    ·    {} ticks / step",
                    grid.tone,
                    grid.notes.len(),
                    grid.step
                ),
                12.,
                550.,
                p.dim,
            )
            .absolute(w - 610. * u, 17. * u),
        );
    for (key, name, x, b, k) in [
        ("notes-prev-bar", "‹ Bar", 16., bar - 1, Some(low)),
        ("notes-next-bar", "Bar ›", 180., bar + 1, Some(low)),
        ("notes-down", "− Oct", 262., bar, low.checked_sub(12)),
        ("notes-up", "+ Oct", 418., bar, low.checked_add(12)),
    ] {
        let enabled = (0..grid.bars).contains(&b) && k.is_some_and(|key| key < 128);
        panel = panel.child(
            p.control(key, name, 62., false, move |s| {
                if enabled && let Some(key) = k {
                    s.notes.window = Some((id, b, key));
                    s.notes.selected = None;
                }
            })
            .disabled(!enabled)
            .absolute(x * u, 48. * u),
        );
    }
    panel = panel
        .child(
            p.label(
                format!("{}   /   {}", bar + 1, grid.bars),
                13.,
                650.,
                p.accent,
            )
            .absolute(104. * u, 54. * u),
        )
        .child(
            p.label(
                format!("{}–{}", pitch(low), pitch((low + 11).min(127))),
                12.,
                600.,
                p.dim,
            )
            .absolute(334. * u, 55. * u),
        );

    panel = panel.child(
        p.label("Grid", 12., 600., p.dim)
            .absolute(502. * u, 55. * u),
    );
    for (j, (step, name)) in [
        (960, "1/4"),
        (480, "1/8"),
        (320, "1/8T"),
        (240, "1/16"),
        (160, "1/16T"),
        (120, "1/32"),
    ]
    .into_iter()
    .enumerate()
    {
        let source = clip.clone();
        panel = panel.child(
            p.control(
                &format!("notes-grid-{step}"),
                name,
                48.,
                grid.step == step,
                move |s| {
                    edit(s, &source, selected, |ctl| ctl.set_midi_step(&source, step));
                },
            )
            .absolute((542. + j as f32 * 52.) * u, 48. * u),
        );
    }
    for (name, delta, x, width) in [
        ("Quantize all", 0, 862., 98.),
        ("All −1", -1, 964., 58.),
        ("All +1", 1, 1026., 58.),
    ] {
        let source = clip.clone();
        panel = panel.child(
            p.control(
                &format!("notes-pattern-{delta}"),
                name,
                width,
                false,
                move |s| {
                    edit(s, &source, selected, |ctl| {
                        if delta == 0 {
                            ctl.quantize_midi(&source)
                        } else {
                            ctl.transpose_midi(&source, delta)
                        }
                    });
                },
            )
            .label(if delta == 0 {
                "Quantize all notes".to_owned()
            } else {
                format!("Transpose all notes {delta:+} semitone")
            })
            .disabled(grid.notes.is_empty())
            .absolute(x * u, 48. * u),
        );
    }

    let cols = BAR / grid.step;
    let top = 106. * u;
    let lane_h = 46. * u;
    let row_h = (h - top - 96. * u - lane_h) / 12.;
    let cell_w = (w - 84. * u) / cols as f32;
    let left = 68. * u;
    let mut hits = vec![None; 12 * cols as usize];
    let mut tails = vec![false; hits.len()];
    let mut attacks = Vec::new();
    let base = bar * BAR;
    let velocity = s.notes.new_velocity.unwrap_or(96);
    let ghost = s
        .notes
        .drag
        .as_ref()
        .filter(|drag| drag.source.upgrade().is_some_and(|c| Arc::ptr_eq(&c, clip)));
    // Bin attacks only for hit testing. Never snap an imported onset, change
    // note order, or split a note that sustains across a bar line.
    for (index, n) in grid.notes.iter().enumerate() {
        if !(low..low + 12).contains(&n.key) {
            continue;
        }
        let offset = (n.key - low) as i64 * cols;
        let relative = n.start - base;
        if (0..BAR).contains(&relative) {
            attacks.push((index, (relative / grid.step) as usize, n.velocity));
            let hit = &mut hits[(offset + relative / grid.step) as usize];
            if *hit != selected || hit.is_none() {
                *hit = Some(index);
            }
        }
        for col in 0..cols {
            if relative < col * grid.step && relative + n.duration > col * grid.step {
                tails[(offset + col) as usize] = true;
            }
        }
    }
    for col in 0..cols {
        let x = left + cell_w * col as f32;
        let beat = col % (cols / 4) == 0;
        if beat {
            panel = panel.child(
                p.label(
                    format!("{}.{}", bar + 1, 1 + col / (cols / 4)),
                    12.,
                    650.,
                    p.accent,
                )
                .absolute(x + 3., top - 22. * u),
            );
        }
        for row in 0..12u8 {
            let key = low + row;
            if key > 127 {
                continue;
            }
            let y = top + row_h * f32::from(11 - row);
            let black = matches!(key % 12, 1 | 3 | 6 | 8 | 10);
            if col == 0 {
                panel = panel.child(
                    p.label(
                        pitch(key),
                        12.,
                        650.,
                        if key.is_multiple_of(12) {
                            p.accent
                        } else {
                            p.dim
                        },
                    )
                    .absolute(19. * u, y + (row_h - 15. * u) / 2.),
                );
            }
            let slot = (i64::from(row) * cols + col) as usize;
            let hit = hits[slot];
            let tick = base + col * grid.step;
            let active = hit.is_some() && hit == selected;
            let preview = ghost.is_some_and(|drag| {
                drag.key == key
                    && drag.start < tick + grid.step
                    && drag.start + drag.duration > tick
            });
            let fill = if preview {
                p.dim.mix(p.accent, 0.75)
            } else if active {
                p.accent
            } else if let Some(i) = hit {
                p.panel
                    .mix(p.accent, 0.38 + f32::from(grid.notes[i].velocity) / 230.)
            } else if tails[slot] {
                p.panel.mix(p.accent, 0.24)
            } else {
                p.panel.mix(
                    p.dim,
                    if beat {
                        0.15
                    } else if black {
                        0.
                    } else {
                        0.065
                    },
                )
            };
            let source = clip.clone();
            let count = grid.notes.len();
            let mut cell = el()
                .key(format!("notes-cell-{id}-{key}-{tick}"))
                .size(cell_w - 2., row_h - 2.)
                .radius(2.)
                .fill(fill)
                .hover_fill(fill.mix(p.accent, 0.5))
                .role("button")
                .label(format!(
                    "{} · tick {tick} · {}",
                    pitch(key),
                    if hit.is_some() {
                        "Select or drag note · Shift-drag to resize"
                    } else {
                        "Add note"
                    }
                ))
                .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                    if current(s).is_none_or(|c| !Arc::ptr_eq(c, &source)) {
                        return;
                    }
                    s.notes.window = Some((id, bar, low));
                    if let Some(i) = hit {
                        select(s, i);
                    } else {
                        edit(s, &source, Some(count), |ctl| {
                            ctl.add_note(&source, tick, key, velocity)
                        });
                    }
                    tx.instant();
                });
            if let Some(i) = hit {
                let source = clip.clone();
                let n = grid.notes[i];
                let step = grid.step;
                let length = grid.bars * BAR;
                cell = cell
                    .center()
                    .child(p.label(n.velocity.to_string(), 11., 750., p.bg))
                    .on_drag(move |s: &mut Studio, d, tx| {
                        tx.instant();
                        if d.cancelled() || current(s).is_none_or(|c| !Arc::ptr_eq(c, &source)) {
                            s.notes.drag = None;
                            return;
                        }
                        if d.phase == rune::Phase::Down {
                            s.notes.drag = Some(Drag {
                                source: Arc::downgrade(&source),
                                index: i,
                                start: n.start,
                                duration: n.duration,
                                key,
                            });
                        }
                        let Some(mut drag) = s.notes.drag.take().filter(|drag| {
                            drag.index == i
                                && drag
                                    .source
                                    .upgrade()
                                    .is_some_and(|c| Arc::ptr_eq(&c, &source))
                        }) else {
                            return;
                        };
                        // Move relative to the original attack, preserving any
                        // off-grid offset. Only commit once the pointer lifts.
                        let delta = (d.dx / cell_w).round().clamp(-32., 32.) as i64 * step;
                        if d.press_mods().shift {
                            drag.duration = (n.duration + delta).clamp(1, length - n.start);
                        } else {
                            drag.start = (n.start + delta).clamp(0, length - n.duration);
                            drag.key = key
                                .saturating_add_signed((-d.dy / row_h).round() as i8)
                                .min(127);
                        }
                        if d.phase == rune::Phase::Up {
                            if drag.duration != n.duration {
                                edit(s, &source, Some(i), |ctl| {
                                    ctl.resize_note(&source, i, drag.duration)
                                });
                            } else if (drag.start, drag.key) != (n.start, key) {
                                edit(s, &source, Some(i), |ctl| {
                                    ctl.move_note(&source, i, drag.start, drag.key)
                                });
                            }
                        } else {
                            s.notes.drag = Some(drag);
                        }
                    });
            }
            panel = panel.child(cell.absolute(x, y));
        }
    }
    // Paint every visible attack in a column together, including chords.
    // The preview lives only in Studio; publish once at pointer-up.
    let lane_y = h - 90. * u - lane_h;
    let source = clip.clone();
    let stroke = s
        .notes
        .stroke
        .as_ref()
        .filter(|v| v.matches(clip, bar, low));
    let mut shape = rune::Shape::new();
    for col in 0..cols as usize {
        let x = col as f32 * cell_w;
        let preview = stroke.and_then(|v| v.values[col]);
        shape = shape.rect(
            [x, 0., cell_w - 2., lane_h],
            if preview.is_some() {
                p.panel.mix(p.accent, 0.18)
            } else {
                p.panel
            },
        );
    }
    for &(i, col, v) in &attacks {
        let value = stroke.and_then(|s| s.values[col]).unwrap_or(v);
        let height = (lane_h * f32::from(value) / 127.).max(2.);
        let x = col as f32 * cell_w;
        shape = shape
            .rect(
                [x + 2., lane_h - height, cell_w - 6., height],
                p.accent.alpha(0.32),
            )
            .rect(
                [x + 2., lane_h - height, cell_w - 6., 2.],
                if selected == Some(i) { p.accent } else { p.dim },
            );
    }
    let lane_w = cell_w * cols as f32;
    panel = panel
        .child(
            p.label("Drag", 12., 550., p.dim)
                .absolute(16. * u, lane_y + 6. * u),
        )
        .child(
            p.label("Vel", 12., 650., p.accent)
                .absolute(16. * u, lane_y + 23. * u),
        )
        .child(
            el().key("notes-velocity-lane")
                .size(lane_w, lane_h)
                .label("Drag to paint velocities for visible notes by column")
                .child(rune::canvas(shape.view_box(lane_w, lane_h)).size(lane_w, lane_h))
                .on_drag(move |s: &mut Studio, d, tx| {
                    tx.instant();
                    if d.cancelled() || current(s).is_none_or(|c| !Arc::ptr_eq(c, &source)) {
                        s.notes.stroke = None;
                        return;
                    }
                    let col = ((d.x / cell_w) as usize).min(cols as usize - 1);
                    let v = ((1. - d.y / lane_h) * 127.).round().clamp(1., 127.) as u8;
                    let point = (col, v);
                    if d.phase == rune::Phase::Down {
                        s.notes.stroke = Some(Stroke {
                            source: Arc::downgrade(&source),
                            bar,
                            low,
                            last: point,
                            values: vec![None; cols as usize],
                        });
                    }
                    let Some(mut stroke) = s
                        .notes
                        .stroke
                        .take()
                        .filter(|v| v.matches(&source, bar, low))
                    else {
                        return;
                    };
                    paint(&mut stroke.values, stroke.last, point);
                    stroke.last = point;
                    if d.phase == rune::Phase::Up {
                        let changes: Vec<_> = attacks
                            .iter()
                            .filter_map(|&(i, col, _)| stroke.values[col].map(|v| (i, v)))
                            .collect();
                        if !changes.is_empty() {
                            edit(s, &source, selected, |ctl| {
                                ctl.set_note_velocities(&source, &changes)
                            });
                        }
                    } else {
                        s.notes.stroke = Some(stroke);
                    }
                })
                .absolute(left, lane_y),
        );
    let y = h - 43. * u;
    let nav = neighbors(
        grid.notes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.start, n.key, i))
            .collect(),
        selected,
    );
    for (j, target) in nav.into_iter().enumerate() {
        let source = clip.clone();
        panel = panel.child(
            p.control(
                &format!("notes-choose-{j}"),
                if j == 0 { "‹ Note" } else { "Note ›" },
                66.,
                false,
                move |s| {
                    if let Some((start, key, i)) = target
                        && current(s).is_some_and(|c| Arc::ptr_eq(c, &source))
                    {
                        s.notes.window = Some((id, start / BAR, key / 12 * 12));
                        select(s, i);
                    }
                },
            )
            .disabled(target.is_none())
            .absolute((16. + j as f32 * 70.) * u, y - 36. * u),
        );
    }
    panel = panel.child(
        p.label(format!("New velocity   {velocity}"), 12., 600., p.dim)
            .absolute(w - 380. * u, y - 30. * u),
    );
    for (j, delta) in [-10i8, -1, 1, 10].into_iter().enumerate() {
        let v = velocity.saturating_add_signed(delta).clamp(1, 127);
        panel = panel.child(
            p.control(
                &format!("notes-new-velocity-{delta}"),
                &format!("{delta:+}"),
                48.,
                false,
                move |s| {
                    s.notes.new_velocity = Some(v);
                },
            )
            .label(format!("New note velocity {delta:+}"))
            .disabled(v == velocity)
            .absolute(w - (220. - j as f32 * 52.) * u, y - 36. * u),
        );
    }
    if let Some(i) = selected
        && let Some(&n) = grid.notes.get(i)
    {
        panel = panel.child(
            p.label(
                format!(
                    "#{}    ·    {}    ·    Tick {}    ·    Length {}    ·    Velocity {}",
                    i + 1,
                    pitch(n.key),
                    n.start,
                    n.duration,
                    n.velocity
                ),
                13.,
                650.,
                p.accent,
            )
            .absolute(172. * u, y - 30. * u),
        );
        let step = if s.notes.fine { 1 } else { grid.step };
        panel = panel.child(
            p.control("notes-fine", "1 tick", 60., s.notes.fine, |s| {
                s.notes.fine = !s.notes.fine
            })
            .absolute(16. * u, y),
        );
        for (j, (name, shift, resize, pitch)) in [
            ("Move ‹", -step, 0, 0i8),
            ("Move ›", step, 0, 0),
            ("Length −", 0, -step, 0),
            ("Length +", 0, step, 0),
            ("Pitch −1", 0, 0, -1),
            ("Pitch +1", 0, 0, 1),
            ("Oct −", 0, 0, -12),
            ("Oct +", 0, 0, 12),
        ]
        .into_iter()
        .enumerate()
        {
            let source = clip.clone();
            let start = n.start + shift;
            let duration = (n.duration + resize).clamp(1, grid.bars * BAR - n.start);
            let key = n.key.checked_add_signed(pitch).filter(|&k| k < 128);
            let enabled = key.is_some()
                && (0..=grid.bars * BAR - n.duration).contains(&start)
                && (resize == 0 || duration != n.duration);
            panel = panel.child(
                p.control(&format!("notes-edit-{j}"), name, 72., false, move |s| {
                    if enabled && let Some(key) = key {
                        edit(s, &source, Some(i), |ctl| {
                            if resize != 0 {
                                ctl.resize_note(&source, i, duration)
                            } else {
                                ctl.move_note(&source, i, start, key)
                            }
                        });
                    }
                })
                .disabled(!enabled)
                .absolute((82. + j as f32 * 76.) * u, y),
            );
        }
        panel = panel.child(
            p.label("Velocity", 12., 600., p.dim)
                .absolute(w - 406. * u, y + 6. * u),
        );
        for (j, delta) in [-10i8, -1, 1, 10].into_iter().enumerate() {
            let v = n.velocity.saturating_add_signed(delta).clamp(1, 127);
            let source = clip.clone();
            panel = panel.child(
                p.control(
                    &format!("notes-velocity-{delta}"),
                    &format!("{delta:+}"),
                    50.,
                    false,
                    move |s| {
                        edit(s, &source, Some(i), |ctl| {
                            ctl.set_note_velocity(&source, i, v)
                        });
                    },
                )
                .label(format!("Selected velocity {delta:+}"))
                .disabled(v == n.velocity)
                .absolute(w - (344. - j as f32 * 56.) * u, y),
            );
        }
    } else {
        panel = panel.child(
            p.label(
                "Click to add or select   ·   Drag to move   ·   Shift-drag to resize   ·   Note arrows reach overlapping notes   ·   Drag Vel to paint visible chords",
                12.,
                550.,
                p.dim,
            )
            .absolute(16. * u, y + 6. * u),
        );
    }
    // Keep the pressed key mounted across deletion, even for the last note.
    let source = clip.clone();
    panel.child(
        p.control("notes-remove", "Remove", 90., false, move |s| {
            if let Some(i) = selected
                && current(s).is_some_and(|c| Arc::ptr_eq(c, &source))
            {
                s.run(|ctl| ctl.remove_note(&source, i));
            }
        })
        .disabled(selected.is_none())
        .absolute(w - 106. * u, y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_reverse_strokes_interpolate_and_allow_vertical_correction() {
        let mut values = [None; 5];
        paint(&mut values, (3, 127), (1, 1));
        assert_eq!(values, [None, Some(1), Some(64), Some(127), None]);
        paint(&mut values, (1, 1), (1, 99));
        assert_eq!(values[1], Some(99));
    }

    #[test]
    fn note_choice_cycles_by_time_then_pitch_including_identical_attacks() {
        let notes = vec![(3840, 60, 0), (73, 70, 1), (73, 60, 2), (73, 60, 3)];
        assert_eq!(
            neighbors(notes.clone(), None),
            [Some((3840, 60, 0)), Some((73, 60, 2))]
        );
        assert_eq!(
            neighbors(notes, Some(3)),
            [Some((73, 60, 2)), Some((73, 70, 1))]
        );
        assert_eq!(neighbors(vec![], None), [None, None]);
    }
}
