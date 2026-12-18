//! Descriptor-driven scalar control contract shared by Forge hosts.
//!
//! The model owns canonical wire conversion, stepping, reset, formatting and
//! accessibility text. Hosts still own drawing, focus, gestures, undo and
//! publication.
use super::{Draft, Target, json};
use rizz_dsp::forge::params::{Descriptor, Taper, V1};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    /// Set the host-independent normalized control position.
    SetPosition(f64),
    /// Set a continuous control in physical units.
    SetPlain(f64),
    /// One unit is one coarse keyboard increment. Continuous controls use one
    /// percent of the normalized span; discrete controls use one item.
    Step(f64),
    Reset,
    /// Parse direct numeric entry or an exact choice label.
    Type(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Slider,
    SpinButton,
    CheckBox,
    Choice,
}

#[derive(Clone, Debug)]
pub struct ScalarControl {
    descriptor: &'static Descriptor,
    value: Value,
}

/// Scalar-scoped, revision-checked view of one canonical control.
///
/// This is the native-consumer snapshot shape: it never serializes the patch
/// and clones at most the addressed scalar wire value. Poll
/// [`Draft::edit_revision`] once per frame; when it changes, rebind visible
/// snapshots. Target/revision mismatches must invalidate the host control
/// rather than write stale state back.
#[derive(Clone, Debug)]
pub struct ScalarSnapshot {
    control: ScalarControl,
    target: Target,
    edit_revision: u64,
}

impl ScalarSnapshot {
    pub fn bind(draft: &Draft, key: &str) -> Option<Self> {
        let control = ScalarControl::bind(draft, key)?;
        Some(Self {
            control,
            target: draft.target(),
            edit_revision: draft.edit_revision(),
        })
    }

    pub fn control(&self) -> &ScalarControl {
        &self.control
    }

    pub fn edit_revision(&self) -> u64 {
        self.edit_revision
    }

    pub fn validate(&self, draft: &Draft) -> Result<(), String> {
        if draft.target() != self.target {
            return Err("Stale Forge scalar snapshot target".into());
        }
        if draft.edit_revision() != self.edit_revision {
            return Err("Stale Forge scalar snapshot revision".into());
        }
        Ok(())
    }
}

/// Terminal result of one host scalar gesture. Hosts use this to decide
/// whether the gesture produced a canonical wire edit; undo, publication and
/// automation notification remain host responsibilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScalarGestureEnd {
    Commit { changed: bool },
    Cancel { restored: bool },
}

/// One focused scalar edit session against a draft.
///
/// The transaction applies every `change` through the canonical `ScalarControl`
/// immediately, while retaining the pre-gesture wire representation so exact
/// reversal or cancellation restores even an originally implicit value. Hosts
/// serialize scalar transactions and still own physical input routing, undo and
/// publication.
#[derive(Clone, Debug)]
pub struct ScalarTransaction {
    control: ScalarControl,
    target: Target,
    baseline: Value,
    baseline_entry: Option<Value>,
    current_entry: Option<Value>,
    last_touched: Option<&'static str>,
    grit: Option<f64>,
}

fn explicit_entry(draft: &Draft, key: &str) -> Option<Value> {
    draft.patch()["set"].as_object()?.get(key).cloned()
}

fn restore_entry(draft: &mut Draft, key: &str, entry: &Option<Value>) -> Result<(), String> {
    let mut next = draft.patch().clone();
    if let Some(value) = entry {
        next["set"][key] = value.clone();
    } else if let Some(set) = next["set"].as_object_mut() {
        set.remove(key);
    }
    super::modulation::check(&next)?;
    draft.current = next;
    draft.bumped();
    Ok(())
}

impl ScalarTransaction {
    pub fn begin(draft: &Draft, key: &str) -> Option<Self> {
        let control = ScalarControl::bind(draft, key)?;
        let entry = explicit_entry(draft, key);
        Some(Self {
            baseline: control.value.clone(),
            control,
            target: draft.target(),
            baseline_entry: entry.clone(),
            current_entry: entry,
            last_touched: draft.last_touched(),
            grit: draft.grit,
        })
    }

