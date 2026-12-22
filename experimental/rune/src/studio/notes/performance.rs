//! Performance editing in the split and expanded roll. The two gestures use
//! the same controller transactions as the brush and velocity buttons.
use super::{BAR, Clip, MidiTransform, Palette, Stroke, Studio, batch};
use rune::{El, Live, Shape, el};
use std::{cell::Cell, ops::Range, sync::Arc};

/// Shift is latched on press. A trim is relative to the original velocities,
/// never to the previous preview (so dragging back from a limit is lossless).
pub(super) struct Trim {
    group: Vec<usize>,
    delta: i16,
}

impl Trim {
    pub(super) fn new(group: Vec<usize>) -> Self {
        Self { group, delta: 0 }
    }

    pub(super) fn update(&mut self, dy: f32, height: f32) {
        self.delta = (-dy * 127. / height).round().clamp(-126., 126.) as i16;
    }

    pub(super) fn commit(&self, s: &mut Studio, source: &Arc<Clip>) {
        if self.delta == 0 || batch::indices(s, source) != self.group {
            return;
        }
        let delta = MidiTransform {
            velocity: self.delta,
            ..Default::default()
        };
        batch::edit_selection(s, source, |ctl, group| {
            ctl.transform_notes(source, group, delta)
        });
    }
}

impl Stroke {
    pub(super) fn preview(&self, index: usize, column: usize, velocity: u8) -> u8 {
        if let Some(trim) = &self.trim {
            if trim.group.binary_search(&index).is_ok() {
                (i16::from(velocity) + trim.delta).clamp(1, 127) as u8
            } else {
                velocity
            }
        } else {
            self.values[column].unwrap_or(velocity)
        }
    }
}

pub(super) fn readout(
    panel: El,
    p: &Palette,
    y: f32,
    h: f32,
    stroke: Option<&Stroke>,
    primary: Option<u8>,
) -> El {
    let u = p.scale;
    let value = match stroke {
        Some(Stroke {
            trim: Some(trim), ..
        }) => format!("{:+}", trim.delta),
        Some(stroke) => stroke.last.1.to_string(),
        None => primary.map_or_else(|| "Paint".into(), |v| v.to_string()),
    };
    let mid = y + 0.5 * h;
    panel
        .child(
            p.label("Velocity", 11., 600., p.dim)
                .size(58. * u, 15. * u)
                .truncate()
                .absolute(8. * u, mid - 15. * u),
        )
        .child(
            p.label(value, 12., 700., p.accent)
                .key("roll-velocity-value")
                .size(58. * u, 15. * u)
                .truncate()
                .absolute(8. * u, mid),
        )
}

/// Separate the voices within each paint column, rather than drawing the
/// last over the first. Never reorder the score or use stem x as a tick.
pub(super) fn stems(
    mut shape: Shape,
    p: &Palette,
    [step, width, height]: [f32; 3],
    attacks: &mut [(usize, usize, u8)],
    stroke: Option<&Stroke>,
    selected: impl Fn(usize) -> bool,
) -> Shape {
    let u = p.scale;
    attacks.sort_unstable_by_key(|&(i, col, _)| (col, i));
    for chord in attacks.chunk_by(|a, b| a.1 == b.1) {
        let slot = width / chord.len() as f32;
        let w = (slot * 0.8).min(10. * u);
        for (j, &(i, col, value)) in chord.iter().enumerate() {
            let v = stroke.map_or(value, |s| s.preview(i, col, value));
            let h = (height * f32::from(v) / 127.).max(2. * u);
            let x = col as f32 * step + j as f32 * slot + (slot - w) * 0.5;
            let active = selected(i);
            let color = if active { p.accent } else { p.dim };
            shape = shape
                .rect(
                    [x, height - h, w, h],
                    color.alpha(if active { 0.8 } else { 0.42 }),
                )
                .rect(
                    [x, height - h, w, 2. * u],
                    if active { p.ink } else { p.accent },
                );
        }
    }
    shape
}

pub(super) fn keybed(panel: El, p: &Palette, low: u8, rows: u8, top: f32, row_h: f32) -> El {
    let width = 10. * p.scale;
    let height = row_h * f32::from(rows);
    let mut keys = Shape::new();
    for row in 0..rows {
        let key = low + row;
        let color = match key % 12 {
            0 => p.accent,
            1 | 3 | 6 | 8 | 10 => p.grid,
            _ => p.dim,
        };
        let y = f32::from(rows - 1 - row) * row_h;
        keys = keys.rect([0., y, width, row_h - 0.5 * p.scale], color);
    }
    panel.child(
        rune::canvas(keys.view_box(width, height))
            .size(width, height)
            .absolute(55. * p.scale, top)
            .a11y_hidden(),
    )
}

