//! Host-neutral envelope direct-manipulation contract.
//!
//! Layout values are normalized analysis geometry; hosts own pixels, input
//! routing and drawing. Drag transactions mutate canonical scalar controls in
//! physical units while retaining exact pre-gesture wire representation for
//! no-op commit and cancellation.

use super::analysis::EnvelopeShape;
use super::control::{Gesture, ScalarControl, ScalarGestureEnd};
use super::{Draft, Target};
use serde_json::Value;

/// One draggable junction in the canonical envelope preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopeHandle {
    /// End of the attack segment; horizontal motion edits attack time.
    AttackEnd,
    /// End of the decay segment; horizontal motion edits decay time and
    /// vertical motion edits sustain level.
    DecayEnd,
    /// Start of the release segment; horizontal motion edits release time.
    ReleaseStart,
}

/// Canonical scalar keys controlled by one envelope handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvelopeHandleKeys {
    pub time: &'static str,
    pub level: Option<&'static str>,
}

impl EnvelopeHandle {
    /// Resolve the canonical keys for envelope `n` (`1..=3`). Keeping this
    /// table shared prevents every host from duplicating fixed key strings.
    pub fn keys(self, n: usize) -> Option<EnvelopeHandleKeys> {
        fn key(n: usize, suffix: &str) -> Option<&'static str> {
            match (n, suffix) {
                (1, "attack") => Some("env1.attack"),
                (1, "decay") => Some("env1.decay"),
                (1, "sustain") => Some("env1.sustain"),
                (1, "release") => Some("env1.release"),
                (2, "attack") => Some("env2.attack"),
                (2, "decay") => Some("env2.decay"),
                (2, "sustain") => Some("env2.sustain"),
                (2, "release") => Some("env2.release"),
                (3, "attack") => Some("env3.attack"),
                (3, "decay") => Some("env3.decay"),
                (3, "sustain") => Some("env3.sustain"),
                (3, "release") => Some("env3.release"),
                _ => None,
            }
        }
        let suffix = match self {
            Self::AttackEnd => "attack",
            Self::DecayEnd => "decay",
            Self::ReleaseStart => "release",
        };
        Some(EnvelopeHandleKeys {
            time: key(n, suffix)?,
            level: (self == Self::DecayEnd)
                .then(|| key(n, "sustain"))
                .flatten(),
        })
    }

    pub fn accessibility_caption(self) -> &'static str {
        match self {
            Self::AttackEnd => "attack time",
            Self::DecayEnd => "decay time and sustain level",
            Self::ReleaseStart => "release time",
        }
    }
}

/// Normalized position of one handle in the canonical preview.
///
/// `x` is `0..1` across attack + decay + the fixed preview hold + release.
/// `level` is amplitude `0..1`, where `1` is the top of the envelope; hosts
/// invert it when mapping to top-down screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvelopeHandleLayout {
    pub handle: EnvelopeHandle,
    pub x: f32,
    pub level: f32,
}

/// Compute the three draggable junction positions for an envelope preview.
pub fn handle_layout(shape: &EnvelopeShape) -> [EnvelopeHandleLayout; 3] {
    let total = (shape.attack_s + shape.decay_s + EnvelopeShape::PREVIEW_HOLD_S + shape.release_s)
        .max(f32::EPSILON);
    let x = |seconds: f32| (seconds / total).clamp(0., 1.);
    let sustain = shape.sustain.clamp(0., 1.);
    [
        EnvelopeHandleLayout {
            handle: EnvelopeHandle::AttackEnd,
            x: x(shape.attack_s),
            level: 1.,
        },
        EnvelopeHandleLayout {
            handle: EnvelopeHandle::DecayEnd,
            x: x(shape.attack_s + shape.decay_s),
            level: sustain,
        },
        EnvelopeHandleLayout {
            handle: EnvelopeHandle::ReleaseStart,
            x: x(shape.attack_s + shape.decay_s + EnvelopeShape::PREVIEW_HOLD_S),
            level: sustain,
        },
    ]
}

fn explicit_entry(draft: &Draft, key: &str) -> Option<Value> {
    draft.patch()["set"].as_object()?.get(key).cloned()
}

#[derive(Clone, Debug)]
struct DragParam {
    control: ScalarControl,
    baseline: Value,
    baseline_plain: f64,
    baseline_entry: Option<Value>,
    current_entry: Option<Value>,
}

impl DragParam {
    fn bind(draft: &Draft, key: &str) -> Option<Self> {
        let control = ScalarControl::bind(draft, key)?;
        let entry = explicit_entry(draft, key);
        Some(Self {
            baseline: control.value().clone(),
            baseline_plain: control.plain()?,
            control,
            baseline_entry: entry.clone(),
            current_entry: entry,
        })
    }

    fn validate(&self, draft: &Draft) -> Result<(), String> {
        let key = self.control.key();
        let current = ScalarControl::bind(draft, key).ok_or("Missing Forge envelope control")?;
        if current.value() != self.control.value()
            || explicit_entry(draft, key) != self.current_entry
        {
            return Err("Stale Forge envelope drag control".into());
        }
        Ok(())
    }

