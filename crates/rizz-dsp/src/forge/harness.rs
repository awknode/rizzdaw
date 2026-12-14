//! Standalone V0 test root until the integrator exposes both modules.
#[path = "../motion/division.rs"]
pub mod division;
#[path = "mod.rs"]
pub mod forge;
pub mod motion {
    pub use super::division;
}
