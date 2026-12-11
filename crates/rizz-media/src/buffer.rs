//! Immutable decoded audio buffers shared with the engine (§2.1, R-MEDIA-01).

/// Decoded audio, planar `f32`, at a fixed sample rate.
///
/// A `DecodedBuffer` is immutable once constructed. It is shared as
/// `Arc<DecodedBuffer>`: cloning the `Arc` is cheap, and the audio thread may
/// read samples through [`DecodedBuffer::channel`] without locks or
/// allocation. Dropping the last `Arc` deallocates, so the engine must retire
/// plans on its collector thread (§2.1), never on the audio thread.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedBuffer {
    channels: Box<[Box<[f32]>]>,
    sample_rate: u32,
    frames: usize,
}

impl DecodedBuffer {
    /// Builds a buffer from planar channel data.
    ///
    /// Returns `None` if `channels` is empty, the channels have different
    /// lengths, or `sample_rate` is zero.
    #[must_use]
    pub fn new(channels: Vec<Vec<f32>>, sample_rate: u32) -> Option<Self> {
        let frames = channels.first()?.len();
        if sample_rate == 0 || channels.iter().any(|c| c.len() != frames) {
            return None;
        }
        Some(Self {
            channels: channels.into_iter().map(Vec::into_boxed_slice).collect(),
            sample_rate,
            frames,
        })
    }

    /// Number of channels (1 or 2 for imported media, per the channel policy).
    #[must_use]
    pub fn num_channels(&self) -> usize {
        self.channels.len()
    }

    /// Length in frames.
    #[must_use]
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// Sample rate in Hz.
    #[must_use]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Samples of channel `index`, or an empty slice if out of range
    /// (real-time safe: no panic, no allocation).
    #[must_use]
    pub fn channel(&self, index: usize) -> &[f32] {
        self.channels.get(index).map_or(&[], |c| c)
    }

    /// All channels.
    #[must_use]
    pub fn channels(&self) -> &[Box<[f32]>] {
        &self.channels
    }

    /// Duration in seconds.
    #[must_use]
    pub fn duration_secs(&self) -> f64 {
        self.frames as f64 / f64::from(self.sample_rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construct_and_read() {
        let b = DecodedBuffer::new(vec![vec![1.0, 2.0], vec![3.0, 4.0]], 48_000).unwrap();
        assert_eq!(b.num_channels(), 2);
        assert_eq!(b.frames(), 2);
        assert_eq!(b.channel(1), &[3.0, 4.0]);
        assert!(b.channel(2).is_empty());
        assert!(DecodedBuffer::new(vec![], 48_000).is_none());
        assert!(DecodedBuffer::new(vec![vec![1.0], vec![]], 48_000).is_none());
        assert!(DecodedBuffer::new(vec![vec![1.0]], 0).is_none());
    }
}
