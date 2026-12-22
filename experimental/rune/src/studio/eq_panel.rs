//! Studio host for UIW09. Only the visible-panel poll schedules work. The
//! view and event handlers consume a revision-pinned static response.

use crate::workspace_ui::eq::{self, EqBand, EqHost, EqIntent, EqModel, EqUi};
use crate::{Studio, eq_response};
use rizz_core::{BuiltinKind, DeviceKind, DeviceSlot, ProjectId, TrackId};
use rizz_dsp::{FilterMode, equalizer};
use rune::{Cx, El, Tx, col, row, text};
use std::sync::{Arc, mpsc};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    session: ProjectId,
    track: Option<TrackId>,
    revision: u64,
    rate: u32,
}

impl Stamp {
    fn read(s: &Studio) -> Self {
        Self {
            session: s.session_id,
            track: s.song.doc().tracks().get(s.track).map(|t| t.id()),
            revision: s.song.ctl.document_revision(),
            rate: s.song.ctl.render_rate(),
        }
    }
}

struct Gesture {
    id: u64,
    band: String,
    index: usize,
    values: [Option<f32>; 3],
}

#[derive(Default)]
pub(crate) struct State {
    ui: EqUi,
    gesture: Option<Gesture>,
    stamp: Option<Stamp>,
    slot: Option<Arc<DeviceSlot>>,
    model: Option<EqModel>,
    job: Option<(Stamp, mpsc::Receiver<Option<EqModel>>)>,
    failed: bool,
}

fn target(s: &Studio) -> Option<Arc<DeviceSlot>> {
    let track = s.song.doc().tracks().get(s.track)?;
    rizz_engine::freeze::ensure_editable(track).ok()?;
    track
        .devices()
        .iter()
        .find(|slot| {
            slot.enabled() && matches!(slot.kind(), DeviceKind::Builtin(BuiltinKind::Equalizer))
        })
        .cloned()
}

fn build(stamp: Stamp, slot: &DeviceSlot) -> Option<EqModel> {
    let response = eq_response::compute(slot, stamp.rate)?.to_vec();
    let key = format!("{}-{}-{}", stamp.session, slot.id(), stamp.rate);
    let settings = equalizer::bands(|_, d| slot.params().get(d.key));
    let solo = settings.iter().any(|b| b.enabled && b.solo);
    let mut bands = Vec::new();
    for (index, b) in settings.iter().enumerate() {
        // UIW09's Y axis always writes gain, even on pointer down. Only
        // offer handles where that gesture has a truthful interpretation.
        if solo
            || !b.enabled
            || b.hz > stamp.rate as f32 * 0.5
            || b.db.abs() > eq::EQ_GAIN_SPAN_DB * 0.5
            || !matches!(
                b.mode,
                FilterMode::Peak | FilterMode::LowShelf | FilterMode::HighShelf
            )
        {
            continue;
        }
        let row = &equalizer::ROWS[index];
        bands.push(EqBand {
            key: format!("{key}:{index}"),
            label: format!("B{}", index + 1),
            freq_hz: b.hz,
            gain_db: b.db,
            q: b.q,
            min_gain_db: row[3].min.max(-eq::EQ_GAIN_SPAN_DB * 0.5),
            max_gain_db: row[3].max.min(eq::EQ_GAIN_SPAN_DB * 0.5),
            min_q: row[4].min,
            max_q: row[4].max,
        });
    }
    Some(EqModel {
        key,
        bands,
        response,
        sample_rate: stamp.rate as f32,
        revision: stamp.revision,
    })
}

