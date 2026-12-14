//! Forge V0 contracts. Concrete placeholders are not production processors.
pub mod env;
pub use crate::motion::lfo;
pub use crate::zdf as filter;
pub mod matrix;
pub mod osc;
pub mod params;
pub mod tables;
pub mod voice;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seed {
    pub note_tick: i64,
    pub key: u8,
}
