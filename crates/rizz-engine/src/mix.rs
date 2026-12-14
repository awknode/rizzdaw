//! Control-side patch model shared by the compiler and the native canvas.
pub(crate) mod dsp;
mod graph;

pub use crate::music_rack::{MusicRack, RackChain, RackControl, RackStage};
pub(crate) use graph::{Graph, Route};
use rizz_core::{Document, Passthrough, Track, TrackId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const KEY: &str = "org.rizzdaw.mix";

/// Check a proposed edit before installing it. A deleted track is recoverable:
/// compile reports a warning and keeps the remaining routes editable.
pub fn validate_graph(doc: &Document) -> Result<(), String> {
    Graph::build(doc).map(|_| ())
}

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    #[default]
    Track,
    Group,
    Echo,
    Room,
}

#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub tick: i64,
    pub value: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub version: u8,
    pub role: Role,
    /// None means the final mix. The send carries an additional copy.
    pub output: Option<TrackId>,
    pub send: Option<TrackId>,
    pub send_db: f32,
    /// Control signal only; its audio is never mixed into this track.
    pub duck_from: Option<TrackId>,
    pub duck_db: f32,
    /// Relative dB and pan offsets at absolute project ticks.
    pub volume: Vec<Point>,
    pub pan: Vec<Point>,
    /// Optional low-pass cutoff in Hz. No points means a true bypass.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cutoff: Vec<Point>,
    pub position: Option<[f32; 2]>,
}

impl Default for Patch {
    fn default() -> Self {
        Self {
            version: 1,
            role: Role::Track,
            output: None,
            send: None,
            send_db: -12.,
            duck_from: None,
            duck_db: 9.,
            volume: vec![],
            pan: vec![],
            cutoff: vec![],
            position: None,
        }
    }
}

impl Patch {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1
            || !(-60.0..=0.).contains(&self.send_db)
            || !(0.0..=24.).contains(&self.duck_db)
            || self
                .position
                .is_some_and(|p| p.iter().any(|x| x.abs() > 100_000. || !x.is_finite()))
        {
            return Err("Unsupported routing settings".into());
        }
        for (lane, min, max) in [
            (&self.volume, -60., 12.),
            (&self.pan, -1., 1.),
            (&self.cutoff, 20., 20000.),
        ] {
            if lane.len() > 1024
                || lane
                    .iter()
                    .any(|p| p.tick < 0 || !(min..=max).contains(&p.value))
                || lane.windows(2).any(|p| p[0].tick >= p[1].tick)
            {
                return Err("Invalid automation points".into());
            }
        }
        Ok(())
    }

    fn data(track: &Track) -> Result<serde_json::Map<String, Value>, String> {
        serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
            .map_err(|e| e.to_string())
    }

    pub fn read(track: &Track) -> Result<Self, String> {
        let Some(value) = Self::data(track)?.remove(KEY) else {
            return Ok(Self::default());
        };
        let patch: Self = serde_json::from_value(value).map_err(|e| e.to_string())?;
        patch.validate()?;
        Ok(patch)
    }

    pub fn apply(&self, track: &Track) -> Result<Track, String> {
        self.validate()?;
        Self::read(track)?;
        let mut map = Self::data(track)?;
        // The compatibility Extensions map on a reopened project still holds
        // the old route. Keep an explicit default to supersede it on save.
        if *self != Self::default() || map.contains_key(KEY) {
            map.insert(
                KEY.into(),
                serde_json::to_value(self).map_err(|e| e.to_string())?,
            );
        }
        let json = serde_json::to_string(&map).map_err(|e| e.to_string())?;
        Ok(track.clone().with_passthrough(Passthrough::from_json(json)))
    }
}
