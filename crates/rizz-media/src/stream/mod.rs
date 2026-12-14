//! Opt-in WAV reader (T-185). The resident import path is still the default.
//!
//! On a worker call [`scan`], passing the saved hash when reopening. A
//! [`Selection::Resident`] requires ordinary import (including identity checks).
//! Share one [`PagePool`] across the paged sources. Drive [`Reader::run`] on
//! one worker or call [`Reader::step`] manually for offline use. Request by
//! native frame; drain [`PagePool::poll`] for both success and failure. Call
//! [`PagePool::invalidate`] before seeking, cancelling or relinking. Drop the
//! pool before joining the reader. **All of this is off the audio thread**;
//! only borrowed [`Lease`] sample access is suitable for a callback.

mod pool;
mod pyramid;
mod wav;

pub use pool::{Completion, Lease, PageKey, PagePool, Reader, Request, Stats};
pub use wav::{Source, scan};

/// Fixed page size (the last page may expose fewer samples).
pub const PAGE_FRAMES: usize = 8192;
/// Maximum pool capacity: 16 MiB of planar stereo f32, including leased pages.
pub const MAX_PAGES: usize = 256;

/// A reason to delegate to the existing resident decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallback {
    Container,
    Encoding,
    Channels,
    Resample,
    Short,
}

/// A successful paged scan includes native peaks ready for `write_peaks`.
pub enum Selection {
    Resident(Fallback),
    Paged {
        source: Source,
        peaks: crate::PeakPyramid,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("invalid WAV: {0}")]
    Invalid(&'static str),
    #[error("source changed or hash mismatch")]
    Changed,
    #[error("scan cancelled or generation superseded")]
    Cancelled,
    #[error("source frame out of range")]
    Range,
    #[error("expected 1 <= depth <= pages <= 256")]
    Capacity,
    #[error("outstanding read limit reached; drain completions")]
    Full,
    #[error("all pages pinned or reserved")]
    Busy,
    #[error("reader disconnected; retire this pool")]
    Disconnected,
}

#[cfg(test)]
mod tests;
