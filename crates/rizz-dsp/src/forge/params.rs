//! V9 binds expanded keys to dense plan-local IDs. Never persist an index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamId(pub u16);

/// Structural controls are never matrix destinations or smoothed parameters.
pub const RATE_PATTERNS: [&str; 4] = [
    "lfo1.pattern",
    "lfo2.pattern",
    "lfo3.pattern",
    "lfo4.pattern",
];

pub enum Taper {
    Linear,
    Log,
    Integer,
    Choice(&'static [&'static str]),
}
pub struct Descriptor {
    pub key: &'static str,
    pub unit: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub taper: Taper,
    pub smoothing_ms: f32,
    pub help: &'static str,
}
pub trait Registry {
    fn descriptors(&self) -> &[Descriptor];
    fn resolve(&self, key: &str) -> Option<ParamId>;
}