fn update(s: &mut Studio, capture: bool) -> bool {
    let stamp = Stamp::read(s);
    let mut changed = s.eq_panel.stamp != Some(stamp);
    if changed {
        let slot = target(s);
        let state = &mut s.eq_panel;
        state.ui = EqUi::default();
        state.gesture = None;
        state.failed = false;
        // Unrelated document edits often retain the same immutable slot.
        if state.stamp.is_some_and(|old| {
            old.session == stamp.session && old.track == stamp.track && old.rate == stamp.rate
        }) && slot
            .as_ref()
            .zip(state.slot.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
        {
            if let Some(model) = &mut state.model {
                model.revision = stamp.revision;
            }
        } else {
            state.model = None;
        }
        state.slot = slot;
        state.stamp = Some(stamp);
    }

    let state = &mut s.eq_panel;
    // A changed selection replaces the requested target, never queues a
    // second job. Drain even stale completions before admitting a new one.
    loop {
        if let Some((requested, rx)) = &state.job {
            let result = if capture {
                rx.recv().ok().flatten()
            } else {
                match rx.try_recv() {
                    Ok(model) => model,
                    Err(mpsc::TryRecvError::Empty) => return changed,
                    Err(mpsc::TryRecvError::Disconnected) => None,
                }
            };
            if *requested == stamp {
                state.failed = result.is_none();
                state.model = result;
                changed = true;
            }
            state.job = None;
        }
        let Some(slot) = &state.slot else {
            return changed;
        };
        if state.model.is_some() || state.failed {
            return changed;
        }
        let slot = Arc::clone(slot);
        let (tx, rx) = mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("eq-response".into())
            .spawn(move || {
                let _ = tx.send(build(stamp, &slot));
            })
            .is_err()
        {
            state.failed = true;
            return true;
        }
        state.job = Some((stamp, rx));
        if !capture {
            return changed;
        }
    }
}

/// Call from the existing poll only while mounted and visible.
pub(crate) fn sync(s: &mut Studio, tx: &mut Tx) -> bool {
    let changed = update(s, false);
    if s.eq_panel.job.is_some() {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    if changed {
        tx.invalidate_memos_by_prefix("eq-panel");
        tx.instant();
    }
    changed
}

pub(crate) fn interrupt(s: &mut Studio) {
    let state = &mut s.eq_panel;
    state.ui.drag = None;
    state.ui.entry = None;
    state.ui.entry_error = None;
    state.gesture = None;
}

/// Blocking scene setup only. Never call from a live poll, view or callback.
pub(crate) fn prepare_capture(s: &mut Studio) {
    update(s, true);
}

impl EqHost for Studio {
    fn eq_ui(&self) -> &EqUi {
        &self.eq_panel.ui
    }
    fn eq_ui_mut(&mut self) -> &mut EqUi {
        &mut self.eq_panel.ui
    }
    fn eq_model(&self, key: &str) -> Option<&EqModel> {
        self.eq_panel
            .model
            .as_ref()
            .filter(|model| model.key == key && self.eq_panel.stamp == Some(Stamp::read(self)))
    }

    fn emit_eq(&mut self, intent: EqIntent) {
        let stamp = Stamp::read(self);
        let state = &mut self.eq_panel;
        if state.stamp != Some(stamp) {
            state.gesture = None;
            return;
        }
        let (Some(track), Some(slot), Some(model)) = (stamp.track, &state.slot, &state.model)
        else {
            return;
        };
        let (band, id, edit) = match intent {
            EqIntent::BeginGesture { band, gesture_id } => {
                state.gesture = None;
                if model.bands.iter().any(|b| b.key == band)
                    && let Some(index) = band.split_once(':').and_then(|(_, i)| i.parse().ok())
                {
                    state.gesture = Some(Gesture {
                        id: gesture_id,
                        band,
                        index,
                        values: [None; 3],
                    });
                }
                return;
            }
            EqIntent::SetFreq {
                band,
                hz,
                gesture_id,
            } => (band, gesture_id, Some((0, hz))),
            EqIntent::SetGain {
                band,
                db,
                gesture_id,
            } => (band, gesture_id, Some((1, db))),
            EqIntent::SetQ {
                band,
                q,
                gesture_id,
            } => (band, gesture_id, Some((2, q))),
            EqIntent::EndGesture { band, gesture_id } => (band, gesture_id, None),
        };
        let Some(mut gesture) = state.gesture.take() else {
            return;
        };
        if gesture.id != id || gesture.band != band {
            return;
        }
        if let Some((axis, value)) = edit {
            gesture.values[axis] = Some(value);
            state.gesture = Some(gesture);
        } else if gesture.values.iter().any(Option::is_some) {
            let device = slot.id();
            if crate::forge::pending(self) {
                self.notice = "Apply or cancel the Forge draft before editing EQ".into();
                return;
            }
            // Only End writes. Cancel emits no values and leaves no open
            // controller gesture, no partial edit, and no undo entry.
            self.run(|ctl| {
                ctl.set_eq_band(track, device, stamp.revision, gesture.index, gesture.values)
            });
        }
    }
}

pub(crate) fn view(s: &Studio, cx: &mut Cx<Studio>, w: f32, h: f32) -> El {
    let t = s.direction().tokens();
    let state = &s.eq_panel;
    let mut panel = col()
        .key("eq-panel")
        .size(w, h)
        .scroll(rune::ScrollSpec::default());
    let current = state.stamp == Some(Stamp::read(s));
    if current && let Some(model) = &state.model {
        let caption = if model.bands.is_empty() {
            "Static EQ · No editable bell or shelf handles in this range"
        } else {
            "Static EQ · Drag bell or shelf · Enter Hz · Page Up/Down Q"
        };
        let content = eq::view(s, cx, t, model)
            .min_w(eq::EQ_WIDTH)
            .min_h(eq::EQ_HEIGHT);
        panel = panel.child(
            text(caption)
                .font(crate::design::CAPTION)
                .color(t.secondary),
        );
        return panel.child(
            row()
                .w(w)
                .min_h(eq::EQ_HEIGHT + 40.)
                .scroll_x()
                .child(content),
        );
    }
    let status = if current && state.failed {
        "EQ response unavailable"
    } else if current && state.slot.is_none() {
        "Select an unfrozen track with an enabled Equalizer"
    } else {
        "Preparing EQ response…"
    };
    panel.child(text(status).font(crate::design::CAPTION).color(t.secondary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq::{EqAction, dispatch_eq};
    use rizz_core::edit::DeviceTarget;

    #[test]
    fn latest_selection_and_one_undo_for_both_axes() -> anyhow::Result<()> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let mut s = Studio::new(crate::score::Score::load(&path, true)?);
        for index in [0, 1] {
            let id = s.song.doc().tracks()[index].id();
            s.song
                .ctl
                .insert_builtin(DeviceTarget::Track(id), 0, BuiltinKind::Equalizer)?;
        }
        s.track = 0;
        assert!(update(&mut s, false));
        assert!(s.eq_panel.job.is_some());
        s.track = 1;
        prepare_capture(&mut s);
        let before = s.song.doc().clone();
        let track = before.tracks()[1].id();
        let slot = &before.tracks()[1].devices()[0];
        let model = s.eq_panel.model.as_ref().unwrap();
        assert!(model.key.contains(&slot.id().to_string()));
        assert_eq!(model.response.len(), 64);
        let band = model.bands[4].key.clone();
        let revision = model.revision;
        let history = s.song.ctl.undo_stack().undo_len();
        assert!(
            s.song
                .ctl
                .set_eq_band(track, slot.id(), revision, 4, [Some(800.), Some(99.), None])
                .is_err()
        );
        assert!(Arc::ptr_eq(&before, s.song.doc()));
        for cancel in [true, false] {
            dispatch_eq(
                &mut s,
                EqAction::Begin {
                    band: band.clone(),
                    revision,
                    q_mode: false,
                },
            );
            dispatch_eq(
                &mut s,
                EqAction::Update {
                    band: band.clone(),
                    freq_hz: 800.,
                    vertical: 4.,
                },
            );
            assert!(Arc::ptr_eq(&before, s.song.doc()));
            let action = if cancel {
                EqAction::Cancel { band: band.clone() }
            } else {
                EqAction::End { band: band.clone() }
            };
            dispatch_eq(&mut s, action);
        }
        let edited = s.song.doc().tracks()[1].devices()[0].params();
        assert_eq!(edited.get("band5_freq_hz"), Some(800.));
        assert_eq!(edited.get("band5_gain_db"), Some(4.));
        assert_eq!(s.song.ctl.undo_stack().undo_len(), history + 1);
        assert!(s.song.ctl.undo()?);
        assert!(Arc::ptr_eq(&before, s.song.doc()));
        assert!(
            s.song
                .ctl
                .set_eq_band(track, slot.id(), revision, 4, [Some(900.), None, None])
                .is_err()
        );
        Ok(())
    }
}
