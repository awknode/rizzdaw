use super::{Draft, RATE_PATTERNS, Taper, V1, Value, json};
use rizz_dsp::forge::params::{DESCRIPTORS, DESTINATIONS};
use rizz_dsp::motion::rate_pattern::MAX_STEPS;
use serde::Serialize;

pub const SOURCES: [&str; 22] = [
    "lfo1", "lfo2", "lfo3", "lfo4", "env1", "env2", "env3", "velocity", "key", "wheel", "random",
    "pressure", "bend", "constant", "macro1", "macro2", "macro3", "macro4", "macro5", "macro6",
    "macro7", "macro8",
];

pub(super) fn depth_slot(key: &str) -> Option<u64> {
    key.strip_prefix("matrix.")?
        .strip_suffix(".depth")?
        .parse()
        .ok()
}

/// Modulatable scalar descriptors, in canonical control-ID order.
pub fn destinations() -> &'static [rizz_dsp::forge::params::Descriptor] {
    &DESCRIPTORS[..DESTINATIONS]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum RouteField {
    Source,
    Via,
    Destination,
}

impl RouteField {
    fn key(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Via => "via",
            Self::Destination => "dest",
        }
    }
}

pub fn divisions() -> &'static [&'static str] {
    match V1::get("lfo1.sync").map(|d| d.taper) {
        Some(Taper::Choice(items)) => &items[1..],
        _ => &[],
    }
}

fn pattern_valid(v: &Value) -> bool {
    let division = |v: &Value| v.as_str().is_some_and(|s| divisions().contains(&s));
    v.as_object()
        .is_some_and(|m| m.keys().all(|k| matches!(k.as_str(), "mode" | "steps")))
        && v.get("mode")
            .is_none_or(|mode| mode == "reset" || mode == "continuous")
        && v["steps"].as_array().is_some_and(|steps| {
            (1..=MAX_STEPS).contains(&steps.len())
                && steps.iter().all(|s| {
                    s.as_object().is_some_and(|m| m.len() == 2)
                        && division(&s["length"])
                        && (s["rate"] == "hold" || division(&s["rate"]))
                })
        })
}

/// Host-neutral, current-patch view of one modulation route feeding a scalar.
///
/// `depth` is the signed route amount after applying any occupied
/// `matrix.N.depth` wire override, using the canonical descriptor conversion.
/// Hosts can rebuild these rows when [`super::Draft::edit_revision`] changes;
/// this feedback allocates no patch serialization or audio-thread state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteFeedback<'a> {
    pub slot: u64,
    pub source: &'a str,
    pub via: Option<&'a str>,
    pub destination: &'a str,
    pub base_depth: f64,
    pub depth: f64,
    pub depth_overridden: bool,
}

impl Draft {
    fn feedback_row<'a>(&'a self, route: &'a Value) -> RouteFeedback<'a> {
        let slot = route["slot"].as_u64().unwrap_or_default();
        let base_depth = route["depth"].as_f64().unwrap_or_default();
        let key = format!("matrix.{slot}.depth");
        let depth_override = self.patch()["set"].get(&key).and_then(Value::as_f64);
        let depth = depth_override
            .and_then(|normalized| V1::get(&key).and_then(|d| d.denormalize(normalized)))
            .unwrap_or(base_depth);
        RouteFeedback {
            slot,
            source: route["source"].as_str().unwrap_or("unknown"),
            via: route["via"].as_str(),
            destination: route["dest"].as_str().unwrap_or("unknown"),
            base_depth,
            depth,
            depth_overridden: depth_override.is_some(),
        }
    }

