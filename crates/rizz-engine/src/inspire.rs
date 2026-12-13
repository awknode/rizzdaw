//! Native tone contract shared by the plan compiler, Studio and headless edits.
//! Factory names are durable IDs. Edited sounds carry their entire patch.
mod banks;
mod voice;
pub use voice::Voice;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use serde_json::Value;
use std::fmt;

macro_rules! choices {
    ($name:ident: $($variant:ident),+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name { $($variant),+ }
        impl $name { pub const ALL: &'static [Self] = &[$(Self::$variant),+]; }
    };
}
choices!(Wave: Sine, Triangle, Saw, Pulse, Reed, Bell, Wire, Comb);
choices!(Filter: Low, Band, High);
choices!(Arp: Off, Octaves, Fifths, Minor, Major, Pendulum, Pulse);
choices!(Source: Lfo, Envelope, Velocity, Key);
choices!(Target: Cutoff, Blend, Phase, Level, Ring);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub source: Source,
    pub target: Target,
    pub depth: i8,
}

/// Times in ms, interval in semitones, detune in cents, LFO in tenths of Hz.
/// Other continuous controls in percent. The four macros are bipolar offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub a: Wave,
    pub b: Wave,
    pub interval: i8,
    pub blend: u8,
    pub unison: u8,
    pub detune: u8,
    pub sub: u8,
    pub noise: u8,
    pub filter: Filter,
    pub cutoff: u8,
    pub resonance: u8,
    pub attack: u16,
    pub decay: u16,
    pub sustain: u8,
    pub release: u16,
    pub rise: u16,
    pub fall: u16,
    pub lfo: u8,
    pub matrix: [Route; 4],
    pub arp: Arp,
    pub division: u8,
    pub gate: u8,
    pub drive: u8,
    pub ring: u8,
    pub chorus: u8,
    pub brightness: i8,
    pub motion: i8,
    pub body: i8,
    pub space: i8,
}

impl Patch {
    fn valid(self) -> bool {
        (-24..=24).contains(&self.interval)
            && (1..=5).contains(&self.unison)
            && self.detune <= 50
            && [
                self.blend,
                self.sub,
                self.noise,
                self.cutoff,
                self.resonance,
                self.sustain,
                self.drive,
                self.ring,
                self.chorus,
            ]
            .into_iter()
            .all(|v| v <= 100)
            && [self.brightness, self.motion, self.body, self.space]
                .into_iter()
                .all(|v| v.unsigned_abs() <= 100)
            && self.matrix.iter().all(|r| r.depth.unsigned_abs() <= 100)
            && (1..=2000).contains(&self.attack)
            && (1..=3000).contains(&self.decay)
            && (5..=2000).contains(&self.release)
            && self.rise <= 2000
            && (1..=3000).contains(&self.fall)
            && (1..=200).contains(&self.lfo)
            && matches!(self.division, 1 | 2 | 3 | 4 | 6 | 8)
            && (10..=100).contains(&self.gate)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tone {
    name: &'static str,
    bank: &'static str,
    patch: Option<Patch>,
}

pub const BANKS: [&str; 9] = [
    "Classic", "Nova", "Velvet", "Glass", "Bloom", "Subspace", "Mosaic", "Ember", "Impact",
];

impl Tone {
    pub const SILK: Self = Self::classic("Silk");
    pub const PRISM: Self = Self::classic("Prism");
    pub const HOLLOW: Self = Self::classic("Hollow");

    const fn classic(name: &'static str) -> Self {
        Self {
            name,
            bank: BANKS[0],
            patch: None,
        }
    }

    pub fn presets() -> impl Iterator<Item = Self> {
        [Self::SILK, Self::PRISM, Self::HOLLOW]
            .into_iter()
            .chain(banks::presets())
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::presets().find(|t| t.name == name)
    }

    pub fn name(self) -> &'static str {
        self.name
    }
    pub fn bank(self) -> &'static str {
        self.bank
    }
    pub fn patch(self) -> Option<Patch> {
        self.patch
    }

    pub fn edited(self, patch: Patch) -> Option<Self> {
        (self.patch.is_some() && patch.valid()).then_some(Self {
            patch: Some(patch),
            ..self
        })
    }

    pub fn modified(self) -> bool {
        self.patch.is_some() && Some(self) != Self::named(self.name)
    }

    pub fn classic_index(self) -> Option<usize> {
        [Self::SILK, Self::PRISM, Self::HOLLOW]
            .iter()
            .position(|&t| t == self)
    }

    pub fn partials(self) -> Option<(f64, f64)> {
        self.classic_index()
            .map(|i| [(0.12, 0.04), (0.5, 0.24), (0., 0.42)][i])
    }

    pub fn release_frames(self, rate: u32) -> usize {
        self.patch.map_or((rate / 10) as usize, |p| {
            let ms = (i32::from(p.release) + 6 * i32::from(p.space)).clamp(5, 2600);
            (u64::from(rate) * ms as u64 / 1000) as usize
        })
    }
}

impl fmt::Debug for Tone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}",
            self.name,
            if self.modified() { " *" } else { "" }
        )
    }
}

impl Serialize for Tone {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.modified() {
            serde_json::json!({"preset": self.name, "patch": self.patch}).serialize(serializer)
        } else {
            serializer.serialize_str(self.name)
        }
    }
}

impl<'de> Deserialize<'de> for Tone {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let data = Value::deserialize(d)?;
        if let Some(name) = data.as_str() {
            return Self::named(name).ok_or_else(|| D::Error::custom("Unknown synth preset"));
        }
        let invalid = || D::Error::custom("Invalid synth patch");
        if data.as_object().is_none_or(|m| m.len() != 2) {
            return Err(invalid());
        }
        let tone = data["preset"]
            .as_str()
            .and_then(Self::named)
            .ok_or_else(invalid)?;
        let mut fields =
            serde_json::to_value(tone.patch.ok_or_else(invalid)?).map_err(D::Error::custom)?;
        for (key, value) in data["patch"].as_object().ok_or_else(invalid)? {
            *fields.get_mut(key).ok_or_else(invalid)? = value.clone();
        }
        tone.edited(serde_json::from_value(fields).map_err(D::Error::custom)?)
            .ok_or_else(invalid)
    }
}