    pub fn control(&self) -> &ScalarControl {
        &self.control
    }

    fn validate_draft(&self, draft: &Draft) -> Result<(), String> {
        if draft.target() != self.target {
            return Err("Stale Forge scalar transaction target".into());
        }
        let current =
            ScalarControl::bind(draft, self.control.key()).ok_or("Missing Forge control")?;
        if current.value() != self.control.value()
            || explicit_entry(draft, self.control.key()) != self.current_entry
        {
            return Err("Stale Forge scalar control".into());
        }
        Ok(())
    }

    fn restore_metadata(&self, draft: &mut Draft) {
        if draft.last != self.last_touched || draft.grit != self.grit {
            draft.last = self.last_touched;
            draft.grit = self.grit;
            draft.bumped();
        }
    }

    fn finish_noop(&self, draft: &mut Draft) -> Result<(), String> {
        if self.current_entry != self.baseline_entry {
            restore_entry(draft, self.control.key(), &self.baseline_entry)?;
        }
        self.restore_metadata(draft);
        Ok(())
    }

    /// Apply one canonical control input and report whether this input mutated
    /// the wire value. The target and scalar state are validated before any
    /// mutation so a stale transaction cannot overwrite a newer draft.
    pub fn change(&mut self, draft: &mut Draft, gesture: Gesture) -> Result<bool, String> {
        self.validate_draft(draft)?;
        let changed = self.control.apply(draft, gesture)?;
        self.control =
            ScalarControl::bind(draft, self.control.key()).ok_or("Missing Forge control")?;
        self.current_entry = explicit_entry(draft, self.control.key());
        Ok(changed)
    }

    /// End the gesture normally. `changed` compares the final canonical wire
    /// value with the value captured at `begin`. Exact reversal also restores
    /// the baseline representation, including an originally absent override.
    pub fn commit(self, draft: &mut Draft) -> Result<ScalarGestureEnd, String> {
        self.validate_draft(draft)?;
        let changed = self.control.value != self.baseline;
        if !changed {
            self.finish_noop(draft)?;
        }
        Ok(ScalarGestureEnd::Commit { changed })
    }

    /// End the gesture as a cancellation, restoring the scalar representation
    /// and edit metadata captured at `begin` without discarding unrelated draft
    /// edits.
    pub fn cancel(self, draft: &mut Draft) -> Result<ScalarGestureEnd, String> {
        self.validate_draft(draft)?;
        let restored = self.current_entry != self.baseline_entry;
        if restored {
            restore_entry(draft, self.control.key(), &self.baseline_entry)?;
        }
        self.restore_metadata(draft);
        Ok(ScalarGestureEnd::Cancel { restored })
    }
}

impl ScalarControl {
    pub fn bind(draft: &Draft, key: &str) -> Option<Self> {
        let descriptor = V1::get(key)?;
        let value = draft.value(key)?;
        (position(descriptor, &value).is_some()).then_some(Self { descriptor, value })
    }

