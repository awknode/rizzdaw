//! Plain-value Forge automation, independent of the legacy effect lane bank.
//! Serialized addresses are slot-relative keys, never plan-local ordinals.
use super::{CONTROLS, control_id};
use crate::automation::{MAX_POINTS, Point, evaluate_at};
use rizz_core::{
    ConstantTempoMap, DeviceId, NativeInstrumentSlot, Passthrough, Ticks, TimeMap, Track,
};
use rizz_dsp::forge::matrix::Route;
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bindings: Vec<Binding>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    instrument: DeviceId,
    slot: u8,
    source: String,
    via: Option<String>,
    dest: String,
}

impl Binding {
    fn resolve(instrument: &NativeInstrumentSlot, slot: u8) -> Result<Self, String> {
        let (source, via, dest) = crate::forge_patch::route_at(instrument, slot)?;
        Ok(Self {
            instrument: instrument.id,
            slot,
            source,
            via,
            dest,
        })
    }

    fn matches(&self, route: &Route) -> bool {
        use crate::forge_patch::source;
        source(&self.source) == Some(route.source)
            && self.via.as_deref().map(source) == route.via.map(Some)
            && control_id(&self.dest) == Some(route.dest)
    }
}

/// One-based canonical address. Matrix depths are not M2 destinations.
pub fn depth_slot(key: &str) -> Option<u8> {
    let n = key.strip_prefix("forge.matrix.")?.strip_suffix(".depth")?;
    let slot = n.parse::<u8>().ok()?;
    ((1..=16).contains(&slot) && n == slot.to_string()).then_some(slot)
}

impl Default for Lanes {
    fn default() -> Self {
        Self {
            version: 1,
            lanes: vec![],
            bindings: vec![],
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
    if depth_slot(key).is_some() {
        return Some((-1., 1.));
    }
    let d = super::DESCRIPTORS.get(index(key)?)?;
    Some((d.min, d.max))
}

impl Lanes {
    /// Check a pending replacement before it can orphan or repurpose a lane.
    pub fn check_instrument(&self, instrument: &NativeInstrumentSlot) -> Result<(), String> {
        self.validate()?;
        for b in &self.bindings {
            if Binding::resolve(instrument, b.slot).as_ref() != Ok(b) {
                return Err(format!(
                    "Matrix {} route changed · clear forge:matrix.{}.depth automation before replacing the route",
                    b.slot, b.slot
                ));
            }
        }
        Ok(())
    }

    /// Worker transaction shared by the host and CLI. Empty points remove
    /// the binding; a later insertion resolves the then-current route anew.
    pub fn set_depth(
        &mut self,
        instrument: &NativeInstrumentSlot,
        target: &str,
        points: Vec<Point>,
    ) -> Result<(), String> {
        self.check_instrument(instrument)?;
        let slot = depth_slot(target)
            .ok_or("Expected forge.matrix.1.depth through forge.matrix.16.depth")?;
        let binding = Binding::resolve(instrument, slot)?;
        let mut next = self.clone();
        if points.is_empty() {
            next.lanes.retain(|lane| lane.target != target);
            next.bindings.retain(|b| b.slot != slot);
        } else if let Some(lane) = next.lanes.iter_mut().find(|lane| lane.target == target) {
            lane.points = points;
        } else {
            next.bindings.push(binding);
            next.lanes.push(Lane {
                target: target.to_owned(),
                points,
            });
        }
        next.version = if next.bindings.is_empty() { 1 } else { 2 };
        next.validate()?;
        *self = next;
        Ok(())
    }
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
        let expected = if self.bindings.is_empty() { 1 } else { 2 };
        if self.version != expected
            || self.bindings.len() > 16
            || self.lanes.len() > CONTROLS + self.bindings.len()
        {
            return Err("Unsupported Forge automation version or too many lanes".into());
        }
        let mut bound = 0;
        for (i, lane) in self.lanes.iter().enumerate() {
            if let Some(slot) = depth_slot(&lane.target) {
                if !self.bindings.iter().any(|b| b.slot == slot) {
                    return Err(format!("lanes[{i}]: unbound Matrix depth"));
                }
                bound += 1;
            }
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
        if bound != self.bindings.len() {
            return Err("Unexpected Matrix binding".into());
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
        routes: &[Option<Route>; 16],
    ) -> Option<(Vec<Curve>, Vec<DepthCurve>)> {
        self.validate().ok()?;
        for binding in &self.bindings {
            if !binding.matches(routes[usize::from(binding.slot - 1)].as_ref()?) {
                return None;
            }
        }
        let mut depths = Vec::new();
        let mut curves = Vec::new();
        if let Some(rack) = rack {
            rack.compile(&self, &mut curves)?;
        }
        for mut lane in self.lanes {
            if let Some(slot) = depth_slot(&lane.target) {
                for point in &mut lane.points {
                    point.tick = map.ticks_to_samples(Ticks(point.tick)).get();
                }
                depths.push(DepthCurve {
                    index: usize::from(slot - 1),
                    points: lane.points,
                });
                continue;
            }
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
        Some((curves, depths))
    }
}

pub(super) struct DepthCurve {
    index: usize,
    points: Vec<Point>,
}

impl DepthCurve {
    pub(super) fn apply(&self, at: i64, routes: &mut [Option<Route>; 16]) {
        if let Some(route) = &mut routes[self.index]
            && let Some(value) = evaluate_at(&self.points, at, |frame| frame)
        {
            route.depth = value as f32;
        }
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
