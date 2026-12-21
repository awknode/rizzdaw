//! Offline music theory and composition helpers.
pub mod pattern;
pub mod scale;

/// Longest editable synth pattern. This does not change the live recording
/// window, note budget or limits on rendering a backing clip.
pub const MAX_PATTERN_BARS: u32 = 64;