    fn next_wire(&self, delta: f64) -> Result<Value, String> {
        if delta == 0. {
            return Ok(self.baseline.clone());
        }
        if !delta.is_finite() {
            return Err("Unsupported Forge envelope drag delta".into());
        }
        let descriptor = self.control.descriptor();
        let plain = (self.baseline_plain + delta)
            .clamp(f64::from(descriptor.min), f64::from(descriptor.max));
        self.control.change(Gesture::SetPlain(plain))
    }

    fn refresh(&mut self, draft: &Draft) -> Result<(), String> {
        let key = self.control.key();
        self.control = ScalarControl::bind(draft, key).ok_or("Missing Forge envelope control")?;
        self.current_entry = explicit_entry(draft, key);
        Ok(())
    }
}

/// One direct-manipulation gesture for an envelope handle.
///
/// `change` receives cumulative deltas measured from pointer-down: seconds
/// for horizontal motion and normalized amplitude for vertical motion. The
/// decay/sustain handle may mutate two scalars; both are validated and then
/// written in one draft revision. Values saturate at descriptor range ends,
/// which is the expected direct-manipulation behavior. Exact zero deltas use
/// the captured baseline wire value directly, so log-taper round-trips cannot
/// make an exact reversal look changed.
#[derive(Clone, Debug)]
pub struct EnvelopeDrag {
    target: Target,
    time: DragParam,
    level: Option<DragParam>,
}

impl EnvelopeDrag {
    pub fn begin(draft: &Draft, handle: EnvelopeHandle, n: usize) -> Option<Self> {
        let keys = handle.keys(n)?;
        let time = DragParam::bind(draft, keys.time)?;
        let level = match keys.level {
            Some(key) => Some(DragParam::bind(draft, key)?),
            None => None,
        };
        Some(Self {
            target: draft.target(),
            time,
            level,
        })
    }

    fn validate_draft(&self, draft: &Draft) -> Result<(), String> {
        if draft.target() != self.target {
            return Err("Stale Forge envelope drag target".into());
        }
        self.time.validate(draft)?;
        if let Some(level) = &self.level {
            level.validate(draft)?;
        }
        Ok(())
    }

    fn restore_representation(&self, draft: &mut Draft) -> Result<bool, String> {
        let mut entries = vec![(
            self.time.control.key(),
            &self.time.baseline_entry,
            &self.time.current_entry,
        )];
        if let Some(level) = &self.level {
            entries.push((
                level.control.key(),
                &level.baseline_entry,
                &level.current_entry,
            ));
        }
        if !entries
            .iter()
            .any(|(_, baseline, current)| baseline != current)
        {
            return Ok(false);
        }
        let mut next = draft.patch().clone();
        for (key, baseline, _) in entries {
            if let Some(value) = baseline {
                next["set"][key] = value.clone();
            } else if let Some(set) = next["set"].as_object_mut() {
                set.remove(key);
            }
        }
        super::modulation::check(&next)?;
        draft.current = next;
        draft.bumped();
        Ok(true)
    }

    fn finish_noop(&self, draft: &mut Draft) -> Result<(), String> {
        self.restore_representation(draft)?;
        Ok(())
    }

    /// Apply cumulative physical deltas from the beginning of the drag.
    /// Returns whether either canonical wire value changed.
    pub fn change(
        &mut self,
        draft: &mut Draft,
        time_delta_s: f64,
        level_delta: f64,
    ) -> Result<bool, String> {
        self.validate_draft(draft)?;
        let time_next = self.time.next_wire(time_delta_s)?;
        let level_next = self
            .level
            .as_ref()
            .map(|level| level.next_wire(level_delta))
            .transpose()?;

        let time_changed = time_next != *self.time.control.value();
        let level_changed = self
            .level
            .as_ref()
            .zip(level_next.as_ref())
            .is_some_and(|(level, next)| next != level.control.value());
        if !time_changed && !level_changed {
            return Ok(false);
        }

        let mut next = draft.patch().clone();
        if time_changed {
            next["set"][self.time.control.key()] = time_next;
        }
        if level_changed && let (Some(level), Some(value)) = (&self.level, level_next) {
            next["set"][level.control.key()] = value;
        }
        super::modulation::check(&next)?;
        draft.current = next;
        draft.bumped();

        self.time.refresh(draft)?;
        if let Some(level) = &mut self.level {
            level.refresh(draft)?;
        }
        Ok(true)
    }

    /// End the drag normally. Exact reversal restores the baseline
    /// representation, including originally implicit values.
    pub fn commit(self, draft: &mut Draft) -> Result<ScalarGestureEnd, String> {
        self.validate_draft(draft)?;
        let changed = self.time.control.value() != &self.time.baseline
            || self
                .level
                .as_ref()
                .is_some_and(|level| level.control.value() != &level.baseline);
        if !changed {
            self.finish_noop(draft)?;
        }
        Ok(ScalarGestureEnd::Commit { changed })
    }

    /// End the drag as a cancellation, restoring the exact envelope scalar
    /// representation captured at `begin` without replacing unrelated draft edits.
    pub fn cancel(self, draft: &mut Draft) -> Result<ScalarGestureEnd, String> {
        self.validate_draft(draft)?;
        let restored = self.restore_representation(draft)?;
        Ok(ScalarGestureEnd::Cancel { restored })
    }
}
