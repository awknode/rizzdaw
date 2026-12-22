//! Control-side patch model shared by the compiler and the native canvas.
pub(crate) mod dsp;
mod graph;
pub mod recipes;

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
        if value.get("version").and_then(Value::as_u64) == Some(2) {
            return Err("Routing version 2 requires a routing v2 reader".into());
        }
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

/// Control-side model. Separate names keep legacy literals and exhaustive matches valid.
pub mod v2 {
    use super::{KEY, Patch as Legacy, Point, Role as LegacyRole};
    use rizz_core::{DeviceId, DeviceKind, Passthrough, Track, TrackId};
    use serde::{Deserialize, Serialize};
    use serde_json::Value;
    use std::collections::BTreeSet;

    pub const MAX_SENDS: usize = 8;

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Role {
        Track,
        Group,
        Echo,
        Room,
        Return,
    }

    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Tap {
        #[default]
        PostFader,
        PreFader,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct Send {
        pub target: TrackId,
        pub db: f32,
        pub tap: Tap,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct DeviceKey {
        pub device: DeviceId,
        pub source: TrackId,
        pub tap: Tap,
    }

    /// A CLAP edge must not silently follow a replacement in the same slot.
    /// This records identity only. The native host must independently approve
    /// the module and negotiate an actual key port on every activation.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct ClapKeyBinding {
        pub device: DeviceId,
        pub instance: rizz_core::PluginInstanceId,
        pub plugin_id: String,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    #[serde(default, deny_unknown_fields)]
    pub struct Duck {
        pub amount_db: f32,
        pub attack_ms: f32,
        pub release_ms: f32,
        pub full_depth_dbfs: f32,
        pub key_tap: Tap,
    }

    impl Default for Duck {
        fn default() -> Self {
            Self {
                amount_db: 9.,
                attack_ms: 6.,
                release_ms: 140.,
                full_depth_dbfs: -6.,
                key_tap: Tap::PostFader,
            }
        }
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct Patch {
        pub version: u8,
        pub role: Role,
        pub output: Option<TrackId>,
        pub sends: Vec<Send>,
        /// Retain a v1 send knob even when no destination is selected.
        #[serde(default = "idle_level")]
        pub idle_send_db: f32,
        pub duck_from: Option<TrackId>,
        #[serde(default)]
        pub duck: Duck,
        #[serde(default)]
        pub device_keys: Vec<DeviceKey>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub clap_keys: Vec<ClapKeyBinding>,
        pub volume: Vec<Point>,
        pub pan: Vec<Point>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub cutoff: Vec<Point>,
        pub position: Option<[f32; 2]>,
    }

    fn idle_level() -> f32 {
        -12.
    }

    impl Default for Patch {
        fn default() -> Self {
            Legacy::default().into()
        }
    }

    impl From<Legacy> for Patch {
        fn from(p: Legacy) -> Self {
            Self {
                version: 2,
                role: match p.role {
                    LegacyRole::Track => Role::Track,
                    LegacyRole::Group => Role::Group,
                    LegacyRole::Echo => Role::Echo,
                    LegacyRole::Room => Role::Room,
                },
                output: p.output,
                sends: p
                    .send
                    .into_iter()
                    .map(|target| Send {
                        target,
                        db: p.send_db,
                        tap: Tap::PostFader,
                    })
                    .collect(),
                idle_send_db: if p.send.is_none() {
                    p.send_db
                } else {
                    idle_level()
                },
                duck_from: p.duck_from,
                duck: Duck {
                    amount_db: p.duck_db,
                    ..Duck::default()
                },
                device_keys: vec![],
                clap_keys: vec![],
                volume: p.volume,
                pan: p.pan,
                cutoff: p.cutoff,
                position: p.position,
            }
        }
    }

    impl Patch {
        // Reuse the existing lane, position and amount rules, even for v2-only routes.
        fn common(&self) -> Legacy {
            Legacy {
                role: match self.role {
                    Role::Track => LegacyRole::Track,
                    Role::Group | Role::Return => LegacyRole::Group,
                    Role::Echo => LegacyRole::Echo,
                    Role::Room => LegacyRole::Room,
                },
                output: self.output,
                send_db: self.idle_send_db,
                duck_from: self.duck_from,
                duck_db: self.duck.amount_db,
                volume: self.volume.clone(),
                pan: self.pan.clone(),
                cutoff: self.cutoff.clone(),
                position: self.position,
                ..Legacy::default()
            }
        }

        pub fn validate(&self) -> Result<(), String> {
            if self.version != 2 {
                return Err(format!("Expected routing version 2, got {}", self.version));
            }
            if self.sends.len() > MAX_SENDS {
                return Err("At most 8 sends per track".into());
            }
            for (i, s) in self.sends.iter().enumerate() {
                if !(-60.0..=6.).contains(&s.db) {
                    return Err(format!("sends[{i}].db must be between -60 and +6"));
                }
                if self.sends[..i].iter().any(|x| x.target == s.target) {
                    return Err(format!("sends[{i}] duplicates an audio destination"));
                }
            }
            if !(0.1..=50.).contains(&self.duck.attack_ms)
                || !(10.0..=1000.).contains(&self.duck.release_ms)
                || !(-40.0..=0.).contains(&self.duck.full_depth_dbfs)
            {
                return Err("Invalid duck attack, release or full depth".into());
            }
            let mut devices = BTreeSet::new();
            if self
                .device_keys
                .iter()
                .any(|key| !devices.insert(key.device))
            {
                return Err("Only one key per device".into());
            }
            for binding in &self.clap_keys {
                if !devices.remove(&binding.device)
                    || binding.plugin_id.is_empty()
                    || binding
                        .plugin_id
                        .chars()
                        .any(|c| c.is_whitespace() || c.is_control())
                    || binding
                        .plugin_id
                        .get(..5)
                        .is_some_and(|s| s.eq_ignore_ascii_case("vst3:"))
                {
                    return Err("Invalid, duplicate or orphan CLAP key binding".into());
                }
            }
            self.common().validate()
        }

        pub fn disconnect_key(&mut self, device: DeviceId) {
            self.device_keys.retain(|k| k.device != device);
            self.clap_keys.retain(|k| k.device != device);
        }

        pub fn validate_for(&self, track: &Track) -> Result<(), String> {
            self.validate()?;
            if self.sends.iter().any(|s| s.target == track.id()) {
                return Err("Cannot send to self".into());
            }
            for key in &self.device_keys {
                let slot = track
                    .devices()
                    .iter()
                    .find(|d| d.id() == key.device)
                    .ok_or_else(|| format!("Key device {} is not on this track", key.device))?;
                // Persist the route even while the module is offline. Native
                // checkout separately verifies role, layout and activation.
                let binding = self.clap_keys.iter().find(|b| b.device == key.device);
                let routable = match slot.kind() {
                    DeviceKind::Builtin(kind) => {
                        binding.is_none() && rizz_dsp::key::supports_key(*kind)
                    }
                    DeviceKind::Clap {
                        plugin_id,
                        instance,
                        ..
                    } => match binding {
                        Some(b) => &b.plugin_id == plugin_id && b.instance == *instance,
                        None => plugin_id.starts_with("vst3:"),
                    },
                };
                if !routable {
                    return Err(format!("Device {} does not support a key", key.device));
                }
            }
            Ok(())
        }

        /// For Graph::build after resolving IDs. Missing tracks retain v1 warning policy.
        pub fn validate_targets(
            &self,
            role: impl Fn(TrackId) -> Option<Role>,
        ) -> Result<(), String> {
            if self
                .output
                .and_then(&role)
                .is_some_and(|r| r != Role::Group)
            {
                return Err("choose a group or Final Mix for output".into());
            }
            for s in &self.sends {
                // A deleted bus can leave both v1 fields pointing to the same absent ID.
                if let Some(target) = role(s.target)
                    && (target == Role::Track || self.output == Some(s.target))
                {
                    return Err("send to a different group or effect bus".into());
                }
            }
            Ok(())
        }

        pub fn as_v1(&self) -> Result<Option<Legacy>, String> {
            self.validate()?;
            if self.role == Role::Return
                || !self.device_keys.is_empty()
                || self.duck
                    != (Duck {
                        amount_db: self.duck.amount_db,
                        ..Duck::default()
                    })
                || self.sends.len() > 1
            {
                return Ok(None);
            }
            let mut p = self.common();
            if let Some(s) = self.sends.first() {
                if s.tap != Tap::PostFader || s.db > 0. || self.idle_send_db != idle_level() {
                    return Ok(None);
                }
                p.send = Some(s.target);
                p.send_db = s.db;
            }
            Ok(Some(p))
        }

        pub fn read(track: &Track) -> Result<Self, String> {
            let Some(value) = Legacy::data(track)?.remove(KEY) else {
                return Ok(Self::default());
            };
            match value.get("version").and_then(Value::as_u64) {
                Some(1) => Legacy::read(track).map(Self::from),
                Some(2) => {
                    let patch: Self = serde_json::from_value(value).map_err(|e| e.to_string())?;
                    patch.validate_for(track)?;
                    Ok(patch)
                }
                _ => Err("Unsupported routing version; expected 1 or 2".into()),
            }
        }

        pub fn apply(&self, track: &Track) -> Result<Track, String> {
            self.validate_for(track)?;
            let previous = Self::read(track)?;
            let mut data = Legacy::data(track)?;
            let value = match self.as_v1()? {
                Some(_) if previous == *self && data.get(KEY).is_none_or(|v| v["version"] == 1) => {
                    return Ok(track.clone());
                }
                Some(p) => serde_json::to_value(p),
                None => serde_json::to_value(self),
            }
            .map_err(|e| e.to_string())?;
            data.insert(KEY.into(), value);
            let json = serde_json::to_string(&data).map_err(|e| e.to_string())?;
            Ok(track.clone().with_passthrough(Passthrough::from_json(json)))
        }
    }
}
