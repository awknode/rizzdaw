//! Plain-value Forge automation, independent of the legacy effect lane bank.
//! Serialized addresses are slot-relative keys, never plan-local ordinals.
use super::{CONTROLS, control_id};
use crate::automation::{MAX_POINTS, Point, evaluate_at};
use rizz_core::{ConstantTempoMap, Passthrough, Ticks, TimeMap, Track};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

mod rack;
pub use rack::{Mappings, RACK_KEY, RackInputs};

pub const KEY: &str = "org.rizzdaw.forge-lanes";

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Lane {
    pub target: String,
    pub points: Vec<Point>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Lanes {
    version: u8,
    pub lanes: Vec<Lane>,
}

impl Default for Lanes {
    fn default() -> Self {
        Self {
            version: 1,
            lanes: vec![],
        }
    }
}

fn fields(track: &Track) -> Result<Map<String, Value>, String> {
    serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
        .map_err(|_| "Invalid track extensions".into())
}

fn index(key: &str) -> Option<usize> {
    Some(usize::from(control_id(key.strip_prefix("forge.")?)?.0))
}

pub fn bounds(key: &str) -> Option<(f32, f32)> {
    let d = super::DESCRIPTORS.get(index(key)?)?;
    Some((d.min, d.max))
}

impl Lanes {
    pub fn read(track: &Track) -> Result<Self, String> {
        let Some(value) = fields(track)?.remove(KEY) else {
            return Ok(Self::default());
        };
        let data: Self = serde_json::from_value(value)
            .map_err(|_| "Unrecognized Forge automation · original preserved")?;
        data.validate()?;
        Ok(data)
    }

    fn validate(&self) -> Result<(), String> {
        if self.version != 1 || self.lanes.len() > CONTROLS {
            return Err("Unsupported Forge automation version or too many lanes".into());
        }
        for (i, lane) in self.lanes.iter().enumerate() {
            let (min, max) = bounds(&lane.target)
                .ok_or_else(|| format!("lanes[{i}].target: expected continuous Forge control"))?;
            if self.lanes[..i]
                .iter()
                .any(|other| other.target == lane.target)
            {
                return Err(format!("lanes[{i}].target: duplicate"));
            }
            if !(1..=MAX_POINTS).contains(&lane.points.len())
                || lane.points.iter().any(|p| {
                    !(0..=1_000_000_000).contains(&p.tick)
                        || !(f64::from(min)..=f64::from(max)).contains(&p.value)
                })
                || lane.points.windows(2).any(|w| w[0].tick >= w[1].tick)
            {
                return Err(format!("lanes[{i}].points: invalid value, time or count"));
            }
        }
        Ok(())
    }

    pub fn apply(&self, track: &Track) -> Result<Passthrough, String> {
        Self::read(track)?;
        self.validate()?;
        let mut data = fields(track)?;
        // An explicit empty bank masks stale legacy extension snapshots.
        data.insert(
            KEY.into(),
            serde_json::to_value(self).map_err(|e| e.to_string())?,
        );
        Ok(Passthrough::from_json(Value::Object(data).to_string()))
    }

    pub(super) fn compile(
        self,
        map: ConstantTempoMap,
        rack: Option<RackInputs>,
    ) -> Option<Vec<Curve>> {
        self.validate().ok()?;
        let mut curves = Vec::new();
        if let Some(rack) = rack {
            rack.compile(&self, &mut curves)?;
        }
        for lane in self.lanes {
            curves.push(Curve {
                index: index(&lane.target)?,
                points: lane.points,
                mapping: None,
            });
        }
        for curve in &mut curves {
            for point in &mut curve.points {
                point.tick = map.ticks_to_samples(Ticks(point.tick)).get();
            }
        }
        Some(curves)
    }
}

pub(super) struct Curve {
    index: usize,
    points: Vec<Point>,
    mapping: Option<rack::Range>,
}

impl Curve {
    pub(super) fn apply(&self, at: i64, bases: &mut [f64; CONTROLS]) {
        if let Some(base) = bases.get_mut(self.index)
            && let Some(value) = evaluate_at(&self.points, at, |frame| frame)
        {
            *base = self
                .mapping
                .as_ref()
                .map_or(value, |range| range.plain(value));
        }
    }
}