    fn sorted_feedback<'a>(&'a self, accepts: impl Fn(&Value) -> bool) -> Vec<RouteFeedback<'a>> {
        let mut rows: Vec<_> = self
            .routes()
            .iter()
            .filter(|route| accepts(route))
            .map(|route| self.feedback_row(route))
            .collect();
        rows.sort_by_key(|row| row.slot);
        rows
    }

    /// Live routes feeding `destination`, in matrix-slot order.
    pub fn routes_to(&self, destination: &str) -> Vec<RouteFeedback<'_>> {
        self.sorted_feedback(|route| route["dest"] == destination)
    }

    /// Live direct routes driven by `source`, in matrix-slot order. A source
    /// used only as `via` remains visible on the destination row's `via` field
    /// and through [`Self::routes_via`].
    pub fn routes_from(&self, source: &str) -> Vec<RouteFeedback<'_>> {
        self.sorted_feedback(|route| route["source"] == source)
    }

    /// Live routes scaled by `source` as their `via` signal, in matrix-slot order.
    pub fn routes_via(&self, source: &str) -> Vec<RouteFeedback<'_>> {
        self.sorted_feedback(|route| route["via"] == source)
    }
}

/// Validated host-neutral editor for one LFO rate-pattern object.
///
/// The patch wire shape remains the canonical JSON object validated by the
/// draft; this type only centralizes the musical defaults, bounds and choice
/// ordering so host UIs do not duplicate raw object manipulation.
#[derive(Clone, Debug, PartialEq)]
pub struct RatePatternEdit {
    value: Value,
    explicit_reset: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RatePatternStep<'a> {
    pub length: &'a str,
    pub rate: &'a str,
}

impl RatePatternEdit {
    pub const MAX_STEPS: usize = MAX_STEPS;

    /// Musically useful four-step starting pattern used by the shared editor.
    /// Reset mode is omitted because the playback parser already defaults it.
    pub fn starter() -> Self {
        let steps: Vec<_> = ["1/4", "1/8", "1/8T", "1/16"]
            .iter()
            .map(|rate| json!({"length":"1/2","rate":rate}))
            .collect();
        Self {
            value: json!({"steps": steps}),
            explicit_reset: false,
        }
    }

    pub fn from_value(value: Value) -> Result<Self, String> {
        if !pattern_valid(&value) {
            return Err("Invalid rate pattern".into());
        }
        let explicit_reset = value.get("mode").and_then(Value::as_str) == Some("reset");
        Ok(Self {
            value,
            explicit_reset,
        })
    }

    pub fn value(&self) -> &Value {
        &self.value
    }

    pub fn into_value(self) -> Value {
        self.value
    }

    pub fn mode(&self) -> &str {
        self.value
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("reset")
    }

    pub fn set_continuous(&mut self, continuous: bool) {
        if continuous {
            self.value["mode"] = json!("continuous");
        } else if self.explicit_reset {
            self.value["mode"] = json!("reset");
        } else if let Some(object) = self.value.as_object_mut() {
            object.remove("mode");
        }
    }

