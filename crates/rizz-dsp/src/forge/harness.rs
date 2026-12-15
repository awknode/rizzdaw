//! V0 standalone acceptance target until V1–V5 have real implementations.
#[path = "../../tests/common/alloc_guard.rs"]
mod alloc_guard;
#[path = "../motion/division.rs"]
pub mod division;
#[path = "mod.rs"]
pub mod forge;
#[path = "../motion/lfo.rs"]
pub mod lfo;
#[path = "../zdf/mod.rs"]
pub mod zdf;
pub mod motion {
    pub use super::{division, lfo};
}
