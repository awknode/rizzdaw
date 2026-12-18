//! Consumer-owned headless scalar adapter over the shared Forge control model.
//!
//! This module is control/UI-thread machinery only. It uses the canonical
//! `rizz-vm` transaction for conversion, freshness and cancellation semantics,
//! while VST3 host automation notification remains adapter-owned.
use super::*;
use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::{
    Draft, Target,
    control::{Gesture, ScalarControl, ScalarGestureEnd, ScalarTransaction},
};

struct SharedScalarGesture {
    index: usize,
    revision: u64,
    draft: Draft,
    transaction: ScalarTransaction,
}

/// Headless scalar session binding for one host editor instance.
///
/// The adapter mirrors the seven currently host-backed continuous scalars into
/// a validated canonical draft at gesture begin. Continuous wire values are
/// normalized positions for this first-phase subset, so the shared control's
/// canonical normalized value is exactly the VST3 normalized value. Structural
/// patch replacement and host automation remain outside scalar transactions.
pub(crate) struct HeadlessScalarAdapter {
    channel: HostGestureChannel,
    gesture: Option<SharedScalarGesture>,
}

#[allow(dead_code)] // View binding is next; teardown already uses close_without_writeback.
impl HeadlessScalarAdapter {
    pub(crate) fn new(channel: HostGestureChannel) -> Self {
        Self {
            channel,
            gesture: None,
        }
    }

    fn begin_transaction(&self, key: &str, index: usize) -> Option<SharedScalarGesture> {
        let control = self.channel.control.lock().ok()?;
        let mut patch: serde_json::Value = serde_json::from_str(&control.patch_json).ok()?;
        if !patch.get("set").is_some_and(|set| set.is_object()) {
            patch["set"] = serde_json::json!({});
        }
        let set = patch.get_mut("set")?.as_object_mut()?;
        for scalar in 0..7 {
            let value = f64::from_bits(control.current_params.values[scalar].load(Relaxed));
            set.insert(DESCRIPTORS[scalar].key.into(), serde_json::json!(value));
        }
        drop(control);

        // The VST3 adapter has no RizzDAW track/device identity. This draft is
        // an interaction mirror only; publication remains the host parameter
        // bank rather than a document Apply request.
        let target = Target {
            track: TrackId::from_u128(0x0046_4f52_4745_504c_5547_494e_0000_0001),
            slot: DeviceId::from_u128(0x0046_4f52_4745_504c_5547_494e_0000_0002),
            revision: 0,
        };
        let draft = Draft::new(target, patch).ok()?;
        let transaction = ScalarTransaction::begin(&draft, key)?;
        Some(SharedScalarGesture {
            index,
            revision: self.channel.revision(index),
            draft,
            transaction,
        })
    }

    pub(crate) fn begin(&mut self, key: &str) -> tresult {
        let Some(index) = DESCRIPTORS[..7]
            .iter()
            .position(|descriptor| descriptor.key == key)
        else {
            return kInvalidArgument;
        };
        if self.gesture.is_some() {
            return kResultFalse;
        }
        let Some(gesture) = self.begin_transaction(key, index) else {
            return kResultFalse;
        };
        let result = self.channel.begin_edit(index);
        if result == kResultOk {
            self.gesture = Some(gesture);
        }
        result
    }

    fn fresh(gesture: &SharedScalarGesture, channel: &HostGestureChannel) -> bool {
        channel.revision(gesture.index) == gesture.revision
    }

    fn change(&mut self, input: Gesture) -> tresult {
        let Some(gesture) = self.gesture.as_mut() else {
            return kResultFalse;
        };
        if !Self::fresh(gesture, &self.channel) {
            return kResultFalse;
        }
        match gesture.transaction.change(&mut gesture.draft, input) {
            Ok(true) => {
                let normalized = gesture.transaction.control().normalized();
                self.channel.perform_edit(gesture.index, normalized)
            }
            Ok(false) => kResultOk,
            Err(_) => kResultFalse,
        }
    }

    pub(crate) fn change_position(&mut self, value: f64) -> tresult {
        if !(0.0..=1.0).contains(&value) {
            return kResultFalse;
        }
        self.change(Gesture::SetPosition(value))
    }

    pub(crate) fn step(&mut self, units: f64) -> tresult {
        if !units.is_finite() {
            return kResultFalse;
        }
        self.change(Gesture::Step(units))
    }

    pub(crate) fn change_plain(&mut self, plain: f64) -> tresult {
        if !plain.is_finite() {
            return kResultFalse;
        }
        self.change(Gesture::SetPlain(plain))
    }

    pub(crate) fn type_text(&mut self, text: &str) -> tresult {
        self.change(Gesture::Type(text.into()))
    }

    pub(crate) fn reset(&mut self) -> tresult {
        self.change(Gesture::Reset)
    }

    fn finish(&mut self, cancel: bool, close: bool) -> tresult {
        let Some(mut gesture) = self.gesture.take() else {
            return kResultFalse;
        };
        let fresh = Self::fresh(&gesture, &self.channel);
        let mut result = if fresh || close {
            kResultOk
        } else {
            kResultFalse
        };
        if !close && fresh {
            let end = if cancel {
                gesture.transaction.cancel(&mut gesture.draft)
            } else {
                gesture.transaction.commit(&mut gesture.draft)
            };
            match end {
                Ok(ScalarGestureEnd::Cancel { restored: true }) => {
                    if let Some(control) =
                        ScalarControl::bind(&gesture.draft, DESCRIPTORS[gesture.index].key)
                    {
                        let restore = self
                            .channel
                            .perform_edit(gesture.index, control.normalized());
                        if restore != kResultOk {
                            result = restore;
                        }
                    } else {
                        result = kResultFalse;
                    }
                }
                Ok(ScalarGestureEnd::Cancel { restored: false })
                | Ok(ScalarGestureEnd::Commit { .. }) => {}
                Err(_) => result = kResultFalse,
            }
        }
        // Closing the editor never writes a baseline or current value back.
        // It only closes the host gesture so automation recording is not left open.
        let end = self.channel.end_edit(gesture.index);
        if result == kResultOk { end } else { result }
    }

    pub(crate) fn commit(&mut self) -> tresult {
        self.finish(false, false)
    }

    pub(crate) fn cancel(&mut self) -> tresult {
        self.finish(true, false)
    }

    pub(crate) fn close_without_writeback(&mut self) -> tresult {
        self.finish(false, true)
    }
}
