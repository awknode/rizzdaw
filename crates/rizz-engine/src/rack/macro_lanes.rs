//! Flow envelopes for the owner's single musical rack. Addresses are one-based
//! on disk; use `index` at the boundary before indexing the eight controls.
use crate::{
    automation::{self, MAX_POINTS, Point},
    mix::MusicRack,
};
use rizz_core::{Passthrough, Track};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub mod capture;

pub const KEY: &str = "org.rizzdaw.rack-macro-lanes";
const LIMIT: usize = 1024 * 1024;

pub fn index(target: &str) -> Result<usize, String> {
    match target.strip_prefix("rack.macro.").map(str::as_bytes) {
        Some([n @ b'1'..=b'8']) => Ok(usize::from(*n - b'1')),
        _ => Err("Expected rack.macro.1 through rack.macro.8".into()),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lane {
    pub target: String,
    pub points: Vec<Point>,
}

impl Lane {
    fn validate_points(&self) -> Result<(), String> {
        if !(1..=MAX_POINTS).contains(&self.points.len())
            || !self.points.iter().all(valid)
            || self.points.windows(2).any(|w| w[0].tick >= w[1].tick)
        {
            return Err("Use 1–4096 increasing ticks with values in 0..1".into());
        }
        Ok(())
    }

    pub fn at(&self, tick: i64) -> Option<f64> {
        automation::evaluate(&self.points, tick)
    }
    pub fn put(&mut self, p: Point) -> Result<(), String> {
        if !valid(&p) {
            return Err("Expected a nonnegative tick and normalized macro value".into());
        }
        match self.points.binary_search_by_key(&p.tick, |q| q.tick) {
            Ok(i) => self.points[i] = p,
            Err(_) if self.points.len() >= MAX_POINTS => return Err("Macro lane full".into()),
            Err(i) => self.points.insert(i, p),
        }
        Ok(())
    }
}
fn valid(p: &Point) -> bool {
    p.tick >= 0 && (0.0..=1.).contains(&p.value)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    let s = track.passthrough().as_json().unwrap_or("{}");
    if s.len() > LIMIT {
        return Err("Track metadata exceeds 1 MiB".into());
    }
    serde_json::from_str(s).map_err(|e| e.to_string())
}

impl Lanes {
    pub fn read(track: &Track) -> Result<Self, String> {
        let Some(raw) = fields(track)?.remove(KEY) else {
            return Ok(Self::default());
        };
        let lanes: Self =
            serde_json::from_value(raw).map_err(|e| format!("Unsupported macro lanes: {e}"))?;
        lanes.validate()?;
        Ok(lanes)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 || self.lanes.len() > 8 {
            return Err("Unsupported macro lane version or count".into());
        }
        let mut seen = [false; 8];
        for lane in &self.lanes {
            let i = index(&lane.target)?;
            if seen[i] {
                return Err("Duplicate macro lane".into());
            }
            seen[i] = true;
            lane.validate_points()?;
        }
        Ok(())
    }
    pub fn apply(&self, track: &Track) -> Result<Passthrough, String> {
        Self::read(track)?;
        self.validate()?;
        let rack = MusicRack::read(track)?.ok_or("Apply a rack first")?;
        rack.check_track(track)?;
        let mut map = fields(track)?;
        if self.lanes.is_empty() {
            map.remove(KEY);
        } else {
            map.insert(
                KEY.into(),
                serde_json::to_value(self).map_err(|e| e.to_string())?,
            );
        }
        let text = Value::Object(map).to_string();
        if text.len() > LIMIT {
            return Err("Track metadata exceeds 1 MiB".into());
        }
        Ok(Passthrough::from_json(text))
    }
}

use rizz_core::{ConstantTempoMap, Ticks, TimeMap};
use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicUsize, Ordering},
};

pub(crate) struct Table {
    manual: f32,
    ticks: Vec<Point>,
    samples: Vec<Point>,
}
pub(crate) fn compile(track: &Track, map: &ConstantTempoMap) -> Option<[Option<Arc<Table>>; 8]> {
    let lanes = Lanes::read(track).ok()?;
    if lanes.lanes.is_empty() {
        return None;
    }
    let rack = MusicRack::read(track).ok()??;
    let mut bank: [Option<Arc<Table>>; 8] = Default::default();
    for lane in lanes.lanes {
        let i = index(&lane.target).ok()?;
        let samples = lane
            .points
            .iter()
            .map(|p| Point {
                tick: map.ticks_to_samples(Ticks(p.tick)).get(),
                ..*p
            })
            .collect();
        bank[i] = Some(Arc::new(Table {
            manual: rack.macros[i],
            samples,
            ticks: lane.points,
        }));
    }
    Some(bank)
}

