//! Pure, model-independent views owned by T-21.
//!
//! These views receive plain snapshots (`MixerStripData`, `DeviceChainData`,
//! scope samples) and return user intent as `rizz_core` edit commands plus a
//! few view-specific actions. They intentionally do **not** use
//! `crate::model::UiModel`; the application/model layer (T-22) adapts document,
//! engine and queue data into these snapshots and consumes the emitted events.

pub mod arrange;
pub mod devices;
pub mod forge;
pub mod mixer;
pub mod visualizer;

use std::collections::HashMap;

use egui::{Id, Response, Role, Sense, Ui, Vec2, WidgetInfo};
use rizz_core::edit::EditCommand;

/// Keep the row's existing selection target and accessible name, but fit its
/// visible title to the space left by adjacent controls.
fn track_title(
    ui: &Ui,
    row: &Response,
    rect: egui::Rect,
    align: egui::Align2,
    name: &str,
    font: egui::FontId,
    color: egui::Color32,
) {
    let painter = ui.painter_at(rect);
    let mut job = egui::text::LayoutJob::simple_singleline(name.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = painter.layout_job(job);
    if galley.elided && ui.rect_contains_pointer(rect) {
        row.clone().on_hover_text(name);
    }
    painter.galley(
        align.align_size_within_rect(galley.size(), rect).min,
        galley,
        color,
    );
}

use crate::widgets::meter::{
    HOLD_FALL_DB_PER_S, HOLD_SECONDS, MeterBallistics, Orientation, lin_to_db, paint_meter,
};

/// One stereo meter snapshot in linear amplitude (R-DSP-06).
///
/// The UI applies all display ballistics (instant attack, decay, peak-hold and
/// the clip latch) at frame rate. Keep this type independent from the Wave-2
/// model projection; adapters can construct it directly from `MeterFrame`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StereoMeterData {
    /// Left sample peak, linear.
    pub peak_l: f32,
    /// Right sample peak, linear.
    pub peak_r: f32,
    /// Left RMS (300 ms engine window), linear.
    pub rms_l: f32,
    /// Right RMS (300 ms engine window), linear.
    pub rms_r: f32,
}

/// Required mixer-meter release rate (R-DSP-06): 20 dB/s.
///
/// The shared Wave-1 meter widget currently hard-codes a different release
/// constant. The pure views therefore own the R-DSP-06 ballistics update while
/// reusing the shared meter painting code, avoiding edits outside this task's
/// ownership. Peak-hold timing/fall rate and the clip latch intentionally match
/// the shared widget.
pub const METER_RELEASE_DB_PER_S: f32 = 20.0;

/// Advances stereo meter ballistics with instant attack and exactly
/// [`METER_RELEASE_DB_PER_S`] release. Returns `true` while anything is still
/// moving, so callers can request a repaint.
pub fn update_meter_ballistics(
    state: &mut MeterBallistics,
    reading: StereoMeterData,
    dt: f32,
) -> bool {
    let peaks = [lin_to_db(reading.peak_l), lin_to_db(reading.peak_r)];
    let rmss = [lin_to_db(reading.rms_l), lin_to_db(reading.rms_r)];
    let mut moving = false;
    for ch in 0..2 {
        let fall = |cur: f32, target: f32| {
            if target >= cur {
                target
            } else {
                (cur - METER_RELEASE_DB_PER_S * dt).max(target)
            }
        };
        state.peak[ch] = fall(state.peak[ch], peaks[ch]);
        state.rms[ch] = fall(state.rms[ch], rmss[ch]);
        if peaks[ch] >= state.hold[ch] {
            state.hold[ch] = peaks[ch];
            state.hold_age[ch] = 0.0;
        } else {
            state.hold_age[ch] += dt;
            if state.hold_age[ch] > HOLD_SECONDS {
                state.hold[ch] = (state.hold[ch] - HOLD_FALL_DB_PER_S * dt).max(state.peak[ch]);
            }
        }
        if peaks[ch] >= 0.0 {
            state.clipped = true;
        }
        moving |= state.peak[ch] > peaks[ch] + 0.01
            || state.rms[ch] > rmss[ch] + 0.01
            || state.hold[ch] > state.peak[ch] + 0.01;
    }
    moving
}

