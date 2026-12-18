//! Host-neutral filter-response direct-manipulation contract.
//!
//! The canonical response uses a logarithmic frequency axis that exactly
//! matches the cutoff descriptor's normalized wire taper. Drag transactions
//! therefore receive normalized horizontal travel rather than physical Hz
//! travel. Vertical input is normalized resonance amount. Hosts own pixels,
//! input routing and drawing; this contract owns canonical keys, conversion,
//! atomic two-scalar mutation and exact cancellation.

use super::analysis::Response;
use super::control::ScalarGestureEnd;
use super::direct::{
    DirectScalar, restore_representation as restore_scalar_representation, write_wires,
};
use super::{Draft, Target};

/// Canonical scalar keys controlled by one filter-response handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilterKeys {
    pub cutoff: &'static str,
    pub resonance: &'static str,
}

/// Normalized handle state for the canonical response preview.
///
/// `x` is horizontal position on the log-frequency axis. `resonance` is the
/// normalized resonance amount; it is intentionally not a decibel y position
/// because response gain depends on mode, cascade, drive and frequency. Hosts
/// choose the visual y mapping while sharing the same canonical handle state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilterHandleLayout {
    pub x: f32,
    pub resonance: f32,
}

pub fn handle_layout(response: &Response) -> FilterHandleLayout {
    FilterHandleLayout {
        x: response.cutoff_x(),
        resonance: response.resonance().clamp(0., 1.),
    }
}

impl FilterKeys {
    /// Resolve the canonical keys for filter `n` (`1..=2`). Keeping this
    /// table shared prevents every host from duplicating fixed key strings.
    pub fn for_filter(n: usize) -> Option<Self> {
        match n {
            1 => Some(Self {
                cutoff: "filter1.cutoff",
                resonance: "filter1.resonance",
            }),
            2 => Some(Self {
                cutoff: "filter2.cutoff",
                resonance: "filter2.resonance",
            }),
            _ => None,
        }
    }

    pub fn accessibility_caption(self) -> &'static str {
        "cutoff frequency and resonance"
    }
}

/// One direct-manipulation gesture on a filter frequency response.
///
/// `change` receives cumulative deltas measured from pointer-down. Horizontal
/// delta is normalized travel across the canonical log-frequency response
/// axis; positive moves cutoff upward. Vertical delta is normalized resonance
/// amount; positive increases resonance. Both scalars are validated and then
/// written in one draft revision. Values saturate at descriptor range ends.
/// Exact zero deltas use the captured baseline wire values directly, so
/// taper round-trips cannot make an exact reversal look changed.
///
/// Cutoff is a canonical matrix destination, so the drag also maintains the
/// draft's last-touched destination feedback while active and restores the
/// pre-gesture or newer unrelated feedback on cancel/no-op commit.
///
/// The drag is unavailable while the filter mode is `off`: a flat response
/// must not present a handle whose motion cannot affect the current sound.
#[derive(Clone, Debug)]
pub struct FilterDrag {
    target: Target,
    cutoff: DirectScalar,
    resonance: DirectScalar,
    restore_last: Option<&'static str>,
    touched_destination: bool,
}

impl FilterDrag {
    pub fn begin(draft: &Draft, n: usize) -> Option<Self> {
        let keys = FilterKeys::for_filter(n)?;
        if draft.value(&format!("filter{n}.mode"))?.as_str()? == "off" {
            return None;
        }
        Some(Self {
            target: draft.target(),
            cutoff: DirectScalar::bind(draft, keys.cutoff)?,
            resonance: DirectScalar::bind(draft, keys.resonance)?,
            restore_last: draft.last_touched(),
            touched_destination: false,
        })
    }

    fn validate_draft(&self, draft: &Draft) -> Result<(), String> {
        if draft.target() != self.target {
            return Err("Stale Forge filter drag target".into());
        }
        self.cutoff
            .validate(draft, "Stale Forge filter drag control")?;
        self.resonance
            .validate(draft, "Stale Forge filter drag control")?;
        Ok(())
    }

    fn restore_representation(&self, draft: &mut Draft) -> Result<bool, String> {
        restore_scalar_representation(draft, &[&self.cutoff, &self.resonance])
    }

    fn observe_external_touch(&mut self, draft: &Draft) {
        // Before the drag first writes cutoff, the visible last-touched value
        // is the state cancellation must return to. Afterwards, a different
        // value means an unrelated control was touched between drag updates;
        // preserve that newer host feedback rather than rewinding it.
        if !self.touched_destination || draft.last_touched() != Some(self.cutoff.control.key()) {
            self.restore_last = draft.last_touched();
        }
    }

    fn restore_metadata(&self, draft: &mut Draft) {
        if self.touched_destination
            && draft.last_touched() == Some(self.cutoff.control.key())
            && draft.last_touched() != self.restore_last
        {
            draft.last = self.restore_last;
            draft.bumped();
        }
    }

    fn finish_noop(&self, draft: &mut Draft) -> Result<(), String> {
        self.restore_representation(draft)?;
        self.restore_metadata(draft);
        Ok(())
    }

    /// Apply cumulative normalized deltas from the beginning of the drag.
    /// Returns whether either canonical wire value changed.
    pub fn change(
        &mut self,
        draft: &mut Draft,
        cutoff_delta: f64,
        resonance_delta: f64,
    ) -> Result<bool, String> {
        self.validate_draft(draft)?;
        self.observe_external_touch(draft);
        let cutoff_next = self.cutoff.next_position_wire(cutoff_delta)?;
        let resonance_next = self.resonance.next_position_wire(resonance_delta)?;

        let cutoff_changed = cutoff_next != *self.cutoff.control.value();
        let resonance_changed = resonance_next != *self.resonance.control.value();
        if !cutoff_changed && !resonance_changed {
            return Ok(false);
        }

        let mut wires = Vec::new();
        if cutoff_changed {
            wires.push((&self.cutoff, cutoff_next));
        }
        if resonance_changed {
            wires.push((&self.resonance, resonance_next));
        }
        write_wires(draft, &wires)?;
        if cutoff_changed {
            self.touched_destination = true;
        }

        self.cutoff.refresh(draft)?;
        self.resonance.refresh(draft)?;
        Ok(true)
    }

    /// End the drag normally. Exact reversal restores the baseline
    /// representation, including originally implicit values.
    pub fn commit(self, draft: &mut Draft) -> Result<ScalarGestureEnd, String> {
        self.validate_draft(draft)?;
        let changed = self.cutoff.control.value() != &self.cutoff.baseline
            || self.resonance.control.value() != &self.resonance.baseline;
        if !changed {
            self.finish_noop(draft)?;
        }
        Ok(ScalarGestureEnd::Commit { changed })
    }

    /// End the drag as a cancellation, restoring the exact filter scalar
    /// representation captured at `begin` without replacing unrelated draft edits.
    pub fn cancel(self, draft: &mut Draft) -> Result<ScalarGestureEnd, String> {
        self.validate_draft(draft)?;
        let restored = self.restore_representation(draft)?;
        self.restore_metadata(draft);
        Ok(ScalarGestureEnd::Cancel { restored })
    }
}
