//! Forge building blocks. Pending voice contracts are opt-in until implemented.
#[cfg(feature = "forge-contracts")]
pub mod env;
#[cfg(feature = "forge-contracts")]
pub use crate::motion::lfo;
pub use crate::zdf as filter;
#[cfg(feature = "forge-contracts")]
pub mod matrix;
pub mod osc;
pub mod params;
pub mod tables;
#[cfg(feature = "forge-contracts")]
pub mod voice;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seed {
    pub note_tick: i64,
    pub key: u8,
}
