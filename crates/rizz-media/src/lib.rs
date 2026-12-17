//! Audio decoding, resampling, decoded-buffer cache, and waveform peaks
//! (T-11; R-MEDIA-01..03).
//!
//! - [`decode`]: symphonia decoding of WAV/FLAC/MP3/OGG Vorbis to planar `f32`
//!   with the mono/stereo channel policy.
//! - [`resample`]: rubato sinc resampling to the engine rate.
//! - [`cache`]: [`MediaCache`], keyed by `(MediaId, engine_rate)`, handing
//!   out immutable `Arc<DecodedBuffer>`s for render plans.
//! - [`hash`]: BLAKE3 content identity.
//! - [`peaks`]: min/max peak pyramids and the `.rizzpeaks` disk cache (§5.4).
//! - [`import`](mod@import): asynchronous import with progress on worker threads.

pub mod buffer;
pub mod cache;
pub mod decode;
pub mod error;
pub mod hash;
pub mod import;
pub mod peaks;
pub mod resample;
pub mod stream;
pub mod stretch;

pub use buffer::DecodedBuffer;
pub use cache::{CacheKey, CacheStats, MediaCache};
pub use decode::{
    BoundedDecode, DecodeLimit, DecodedAudio, MediaWarning, decode_file, decode_file_bounded,
    decode_file_bounded_verified, decode_file_with_progress,
};
pub use error::MediaError;
pub use hash::{hash_file, to_hex};
pub use import::{
    ImportError, ImportHandle, ImportOptions, ImportOutput, ImportState, import, import_blocking,
};
pub use peaks::{
    PeakCache, PeakLevel, PeakPyramid, PeaksKey, PeaksOrigin, read_peaks, write_peaks,
};
pub use resample::{
    resample_buffer, resample_buffer_with_progress, resample_planar, resample_planar_with_progress,
};