    pub fn rates() -> impl Iterator<Item = &'static str> {
        divisions().iter().copied().chain(std::iter::once("hold"))
    }

    pub fn len(&self) -> usize {
        self.value["steps"].as_array().map_or(0, Vec::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn step(&self, index: usize) -> Option<RatePatternStep<'_>> {
        let step = self.value["steps"].as_array()?.get(index)?;
        Some(RatePatternStep {
            length: step["length"].as_str()?,
            rate: step["rate"].as_str()?,
        })
    }

    fn step_mut(&mut self, index: usize) -> Result<&mut Value, String> {
        self.value
            .get_mut("steps")
            .and_then(Value::as_array_mut)
            .and_then(|steps| steps.get_mut(index))
            .ok_or_else(|| "Rate pattern step changed".into())
    }

    pub fn set_step_length(&mut self, index: usize, length: &str) -> Result<(), String> {
        if !divisions().contains(&length) {
            return Err("Choose a rate pattern length division".into());
        }
        Self::step_mut(self, index)?["length"] = json!(length);
        Ok(())
    }

    pub fn set_step_rate(&mut self, index: usize, rate: &str) -> Result<(), String> {
        if rate != "hold" && !divisions().contains(&rate) {
            return Err("Choose a rate pattern rate division or hold".into());
        }
        Self::step_mut(self, index)?["rate"] = json!(rate);
        Ok(())
    }

    pub fn cycle_step_length(&mut self, index: usize, backwards: bool) -> Result<(), String> {
        let current = self.step(index).ok_or("Rate pattern step changed")?.length;
        let next = cycle_choice(current, divisions(), backwards)?;
        self.set_step_length(index, next)
    }

    pub fn cycle_step_rate(&mut self, index: usize, backwards: bool) -> Result<(), String> {
        let current = self.step(index).ok_or("Rate pattern step changed")?.rate;
        let rates: Vec<_> = Self::rates().collect();
        let next = cycle_choice(current, &rates, backwards)?;
        self.set_step_rate(index, next)
    }

    pub fn add_step(&mut self) -> Result<(), String> {
        let steps = self
            .value
            .get_mut("steps")
            .and_then(Value::as_array_mut)
            .ok_or("Invalid rate pattern")?;
        if steps.len() >= Self::MAX_STEPS {
            return Err(format!(
                "Rate patterns allow at most {} steps",
                Self::MAX_STEPS
            ));
        }
        steps.push(json!({"length":"1/4","rate":"1/8"}));
        Ok(())
    }

    /// Remove one step. Returns true when the pattern became empty and the
    /// caller should clear the patch key instead of storing an empty object.
    pub fn remove_step(&mut self, index: usize) -> Result<bool, String> {
        let steps = self
            .value
            .get_mut("steps")
            .and_then(Value::as_array_mut)
            .ok_or("Invalid rate pattern")?;
        if index >= steps.len() {
            return Err("Rate pattern step changed".into());
        }
        steps.remove(index);
        Ok(steps.is_empty())
    }
}

fn cycle_choice<'a>(
    current: &str,
    choices: &'a [&'a str],
    backwards: bool,
) -> Result<&'a str, String> {
    let index = choices
        .iter()
        .position(|choice| *choice == current)
        .ok_or("Unknown rate pattern value")?;
    let step = if backwards { choices.len() - 1 } else { 1 };
    Ok(choices[(index + step) % choices.len()])
}

pub(super) fn check(p: &Value) -> Result<(), String> {
    let set = &p["set"];
    for key in RATE_PATTERNS {
        let lfo = key.trim_end_matches(".pattern");
        let free = set[format!("{lfo}.sync")] == "free";
        let origin = set
            .get(format!("{lfo}.origin"))
            .and_then(Value::as_str)
            .unwrap_or("transport");
        if set.get(key).is_some_and(|v| !pattern_valid(v) || free) {
            return Err(format!(
                "{lfo}: clear the rate pattern before choosing free speed"
            ));
        }
        if (!free && origin == "free")
            || (origin != "transport" && set[format!("{lfo}.global")] == true)
        {
            return Err(format!(
                "{lfo}: choose transport origin for shared or synced playback"
            ));
        }
    }
    let mut occupied = [false; 16];
    if let Some(rows) = p.get("route") {
        for row in rows.as_array().ok_or("Expected matrix rows")? {
            let slot = row["slot"]
                .as_u64()
                .filter(|n| (1..=16).contains(n))
                .ok_or("Invalid matrix slot")?;
            let source = |s: &Value| s.as_str().is_some_and(|k| SOURCES.contains(&k));
            if occupied[slot as usize - 1]
                || row.as_object().is_none_or(|m| {
                    m.keys().any(|k| {
                        !matches!(k.as_str(), "slot" | "source" | "via" | "dest" | "depth")
                    })
                })
                || !source(&row["source"])
                || !row.get("via").is_none_or(source)
                || row["dest"].as_str().and_then(V1::destination).is_none()
                || !row["depth"]
                    .as_f64()
                    .is_some_and(|v| (-1.0..=1.).contains(&v))
            {
                return Err(format!("Invalid or duplicate matrix route {slot}"));
            }
            occupied[slot as usize - 1] = true;
        }
    }
    for (i, active) in occupied.iter().enumerate() {
        if !active && set.get(format!("matrix.{}.depth", i + 1)).is_some() {
            return Err("Choose a populated matrix slot for depth".into());
        }
    }
    Ok(())
}

