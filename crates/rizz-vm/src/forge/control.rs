//! Descriptor-driven scalar control contract shared by Forge hosts.
//!
//! The model owns canonical wire conversion, stepping, reset, formatting and
//! accessibility text. Hosts still own drawing, focus, gestures, undo and
//! publication.
use super::{Draft, json};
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
/// immediately, while retaining the pre-gesture wire value so a host-cancelled
/// gesture can restore just that scalar. Hosts serialize scalar transactions
/// and still own physical input routing, undo and publication.
#[derive(Clone, Debug)]
pub struct ScalarTransaction {
    control: ScalarControl,
    baseline: Value,
    last_touched: Option<&'static str>,
    grit: Option<f64>,
}

impl ScalarTransaction {
    pub fn begin(draft: &Draft, key: &str) -> Option<Self> {
        let control = ScalarControl::bind(draft, key)?;
        Some(Self {
            baseline: control.value.clone(),
            control,
            last_touched: draft.last_touched(),
            grit: draft.grit,
        })
    }

    pub fn control(&self) -> &ScalarControl {
        &self.control
    }

    /// Apply one canonical control input and report whether this input mutated
    /// the wire value.
    pub fn change(&mut self, draft: &mut Draft, gesture: Gesture) -> Result<bool, String> {
        let changed = self.control.apply(draft, gesture)?;
        self.control =
            ScalarControl::bind(draft, self.control.key()).ok_or("Missing Forge control")?;
        Ok(changed)
    }

    /// End the gesture normally. `changed` compares the final canonical wire
    /// value with the value captured at `begin`, so an edit followed by an
    /// exact reverse edit is a no-op for host undo/publication purposes.
    pub fn commit(self) -> ScalarGestureEnd {
        ScalarGestureEnd::Commit {
            changed: self.control.value != self.baseline,
        }
    }

    /// End the gesture as a cancellation, restoring the scalar wire value and
    /// scalar-edit metadata captured at `begin` without discarding unrelated
    /// draft edits.
    pub fn cancel(self, draft: &mut Draft) -> Result<ScalarGestureEnd, String> {
        let changed = self.control.value != self.baseline;
        if changed {
            draft.set(self.control.key(), self.baseline)?;
        }
        draft.last = self.last_touched;
        draft.grit = self.grit;
        Ok(ScalarGestureEnd::Cancel { restored: changed })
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

pub fn parse(d: &Descriptor, text: &str) -> Result<Value, String> {
    let text = text.trim();
    match d.taper {
        Taper::Linear | Taper::Log => {
            let mut body = text;
            let mut factor = 1.;
            let lower = text.to_ascii_lowercase();
            if d.unit == "Hz" && lower.ends_with("khz") {
                factor = 1000.;
                body = body[..body.len() - 3].trim();
            } else if d.unit == "s" && lower.ends_with("ms") {
                factor = 0.001;
                body = body[..body.len() - 2].trim();
            } else if !d.unit.is_empty() && lower.ends_with(&d.unit.to_ascii_lowercase()) {
                body = body[..body.len() - d.unit.len()].trim();
            } else if d.unit == "%" && body.ends_with('%') {
                body = body[..body.len() - 1].trim();
            }
            let plain = body
                .parse::<f64>()
                .map_err(|_| format!("Enter a number for {}", d.key))?
                * factor;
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
