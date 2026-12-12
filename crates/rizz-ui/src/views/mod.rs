//! Pure, model-independent views owned by T-21.
//!
//! These views receive plain snapshots (`MixerStripData`, `DeviceChainData`,
//! scope samples) and return user intent as `rizz_core` edit commands plus a
//! few view-specific actions. They intentionally do **not** use
//! `crate::model::UiModel`; the application/model layer (T-22) adapts document,
//! engine and queue data into these snapshots and consumes the emitted events.

pub mod devices;
pub mod mixer;
pub mod visualizer;

use std::collections::HashMap;

use egui::{Id, Response};
use rizz_core::edit::EditCommand;

use crate::model::MeterReading;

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

impl From<StereoMeterData> for MeterReading {
    fn from(m: StereoMeterData) -> Self {
        Self {
            peak_l: m.peak_l,
            peak_r: m.peak_r,
            rms_l: m.rms_l,
            rms_r: m.rms_r,
        }
    }
}

impl From<MeterReading> for StereoMeterData {
    fn from(m: MeterReading) -> Self {
        Self {
            peak_l: m.peak_l,
            peak_r: m.peak_r,
            rms_l: m.rms_l,
            rms_r: m.rms_r,
        }
    }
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
    fn meter_conversion_is_lossless() {
        let m = StereoMeterData {
            peak_l: 0.5,
            peak_r: 0.25,
            rms_l: 0.2,
            rms_r: 0.1,
        };
        let r: MeterReading = m.into();
        assert_eq!(r.peak_l, 0.5);
        assert_eq!(r.peak_r, 0.25);
        let back: StereoMeterData = r.into();
        assert_eq!(back, m);
    }

    #[test]
    fn core_db_rejects_nan_and_positive_infinity() {
        assert!(core_db(f32::NEG_INFINITY).is_some());
        assert!(core_db(6.0).is_some());
        assert!(core_db(f32::NAN).is_none());
        assert!(core_db(f32::INFINITY).is_none());
    }
}
