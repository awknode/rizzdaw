//! Edge edits preview from the press geometry. Commit only once: incremental
//! left trims accumulate sample rounding and can permanently shrink fades.
use super::*;
use crate::model::ClipView;
use rizz_core::{ConstantTempoMap, Samples, TempoBpm, TimeMap};

#[derive(Debug, Clone, Copy)]
pub(super) struct TrimDrag {
    pub clip: ClipId,
    pub grab_offset: f64,
    edge: TrimEdge,
    repeat: bool,
    start: i64,
    end: i64,
}

#[derive(Clone, Copy)]
pub(super) enum Change {
    Trim(TrimEdge, i64),
    Repeat(i64),
}

impl TrimDrag {
    pub fn new(c: &ClipView, edge: TrimEdge, grab: f64, shift: bool) -> Self {
        let end = edge == TrimEdge::End;
        Self {
            clip: c.id,
            grab_offset: grab - if end { c.end() } else { c.start } as f64,
            edge,
            repeat: end && shift,
            start: c.start,
            end: c.end(),
        }
    }

    pub fn change(self, c: &ClipView, model: &dyn UiModel, at: i64) -> Change {
        if c.start != self.start || c.end() != self.end {
            return Change::Trim(self.edge, 0);
        }
        if self.repeat {
            // Whole copies only. Limit one gesture, including extreme zoom-out.
            let extra = at.saturating_sub(c.end()).max(0);
            let copies = (extra.saturating_add(c.length / 2) / c.length)
                .min(64)
                .min((i64::MAX - c.end()) / c.length);
            return Change::Repeat(copies);
        }
        let peaks = model.peaks();
        let media = c.media.and_then(|i| peaks.media.get(i));
        let bounds = media.and_then(|m| {
            let map =
                ConstantTempoMap::new(TempoBpm::new(model.doc().tempo_bpm).ok()?, m.native_rate)
                    .ok()?;
            let frames = i64::try_from(m.length_frames).unwrap_or(i64::MAX);
            Some((map, frames))
        });
        let delta = match self.edge {
            TrimEdge::Start => {
                let mut delta = at.min(c.end() - 1) - c.start;
                if let Some((map, frames)) = bounds {
                    delta = delta.max(-available(&map, c.source_offset));
                    if delta > 0 {
                        delta = delta.min(available(&map, (frames - c.source_offset - 1).max(0)));
                    }
                } else {
                    delta = delta.max(0);
                }
                delta
            }
            TrimEdge::End => {
                let max_len = bounds.map_or(c.length, |(map, frames)| {
                    available(&map, (frames - c.source_offset).max(0)).max(c.length)
                });
                (at - c.start).clamp(1, max_len) - c.length
            }
        };
        Change::Trim(self.edge, delta)
    }
}

fn available(map: &ConstantTempoMap, frames: i64) -> i64 {
    let ticks = map.samples_to_ticks(Samples(frames));
    if map.ticks_to_samples(ticks).get() <= frames {
        ticks.get()
    } else {
        (ticks.get() - 1).max(0)
    }
}

impl Change {
    pub fn commit(self, c: &ClipView, auto: bool, intents: &mut Intents) {
        match self {
            Self::Trim(_, 0) | Self::Repeat(0) => return,
            Self::Trim(edge, delta) => {
                intents.action(ModelAction::BeginGesture("Trim Clip".into()));
                intents.action(ModelAction::Edit(EditCommand::TrimClip {
                    clip: c.id,
                    edge,
                    delta: Ticks(delta),
                }));
                if auto {
                    intents.action(ModelAction::Crossfade {
                        clips: vec![c.id],
                        enabled: true,
                    });
                }
            }
            Self::Repeat(count) => {
                intents.action(ModelAction::BeginGesture("Repeat Clip".into()));
                let mut id = c.id;
                for _ in 0..count {
                    let next = ClipId::new();
                    intents.action(ModelAction::Edit(EditCommand::DuplicateClips {
                        clips: vec![id],
                        new_ids: vec![next],
                    }));
                    id = next;
                }
            }
        }
        intents.action(ModelAction::EndGesture);
    }

    pub fn paint(
        self,
        ui: &Ui,
        lanes: Rect,
        top: f32,
        height: f32,
        c: &ClipView,
        x: &dyn Fn(f64) -> f32,
    ) {
        let p = ui.painter().with_clip_rect(lanes);
        let accent = theme::signal::AQUA;
        let outline = |start: i64, end: i64| {
            let r = Rect::from_min_max(
                Pos2::new(x(start as f64), top),
                Pos2::new(x(end as f64), top + height),
            );
            p.rect(
                r,
                3,
                accent.gamma_multiply(0.15),
                Stroke::new(1.5, accent),
                StrokeKind::Inside,
            );
        };
        let (edge, label) = match self {
            Self::Trim(side, delta) => {
                let left = side == TrimEdge::Start;
                let start = if left { c.start + delta } else { c.start };
                let end = if left { c.end() } else { c.end() + delta };
                outline(start, end);
                (
                    if left { start } else { end },
                    format!("Trim · {} ticks", end - start),
                )
            }
            Self::Repeat(count) => {
                for i in 1..=count {
                    outline(c.start + i * c.length, c.end() + i * c.length);
                }
                (c.end() + count * c.length, format!("Repeat · +{count}"))
            }
        };
        let edge = x(edge as f64);
        p.vline(edge, lanes.y_range(), Stroke::new(1., accent));
        let width = 158.;
        let left = (edge + 6.).min(lanes.right() - width).max(lanes.left());
        let badge = Rect::from_min_size(Pos2::new(left, top + 3.), Vec2::new(width, 20.));
        p.rect_filled(badge, 4, BG);
        p.text(
            badge.center(),
            Align2::CENTER_CENTER,
            label,
            theme::mono(11.),
            accent,
        );
    }
}
