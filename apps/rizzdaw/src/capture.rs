//! Independent CPAL streams for audio takes and rendered previews.

mod device;
mod preview;

pub use preview::Audition;

type Frame = [f32; 2];
