//! Forge oscillators, filters, modulation and voice state.
pub mod env;
pub mod fx;
pub use crate::motion::lfo;
pub use crate::zdf as filter;
pub mod matrix;
pub mod osc;
pub mod osc_extras;
pub mod params;
pub mod presets;
pub mod recipes;
pub mod tables;
pub mod voice;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seed {
    pub note_tick: i64,
    pub key: u8,
}
