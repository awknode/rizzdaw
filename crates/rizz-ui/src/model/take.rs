//! A recording destination and live UI feedback, separate from project data.
use rizz_core::TrackId;

/// None creates a new track; Some layers a new clip on an existing track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TakeTarget {
    pub track: Option<TrackId>,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TakeView {
    pub target: TakeTarget,
    /// Duration drawn from captured frames, in ticks.
    pub length: i64,
    /// One of Ready, Opening, Count-in, Recording, Finalizing, Importing.
    pub phase: &'static str,
    /// Bounded UI peak history normalized across the take (linear 0..1).
    pub peaks: std::sync::Arc<[f32]>,
}