// Each consumer has its own lease clock. Two parallel stages must not
// consume a 250 ms monitor twice as fast. Only immutable tables are shared.
pub(crate) struct Playback {
    table: Arc<Table>,
    remaining: AtomicUsize,
    monitor: AtomicU32,
    base: AtomicU32,
}
impl Playback {
    pub(crate) fn new(table: &Arc<Table>) -> Self {
        Self {
            table: table.clone(),
            remaining: AtomicUsize::new(0),
            monitor: AtomicU32::new(0),
            base: AtomicU32::new(table.manual.to_bits()),
        }
    }
    pub(crate) fn manual(&self) -> f32 {
        self.table.manual
    }
    pub(crate) fn base(&self) -> f32 {
        f32::from_bits(self.base.load(Ordering::Relaxed))
    }
    pub(crate) fn preview(&self, value: Option<f32>, rate: u32) {
        let frames = if let Some(v) = value.filter(|v| (0.0..=1.).contains(v)) {
            self.monitor.store(v.to_bits(), Ordering::Relaxed);
            rate as usize / 4
        } else {
            0
        };
        self.remaining.store(frames, Ordering::Release);
    }
    pub(crate) fn value(&self, at: i64, previous: Option<&ConstantTempoMap>, publish: bool) -> f32 {
        let left = self.remaining.load(Ordering::Acquire);
        let v = if left > 0 {
            let _ = self.remaining.compare_exchange(
                left,
                left - 1,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
            f32::from_bits(self.monitor.load(Ordering::Relaxed))
        } else {
            let v = if let Some(map) = previous {
                automation::evaluate_at(&self.table.ticks, at, |tick| {
                    map.ticks_to_samples(Ticks(tick)).get()
                })
            } else {
                automation::evaluate(&self.table.samples, at)
            };
            v.map_or(self.table.manual, |v| v as f32)
        };
        if publish {
            self.base.store(v.to_bits(), Ordering::Relaxed);
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::Shape;
    use rizz_core::{Rgb, TrackId};
    use serde_json::json;
    #[test]
    fn strict_macro_lanes_preserve_unsupported_data() {
        for bad in [
            "rack.macro.0",
            "rack.macro.9",
            "rack.macro.01",
            "rack.macro.-1",
            "rack:macro.1",
            "rack.macro.10",
        ] {
            assert!(index(bad).is_err());
        }
        assert_eq!(index("rack.macro.8"), Ok(7));
        let mut lane = Lane {
            target: "rack.macro.1".into(),
            points: vec![],
        };
        let p = Point {
            tick: 0,
            value: 0.,
            shape: Shape::Curved,
        };
        for value in [-0.1, 1.1, f64::NAN, f64::INFINITY] {
            assert!(lane.put(Point { value, ..p }).is_err());
        }
        assert!(lane.put(Point { tick: -1, ..p }).is_err());
        lane.put(p).unwrap();
        lane.put(Point {
            tick: 4,
            value: 1.,
            ..p
        })
        .unwrap();
        assert_eq!(lane.at(1), Some(0.15625));
        let mut lanes = Lanes::default();
        lanes.lanes.push(lane.clone());
        lanes.lanes.push(lane.clone());
        assert!(lanes.validate().is_err());
        lane.points = (0..MAX_POINTS as i64)
            .map(|tick| Point { tick, ..p })
            .collect();
        assert!(lane.put(Point { tick: 4096, ..p }).is_err());
        lane.put(Point { value: 1., ..p }).unwrap();
        assert_eq!(lane.points.len(), 4096);
        let point = json!({"tick":0,"value":0.5,"shape":"step"});
        for raw in [
            json!({"version":2,"lanes":[]}),
            json!({"version":1,"lanes":[],"extra":true}),
            json!({"version":1,"lanes":[{"target":"rack.macro.1","points":[point,point]}]}),
            json!({"version":1,"lanes":[{"target":"rack.macro.1","points":[]}]}),
            Value::Null,
        ] {
            let track = Track::new(TrackId::new(), "A", Rgb::new(0, 0, 0))
                .with_passthrough(Passthrough::from_json(json!({(KEY):raw}).to_string()));
            assert!(Lanes::read(&track).is_err());
            assert!(Lanes::default().apply(&track).is_err());
        }
    }
}
