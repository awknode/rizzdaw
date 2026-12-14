//! Forge V0 contracts. Concrete placeholders are not production processors.
pub mod env;
pub mod filter;
pub mod lfo;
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