impl Draft {
    pub fn rate_pattern(&self, key: &str) -> Option<RatePatternEdit> {
        if !RATE_PATTERNS.contains(&key) {
            return None;
        }
        RatePatternEdit::from_value(self.current["set"].get(key)?.clone()).ok()
    }

    pub fn pattern(&mut self, key: &str, pattern: Option<Value>) -> Result<(), String> {
        if !RATE_PATTERNS.contains(&key) {
            return Err("Expected a rate pattern".into());
        }
        let mut next = self.current.clone();
        if let Some(v) = pattern {
            next["set"][key] = v;
        } else if let Some(map) = next["set"].as_object_mut() {
            map.remove(key);
        }
        check(&next)?;
        self.current = next;
        self.bumped();
        Ok(())
    }
    pub fn routes(&self) -> &[Value] {
        self.current["route"].as_array().map_or(&[], Vec::as_slice)
    }

    pub fn first_free_route_slot(&self) -> Option<u64> {
        (1..=16).find(|slot| !self.routes().iter().any(|row| row["slot"] == *slot))
    }

    /// Add the canonical neutral route or remove the occupied route. The
    /// presence check is part of the mutation so a stale consumer cannot
    /// silently overwrite a concurrent topology edit.
    pub fn set_route_present(&mut self, slot: u64, present: bool) -> Result<(), String> {
        if self.routes().iter().any(|row| row["slot"] == slot) == present {
            return Err(format!("Matrix slot {slot} changed"));
        }
        self.route(
            slot,
            present.then(|| {
                json!({
                    "slot": slot,
                    "source": SOURCES[0],
                    "dest": destinations()[0].key,
                    "depth": 0.,
                })
            }),
        )
    }

    /// Cycle one matrix choice using the canonical source/destination order.
    /// `via` includes a leading None entry and removes the field when reached.
    pub fn cycle_route(
        &mut self,
        slot: u64,
        field: RouteField,
        backwards: bool,
    ) -> Result<(), String> {
        let mut row = self
            .routes()
            .iter()
            .find(|row| row["slot"] == slot)
            .cloned()
            .ok_or("Matrix route removed")?;
        let choices: Vec<Option<&'static str>> = match field {
            RouteField::Source => SOURCES.into_iter().map(Some).collect(),
            RouteField::Via => std::iter::once(None)
                .chain(SOURCES.into_iter().map(Some))
                .collect(),
            RouteField::Destination => destinations().iter().map(|d| Some(d.key)).collect(),
        };
        let key = field.key();
        let index = choices
            .iter()
            .position(|choice| *choice == row[key].as_str())
            .ok_or("Unknown matrix value")?;
        let step = if backwards { choices.len() - 1 } else { 1 };
        if let Some(value) = choices[(index + step) % choices.len()] {
            row[key] = json!(value);
        } else {
            row.as_object_mut()
                .ok_or("Expected a matrix row")?
                .remove(key);
        }
        self.route(slot, Some(row))
    }

    /// Topology edits preserve the existing override; deletion clears only its own override.
    pub fn route(&mut self, slot: u64, row: Option<Value>) -> Result<(), String> {
        if !(1..=16).contains(&slot) {
            return Err("Choose slot 1–16".into());
        }
        let mut next = self.current.clone();
        let mut rows = self.routes().to_vec();
        rows.retain(|r| r["slot"] != slot);
        if let Some(v) = row {
            if v["slot"] != slot {
                return Err("Matrix slot changed".into());
            }
            rows.push(v);
        } else if let Some(map) = next["set"].as_object_mut() {
            map.remove(&format!("matrix.{slot}.depth"));
        }
        rows.sort_by_key(|r| r["slot"].as_u64());
        next["route"] = json!(rows);
        check(&next)?;
        self.current = next;
        self.bumped();
        Ok(())
    }
}