#[derive(Clone, Copy)]
struct Projection {
    start: i64,
    end: i64,
    offset: f64,
    pixels: f64,
    width: f32,
}

pub(super) struct Playhead {
    offset: Live<[f32; 2]>,
    projection: Cell<Option<Projection>>,
}

impl Default for Playhead {
    fn default() -> Self {
        Self {
            offset: Live::new([-10000., 0.]),
            projection: Cell::default(),
        }
    }
}

/// Called after a reflow and from the Studio transport cursor update. Live
/// motion must not rebuild thousands of cells, parse MIDI or seek transport.
pub(crate) fn sync_playhead(s: &Studio) {
    let head = &s.notes.playhead;
    let x = head.projection.get().and_then(|v| {
        if !(v.start..v.end).contains(&s.position) {
            return None;
        }
        let x = ((v.offset + (s.position - v.start) as f64) * v.pixels) as f32;
        (0.0..v.width).contains(&x).then_some(x)
    });
    head.offset.set([x.unwrap_or(-10000.), 0.]);
}

/// Draw the same beat and placement edges through both editing surfaces.
/// The whole pattern (not just this viewport) distinguishes a real cut from
/// the edge of the screen, including slips between two source ticks.
pub(super) fn guides(
    panel: El,
    s: &Studio,
    p: &Palette,
    clip: &Clip,
    [left, top, width, height]: [f32; 4],
    view: Range<i64>,
    end: i64,
) -> El {
    let u = p.scale;
    let pixels = f64::from(width) / (view.end - view.start) as f64;
    let pixel = |t: f64| ((t - view.start as f64) * pixels) as f32;
    let mut lines = Shape::new();
    for beat in 0..(view.end - view.start) / (BAR / 4) {
        let x = pixel((view.start + beat * (BAR / 4)) as f64);
        let (weight, alpha) = if beat % 4 == 0 {
            (1.5, 0.46)
        } else {
            (1., 0.21)
        };
        lines = lines.rect([x, 0., weight * u, height], p.dim.alpha(alpha));
    }
    let head = &s.notes.playhead;
    let played = s
        .song
        .ctl
        .midi_placement(clip)
        .and_then(|m| m.visible_source_ticks(0..end));
    head.projection.set(played.as_ref().map(|range| Projection {
        start: clip.start().get(),
        end: clip.end().get(),
        offset: range.start - view.start as f64,
        pixels,
        width,
    }));
    super::sync_playhead(s);
    if let Some(played) = played {
        for tick in [played.start, played.end] {
            let x = pixel(tick);
            if (0.0..=width).contains(&x) {
                lines = lines.rect(
                    [x.min(width - 2. * u), 0., 2. * u, height],
                    p.accent.alpha(0.78),
                );
            }
        }
    }
    panel.child(
        el().key("roll-guides")
            .absolute(left, top)
            .size(width, height)
            .clip_soft(0.)
            .a11y_hidden()
            .child(
                rune::canvas(lines.view_box(width, height))
                    .size(width, height)
                    .absolute(0., 0.),
            )
            .child(
                el().key("roll-playhead")
                    .absolute(0., 0.)
                    .size(1.5 * u, height)
                    .fill(p.ink)
                    .live_offset(&head.offset),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::{current, tests::studio_runtime_sized};

    #[test]
    fn live_head_tracks_song_ticks_and_exits_at_the_view_edge() -> anyhow::Result<()> {
        let mut rt = studio_runtime_sized(760., 300.)?;
        rt.frame(0.);
        let start = current(&rt.state).unwrap().start().get();
        let mut position = |tick| {
            rt.state.position = tick;
            sync_playhead(&rt.state);
            rt.state.notes.playhead.offset.get()[0]
        };
        assert!(position(start - 1) < 0.);
        assert_eq!(position(start + 7680), 338.);
        assert!(position(start + 15360) < 0.);
        rt.click("notes-zoom-in");
        rt.frame(0.016);
        rt.click("notes-next-bar");
        rt.frame(0.016);
        rt.state.position = start + 3840;
        sync_playhead(&rt.state);
        assert_eq!(rt.state.notes.playhead.offset.get()[0], 0.);
        rt.state.position = start + 11520;
        sync_playhead(&rt.state);
        assert!(rt.state.notes.playhead.offset.get()[0] < 0.);
        Ok(())
    }
}