    pub fn descriptor(&self) -> &'static Descriptor {
        self.descriptor
    }

    pub fn key(&self) -> &'static str {
        self.descriptor.key
    }

    pub fn value(&self) -> &Value {
        &self.value
    }

    pub fn normalized(&self) -> f64 {
        position(self.descriptor, &self.value).unwrap_or_default()
    }

    pub fn plain(&self) -> Option<f64> {
        self.value
            .as_f64()
            .and_then(|x| self.descriptor.denormalize(x))
    }

    pub fn readout(&self) -> String {
        readout(self.descriptor, &self.value)
    }

    pub fn role(&self) -> Role {
        match self.descriptor.taper {
            Taper::Linear | Taper::Log => Role::Slider,
            Taper::Integer => Role::SpinButton,
            Taper::Choice(_) if self.descriptor.is_boolean() => Role::CheckBox,
            Taper::Choice(_) => Role::Choice,
        }
    }

    pub fn accessibility_label(&self, caption: &str) -> String {
        format!("{caption} · {}", self.descriptor.key)
    }

    pub fn accessibility_help(&self) -> &'static str {
        self.descriptor.help
    }

    /// Normalized distance covered by one coarse step.
    pub fn normalized_step(&self) -> f64 {
        let d = self.descriptor;
        let steps = match d.taper {
            Taper::Linear | Taper::Log => 100.,
            _ => f64::from(d.max - d.min).max(1.),
        };
        1. / steps
    }

    /// Compute the next canonical wire value without mutating a draft.
    pub fn change(&self, gesture: Gesture) -> Result<Value, String> {
        let d = self.descriptor;
        let current = position(d, &self.value).ok_or("Unsupported Forge value")?;
        Ok(match gesture {
            Gesture::SetPosition(x) if x.is_finite() => wire(d, x),
            Gesture::SetPlain(plain) if plain.is_finite() => {
                let x = d
                    .normalize(plain)
                    .ok_or_else(|| format!("Outside control range: {}", d.key))?;
                wire(d, x)
            }
            Gesture::Step(delta) if delta.is_finite() => {
                wire(d, current + delta * self.normalized_step())
            }
            Gesture::Reset => wire(d, default_position(d)),
            Gesture::Type(text) => parse(d, &text)?,
            _ => return Err("Unsupported Forge gesture".into()),
        })
    }

    /// Apply a validated edit through the canonical patch draft. Returns
    /// whether the wire value changed.
    pub fn apply(&self, draft: &mut Draft, gesture: Gesture) -> Result<bool, String> {
        let next = self.change(gesture)?;
        if next == self.value {
            return Ok(false);
        }
        draft.set(self.key(), next)?;
        Ok(true)
    }
}

pub fn position(d: &Descriptor, value: &Value) -> Option<f64> {
    let index = match d.taper {
        Taper::Linear | Taper::Log => return value.as_f64().filter(|x| (0.0..=1.).contains(x)),
        Taper::Integer => value.as_u64()? as f64,
        Taper::Choice(_) if d.is_boolean() => return Some(if value.as_bool()? { 1. } else { 0. }),
        Taper::Choice(items) => {
            let name = value.as_str()?;
            items.iter().position(|&item| item == name)? as f64
        }
    };
    let span = f64::from(d.max - d.min);
    (span > 0.).then(|| ((index - f64::from(d.min)) / span).clamp(0., 1.))
}

pub fn wire(d: &Descriptor, x: f64) -> Value {
    let x = x.clamp(0., 1.);
    let index = (f64::from(d.min) + x * f64::from(d.max - d.min)).round();
    match d.taper {
        Taper::Linear | Taper::Log => json!(x),
        Taper::Integer => json!(index as u64),
        Taper::Choice(_) if d.is_boolean() => json!(x >= 0.5),
        Taper::Choice(items) => json!(items[index as usize]),
    }
}

pub fn default_position(d: &Descriptor) -> f64 {
    match d.taper {
        Taper::Linear | Taper::Log => d
            .normalize(f64::from(d.default))
            .unwrap_or_else(|| f64::from(d.default - d.min) / f64::from(d.max - d.min)),
        _ => {
            let span = f64::from(d.max - d.min);
            if span > 0. {
                f64::from(d.default - d.min) / span
            } else {
                0.
            }
        }
    }
    .clamp(0., 1.)
}

pub fn readout(d: &Descriptor, value: &Value) -> String {
    if let Some(plain) = value.as_f64().and_then(|x| d.denormalize(x)) {
        return match d.unit {
            "r" => format!("{plain:.3}"),
            "s" if plain < 1. => format!("{:.1} ms", plain * 1000.),
            "Hz" if plain >= 1000. * (1. - 1e-12) => format!("{:.3} kHz", plain / 1000.),
            "" => format!("{plain:.2}"),
            unit => format!("{plain:.2} {unit}"),
        };
    }
    match value {
        Value::Bool(true) => "On".into(),
        Value::Bool(false) => "Off".into(),
        Value::String(name) => name.clone(),
        _ => value.to_string(),
    }
}

