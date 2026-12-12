//! Injectable monotonic clock for callback load measurement (R-RT-04).

use std::time::{Duration, Instant};

/// A monotonic clock. `now` must be RT-safe (no allocation, no locks).
pub trait Clock: Send {
    /// Time since an arbitrary fixed origin.
    fn now(&self) -> Duration;
}

/// The real clock, based on [`std::time::Instant`] (allowed on the audio
/// thread by R-RT-04).
#[derive(Debug, Clone, Copy)]
pub struct MonotonicClock {
    origin: Instant,
}

impl MonotonicClock {
    /// A clock whose origin is now.
    #[must_use]
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for MonotonicClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for MonotonicClock {
    fn now(&self) -> Duration {
        self.origin.elapsed()
    }
}