/// A stereo meter using the T-21 pure input type and R-DSP-06 ballistics.
///
/// Interaction and painting intentionally mirror the shared `StereoMeter`
/// widget: click resets the clip latch, accessibility exposes peak level, and
/// painting uses the shared meter renderer.
#[allow(clippy::too_many_arguments)]
pub fn stereo_meter(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    reading: StereoMeterData,
    label: impl Into<String>,
    size: Vec2,
    orientation: Orientation,
    enabled: bool,
) -> Response {
    let label = label.into();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let id = ui.make_persistent_id(id_salt);
    let mut b: MeterBallistics = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    if update_meter_ballistics(&mut b, reading, dt) {
        ui.ctx().request_repaint();
    }
    if response.clicked() {
        b.clipped = false;
    }
    ui.data_mut(|d| d.insert_temp(id, b));
    let level = f64::from(b.peak[0].max(b.peak[1]));
    let clipped = b.clipped;
    let info_label = label.clone();
    response.widget_info(|| {
        let mut i = WidgetInfo::new(Role::Meter);
        i.label = Some(info_label.clone());
        i.value = Some(level);
        i.current_text_value = Some(if clipped {
            format!("{level:.1} dBFS, clipped")
        } else {
            format!("{level:.1} dBFS")
        });
        i
    });
    if ui.is_rect_visible(rect) {
        let st = crate::widgets::InteractState::new(ui, &response, enabled);
        paint_meter(ui, rect, &b, orientation, &st);
    }
    response.on_hover_text(format!("{} — click to reset the clip indicator", label))
}

/// A document edit or one edge of a continuous undo gesture (SPEC §3.4).
///
/// Continuous controls emit `BeginGesture` once, followed by any number of
/// `Command` events, followed by one `EndGesture`. Discrete edits are emitted
/// as a bare `Command`.
#[derive(Debug, Clone, PartialEq)]
pub enum EditEvent {
    /// Starts one undo gesture. The label is suitable for the undo menu.
    BeginGesture(String),
    /// A pure document edit.
    Command(EditCommand),
    /// Ends the innermost gesture started by this view.
    EndGesture,
}

/// Tracks active continuous-control gestures by egui widget id.
///
/// The tracker is view-local UI state; it never belongs in the document model.
/// It is deliberately small and deterministic, which makes the exact event
/// stream testable with `egui_kittest`.
#[derive(Debug, Default)]
pub struct GestureTracker {
    labels: HashMap<Id, String>,
}

impl GestureTracker {
    /// Retire an interrupted control. The caller emits EndGesture iff true.
    fn cancel(&mut self, id: Id) -> bool {
        self.labels.remove(&id).is_some()
    }

    /// Emits `cmd` (when present) and the appropriate gesture boundaries for
    /// `response`. Call this once per control per frame, even when the value
    /// did not change, so a release always closes the gesture.
    pub fn command(
        &mut self,
        out: &mut Vec<EditEvent>,
        response: &Response,
        label: &str,
        cmd: Option<EditCommand>,
    ) {
        self.commands(out, response, label, cmd);
    }

    /// Like [`Self::command`], but for an interaction that changes several
    /// parameters in the same gesture (for example a 2-D filter handle).
    pub fn commands(
        &mut self,
        out: &mut Vec<EditEvent>,
        response: &Response,
        label: &str,
        cmds: impl IntoIterator<Item = EditCommand>,
    ) {
        let id = response.id;
        let active = self.labels.contains_key(&id);
        if response.dragged() && !active {
            self.labels.insert(id, label.to_owned());
            out.push(EditEvent::BeginGesture(label.to_owned()));
        }
        for cmd in cmds {
            out.push(EditEvent::Command(cmd));
        }
        if response.drag_stopped()
            && let Some(label) = self.labels.remove(&id)
        {
            let _ = label; // The end marker applies to the innermost gesture.
            out.push(EditEvent::EndGesture);
        }
    }

    /// Whether a gesture is active for `id` (tests and diagnostics).
    #[must_use]
    pub fn is_active(&self, id: Id) -> bool {
        self.labels.contains_key(&id)
    }
}

/// Converts a UI dB value to the checked core type. Returns `None` for values
/// the document contract rejects (NaN or positive infinity).
#[must_use]
pub fn core_db(db: f32) -> Option<rizz_core::Db> {
    rizz_core::Db::new(db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meter_ballistics_have_instant_attack_and_20_db_per_second_release() {
        let loud = StereoMeterData {
            peak_l: 0.5,
            peak_r: 0.25,
            rms_l: 0.4,
            rms_r: 0.2,
        };
        let silence = StereoMeterData::default();
        let mut b = MeterBallistics::default();
        update_meter_ballistics(&mut b, loud, 1.0 / 60.0);
        let peak_after_attack = b.peak[0];
        assert!((peak_after_attack - lin_to_db(0.5)).abs() < 1e-4);

        update_meter_ballistics(&mut b, silence, 0.5);
        assert!(
            (b.peak[0] - (peak_after_attack - 10.0)).abs() < 1e-4,
            "0.5 s at 20 dB/s must fall exactly 10 dB: {}",
            b.peak[0]
        );
        update_meter_ballistics(&mut b, silence, 0.5);
        assert!(
            (b.peak[0] - (peak_after_attack - 20.0)).abs() < 1e-4,
            "1.0 s at 20 dB/s must fall exactly 20 dB: {}",
            b.peak[0]
        );
    }

    #[test]
    fn core_db_rejects_nan_and_positive_infinity() {
        assert!(core_db(f32::NEG_INFINITY).is_some());
        assert!(core_db(6.0).is_some());
        assert!(core_db(f32::NAN).is_none());
        assert!(core_db(f32::INFINITY).is_none());
    }
}
