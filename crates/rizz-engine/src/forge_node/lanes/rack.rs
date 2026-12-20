//! V9 uses Rizz Rack's eight manual controls and M3 curves as instrument
//! bases. The wrapper is ordinary audio, so it skips synth-layer expansion
//! in both old readers and live plans. Clip FX cannot own this wrapper.
use super::{CONTROLS, Curve, Lanes, Point, fields, index};
use crate::{automation::Shape, mix::MusicRack, rack::macro_lanes};
use rizz_core::Track;
use rizz_dsp::forge::params::{DESCRIPTORS, Descriptor};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const RACK_KEY: &str = "org.rizzdaw.forge-rack";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    #[serde(rename = "macro")]
    number: u8,
    target: String,
    start: f64,
    end: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mappings {
    version: u8,
    mappings: Vec<Mapping>,
}

impl Mappings {
    pub fn read(track: &Track) -> Result<Option<Self>, String> {
        let Some(value) = fields(track)?.remove(RACK_KEY) else {
            return Ok(None);
        };
        let entries = value
            .get("mappings")
            .and_then(Value::as_array)
            .ok_or("mappings: expected a named array in a Forge rack object")?;
        if let Some(i) = entries.iter().position(|v| !v.is_object()) {
            return Err(format!("mappings[{i}]: expected an object"));
        }
        let bank: Self = serde_json::from_value(value).map_err(|e| format!("mappings: {e}"))?;
        if bank.version != 1 || bank.mappings.len() > CONTROLS {
            return Err("mappings: expected version 1 with at most seven controls".into());
        }
        for (i, m) in bank.mappings.iter().enumerate() {
            if !(1..=8).contains(&m.number) {
                return Err(format!("mappings[{i}].macro: expected 1–8"));
            }
            if bank.mappings[..i]
                .iter()
                .any(|other| other.target == m.target)
            {
                return Err(format!("mappings[{i}].target: already mapped"));
            }
            let d = index(&m.target)
                .and_then(|n| DESCRIPTORS.get(n))
                .ok_or_else(|| {
                    format!("mappings[{i}].target: expected a continuous forge.<key>")
                })?;
            if d.normalize(m.start).is_none() || d.normalize(m.end).is_none() || m.start == m.end {
                return Err(format!(
                    "mappings[{i}].start/end: expected distinct endpoints within {}–{} {}",
                    d.min, d.max, d.unit
                ));
            }
        }
        Ok(Some(bank))
    }

    pub fn uses(&self, zero_based: usize) -> bool {
        self.mappings
            .iter()
            .any(|m| usize::from(m.number) == zero_based + 1)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RackInputs {
    #[serde(flatten)]
    map: Mappings,
    values: [f32; 8],
    #[serde(rename = "automation")]
    lanes: macro_lanes::Lanes,
    bypass: bool,
}

impl RackInputs {
    /// Descriptor and normalized endpoints of an unambiguous one-based
    /// macro. A bypassed or multi-target control has no single physical unit.
    pub fn single_control(&self, number: usize) -> Option<(&'static Descriptor, f64, f64)> {
        if self.bypass {
            return None;
        }
        let mut mappings = self
            .map
            .mappings
            .iter()
            .filter(|m| usize::from(m.number) == number);
        let m = mappings.next()?;
        if mappings.next().is_some() {
            return None;
        }
        let desc = DESCRIPTORS.get(index(&m.target)?)?;
        let start = desc.normalize(m.start)?;
        let end = desc.normalize(m.end)?;
        (start != end).then_some((desc, start, end))
    }

    /// Active mappings own their plain base. Bypassed mappings are dormant.
    pub fn drives(&self, target: &str) -> bool {
        !self.bypass && self.map.mappings.iter().any(|m| m.target == target)
    }

    pub fn read(track: &Track) -> Result<Option<Self>, String> {
        let rack = MusicRack::read(track)?;
        let Some(map) = Mappings::read(track)? else {
            if rack.is_some() {
                return Err("Expected an explicit Forge rack mapping".into());
            }
            return Ok(None);
        };
        let rack = rack.ok_or("Missing mapped Forge rack")?;
        if !rack.instrument || rack.chains.len() != 1 || !rack.chains[0].stages.is_empty() {
            return Err("Forge requires one synth-layer macro rack without insert stages".into());
        }
        if !rack.bypass {
            let direct = Lanes::read(track)?;
            for (i, mapping) in map.mappings.iter().enumerate() {
                if direct
                    .lanes
                    .iter()
                    .any(|lane| lane.target == mapping.target)
                {
                    return Err(format!(
                        "mappings[{i}].target: {} already has direct automation",
                        mapping.target
                    ));
                }
            }
        }
        let lanes = macro_lanes::Lanes::read(track)?;
        Ok(Some(Self {
            map,
            values: rack.macros,
            lanes,
            bypass: rack.bypass,
        }))
    }

    pub(super) fn compile(self, direct: &Lanes, curves: &mut Vec<Curve>) -> Option<()> {
        if self.bypass {
            return Some(());
        }
        for mapping in self.map.mappings {
            if direct
                .lanes
                .iter()
                .any(|lane| lane.target == mapping.target)
            {
                return None;
            }
            let index = index(&mapping.target)?;
            let control = usize::from(mapping.number).checked_sub(1)?;
            let manual = f64::from(*self.values.get(control)?);
            let points = match self
                .lanes
                .lanes
                .iter()
                .find(|lane| macro_lanes::index(&lane.target) == Ok(control))
            {
                Some(lane) => lane.points.clone(),
                None => vec![Point {
                    tick: 0,
                    value: manual,
                    shape: Shape::Step,
                }],
            };
            let desc = DESCRIPTORS.get(index)?;
            let range = Range {
                desc,
                low: desc.normalize(mapping.start)?,
                high: desc.normalize(mapping.end)?,
                start: mapping.start,
                end: mapping.end,
            };
            curves.push(Curve {
                index,
                points,
                mapping: Some(range),
            });
        }
        Some(())
    }
}

pub(super) struct Range {
    desc: &'static Descriptor,
    low: f64,
    high: f64,
    start: f64,
    end: f64,
}

impl Range {
    // Interpolate the normalized macro first, including inverted log sweeps.
    // At a boundary preserve the exact plain endpoint for the matrix.
    pub(super) fn plain(&self, x: f64) -> f64 {
        if x <= 0. {
            self.start
        } else if x >= 1. {
            self.end
        } else {
            self.desc
                .denormalize((self.low + (self.high - self.low) * x).clamp(0., 1.))
                .unwrap_or(self.start)
        }
    }
}