// Thousands groups never have a leading zero; that leaves `0,625`
// unambiguously available as a decimal-comma fraction.
fn comma_grouping_candidate(text: &str) -> Option<String> {
    let text = text.trim();
    if !text.contains(',') || text.contains('.') {
        return None;
    }
    let (sign, unsigned) = if let Some(rest) = text.strip_prefix('-') {
        ("-", rest)
    } else if let Some(rest) = text.strip_prefix('+') {
        ("+", rest)
    } else {
        ("", text)
    };
    let parts: Vec<_> = unsigned.split(',').collect();
    if parts.len() < 2
        || parts[0].is_empty()
        || parts[0].starts_with('0')
        || parts[0].len() > 3
        || !parts[0].chars().all(|c| c.is_ascii_digit())
        || parts[1..]
            .iter()
            .any(|part| part.len() != 3 || !part.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some(format!("{sign}{}", parts.concat()))
}

pub fn parse(d: &Descriptor, text: &str) -> Result<Value, String> {
    let text = text.trim();
    match d.taper {
        Taper::Linear | Taper::Log => {
            let normalized = text.replace('−', "-").to_ascii_lowercase();
            let mut body = normalized.as_str();
            let mut factor = 1.;
            let mut scaled_unit = false;
            let lower = normalized.as_str();
            if d.unit == "Hz" && lower.ends_with("khz") {
                factor = 1000.;
                scaled_unit = true;
                body = body[..body.len() - 3].trim();
            } else if d.unit == "Hz" && lower.ends_with('k') {
                factor = 1000.;
                scaled_unit = true;
                body = body[..body.len() - 1].trim();
            } else if d.unit == "s" && lower.ends_with("ms") {
                factor = 0.001;
                body = body[..body.len() - 2].trim();
            } else if !d.unit.is_empty() && lower.ends_with(&d.unit.to_ascii_lowercase()) {
                body = body[..body.len() - d.unit.len()].trim();
            } else if d.unit == "%" && body.ends_with('%') {
                body = body[..body.len() - 1].trim();
            }
            let decimal_body = body.replace(',', ".");
            let decimal_plain = decimal_body.parse::<f64>().ok().map(|v| v * factor);
            let grouped_plain = comma_grouping_candidate(body)
                .and_then(|grouped| grouped.parse::<f64>().ok())
                .map(|v| v * factor);
            let in_range =
                |plain: Option<f64>| plain.is_some_and(|plain| d.normalize(plain).is_some());
            let decimal_in_range = in_range(decimal_plain);
            let grouped_in_range = in_range(grouped_plain);
            if decimal_in_range
                && !scaled_unit
                && grouped_plain.is_some()
                && decimal_plain != grouped_plain
            {
                return Err(format!(
                    "Ambiguous comma grouping for {}; use a decimal point or remove grouping",
                    d.key
                ));
            }
            let plain = if decimal_in_range {
                decimal_plain
            } else if grouped_in_range {
                grouped_plain
            } else {
                decimal_plain.or(grouped_plain)
            }
            .ok_or_else(|| format!("Enter a number for {}", d.key))?;
            let normalized = d
                .normalize(plain)
                .ok_or_else(|| format!("Outside control range: {}", d.key))?;
            Ok(wire(d, normalized))
        }
        Taper::Integer => {
            let index = text
                .parse::<u64>()
                .map_err(|_| format!("Enter a whole number for {}", d.key))?;
            if (d.min as u64..=d.max as u64).contains(&index) {
                Ok(json!(index))
            } else {
                Err(format!("Outside control range: {}", d.key))
            }
        }
        Taper::Choice(_) if d.is_boolean() => match text.to_ascii_lowercase().as_str() {
            "on" | "true" | "1" => Ok(json!(true)),
            "off" | "false" | "0" => Ok(json!(false)),
            _ => Err(format!("Enter on or off for {}", d.key)),
        },
        Taper::Choice(items) => items
            .iter()
            .find(|&&item| item == text)
            .map(|&item| json!(item))
            .ok_or_else(|| format!("Choose a listed value for {}", d.key)),
    }
}
