//! One source bar at a time. The view never owns a mutable copy of the roll.
use super::{Controller, Palette, Studio};
use rizz_core::{Clip, ClipId, time::TICKS_PER_BAR as BAR};
use rune::{El, el};
use std::sync::{Arc, Weak};

#[derive(Default)]
pub struct State {
    window: Option<(ClipId, i64, u8)>,
    selected: Option<(Weak<Clip>, usize)>,
}

fn current(s: &Studio) -> Option<&Arc<Clip>> {
    s.song.doc().tracks().get(s.track)?.clips().get(s.clip)
}

fn select(s: &mut Studio, index: usize) {
    s.notes.selected = current(s).map(|c| (Arc::downgrade(c), index));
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
    panel = panel.child(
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
    panel = panel.child(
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
        .absolute(w - 410. * u, 17. * u),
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
        )
        .child(
            p.label(
                "Click a cell to add   ·   Click a note to edit",
                12.,
                550.,
                p.dim,
            )
            .absolute(w - 270. * u, 55. * u),
        );

    let cols = BAR / grid.step;
    let top = 106. * u;
    let row_h = (h - top - 58. * u) / 12.;
    let cell_w = (w - 84. * u) / cols as f32;
    let left = 68. * u;
    let mut hits = vec![None; 12 * cols as usize];
    let mut tails = vec![false; hits.len()];
    let base = bar * BAR;
    // Bin attacks only for hit testing. Never snap an imported onset, change
    // note order, or split a note that sustains across a bar line.
    for (index, n) in grid.notes.iter().enumerate() {
        if !(low..low + 12).contains(&n.key) {
            continue;
        }
        let offset = (n.key - low) as i64 * cols;
        let relative = n.start - base;
        if (0..BAR).contains(&relative) {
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
            let fill = if active {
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
                        "Select note"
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
                        s.run(|ctl| ctl.add_note(&source, tick, key, 96));
                        if s.notice.is_empty() {
                            select(s, count);
                        }
                    }
                    tx.instant();
                });
            if let Some(i) = hit {
                cell = cell.center().child(p.label(
                    grid.notes[i].velocity.to_string(),
                    11.,
                    750.,
                    p.bg,
                ));
            }
            panel = panel.child(cell.absolute(x, y));
        }
    }
    let y = h - 43. * u;
    if let Some(i) = selected
        && let Some(n) = grid.notes.get(i)
    {
        panel = panel.child(
            p.label(
                format!(
                    "{}     ·     Tick {}     ·     Length {}     ·     Velocity {}",
                    pitch(n.key),
                    n.start,
                    n.duration,
                    n.velocity
                ),
                13.,
                650.,
                p.accent,
            )
            .absolute(16. * u, y + 6. * u),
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
                        if current(s).is_some_and(|c| Arc::ptr_eq(c, &source)) {
                            s.run(|ctl| ctl.set_note_velocity(&source, i, v));
                            if s.notice.is_empty() {
                                select(s, i);
                            }
                        }
                    },
                )
                .absolute(w - (344. - j as f32 * 56.) * u, y),
            );
        }
    } else {
        panel = panel.child(
            p.label(
                "Full pattern   /   Numbers show velocity   ·   Shaded cells show sustain",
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
