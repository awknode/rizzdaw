//! Media error type (R-MEDIA-01 failure reporting).

use std::io;

/// Why a media operation failed. `Display` gives a short, user-presentable
/// reason; the UI combines it with the file name (R-MEDIA-01, §8).
#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    /// The file could not be opened or read.
    #[error("the file could not be read: {0}")]
    Io(#[from] io::Error),
    /// The container or codec is not supported.
    #[error("unsupported audio format: {0}")]
    Unsupported(String),
    /// The file is damaged or not a valid audio file.
    #[error("the file is damaged or not a valid audio file: {0}")]
    Corrupt(String),
    /// The file contains no decodable audio track.
    #[error("the file contains no audio track")]
    NoAudioTrack,
    /// The file decoded to zero audio frames.
    #[error("the file contains no audio")]
    Empty,
    /// Resampling failed.
    #[error("resampling failed: {0}")]
    Resample(String),
    /// A `.rizzpeaks` file is malformed or does not match its source (§5.4).
    #[error("peak cache file is invalid: {0}")]
    PeaksInvalid(String),
    /// The operation was cancelled.
    #[error("the import was cancelled")]
    Cancelled,
}
