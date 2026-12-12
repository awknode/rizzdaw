//! Latency-preserving bypass (R-DSP-04).

use rizz_core::params::ParamDesc;
use rizz_core::processor::{ParamBlock, Processor};

/// A fixed stereo delay of `latency` samples (allocated once; RT-safe
/// processing). A latency of 0 passes audio through unchanged.
#[derive(Debug, Clone, PartialEq)]
pub struct BypassDelay {
    buf_l: Box<[f32]>,
    buf_r: Box<[f32]>,
    pos: usize,
}

impl BypassDelay {
    /// A delay of `latency` samples (non-RT; allocates).
    #[must_use]
    pub fn new(latency: u32) -> Self {
        let n = latency as usize;
        Self {
            buf_l: vec![0.0; n].into_boxed_slice(),
            buf_r: vec![0.0; n].into_boxed_slice(),
            pos: 0,
        }
    }

    /// The delay in samples.
    #[must_use]
    pub fn latency(&self) -> u32 {
        u32::try_from(self.buf_l.len()).unwrap_or(u32::MAX)
    }

    /// Delays `frames` frames in place (RT-safe).
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize) {
        let n = self.buf_l.len();
        if n == 0 {
            return;
        }
        let frames = frames.min(left.len()).min(right.len());
        for (l, r) in left[..frames].iter_mut().zip(right[..frames].iter_mut()) {
            std::mem::swap(l, &mut self.buf_l[self.pos]);
            std::mem::swap(r, &mut self.buf_r[self.pos]);
            self.pos += 1;
            if self.pos == n {
                self.pos = 0;
            }
        }
    }

    /// Feeds `frames` frames into the delay history without producing output
    /// (RT-safe). This keeps the history current while a device is enabled,
    /// so bypassing it later is continuous.
    pub fn write(&mut self, left: &[f32], right: &[f32], frames: usize) {
        let n = self.buf_l.len();
        if n == 0 {
            return;
        }
        let frames = frames.min(left.len()).min(right.len());
        for (&l, &r) in left[..frames].iter().zip(right[..frames].iter()) {
            self.buf_l[self.pos] = l;
            self.buf_r[self.pos] = r;
            self.pos += 1;
            if self.pos == n {
                self.pos = 0;
            }
        }
    }

    /// Clears the history (RT-safe).
    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.pos = 0;
    }
}

/// Wraps a device so that disabling it keeps its latency (R-DSP-04): a
/// bypassed device with latency L delays the signal by L samples, so
/// toggling a device never shifts the timeline.
///
/// - Enabled: the input is fed into the bypass delay history, then the
///   inner device processes in place.
/// - Disabled: the inner device is not run and the input passes through a
///   [`BypassDelay`] of the reported latency.
/// - [`Processor::latency_samples`] always reports the latency captured at
///   construction or at the last `set_sample_rate`, whatever the enabled
///   state.
///
/// Limitation: while bypassed, the inner device's own state (including any
/// internal delay buffer) is frozen, so re-enabling it can replay up to L
/// stale samples. The bypass delay history is always current, so switching
/// *to* bypass is continuous.
pub struct Bypass {
    inner: Box<dyn Processor>,
    delay: BypassDelay,
    enabled: bool,
}

impl std::fmt::Debug for Bypass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bypass")
            .field("latency", &self.delay.latency())
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl Bypass {
    /// Wraps `inner`, initially enabled (non-RT; allocates the delay).
    #[must_use]
    pub fn new(inner: Box<dyn Processor>) -> Self {
        let delay = BypassDelay::new(inner.latency_samples());
        Self {
            inner,
            delay,
            enabled: true,
        }
    }

    /// Enables or bypasses the device (RT-safe; takes effect at the next
    /// `process`).
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Whether the device is enabled.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The wrapped device.
    #[must_use]
    pub fn inner(&self) -> &dyn Processor {
        self.inner.as_ref()
    }

    /// The wrapped device, mutably.
    pub fn inner_mut(&mut self) -> &mut dyn Processor {
        self.inner.as_mut()
    }

    /// Unwraps the inner device.
    #[must_use]
    pub fn into_inner(self) -> Box<dyn Processor> {
        self.inner
    }
}

impl Processor for Bypass {
    fn params(&self) -> &'static [ParamDesc] {
        self.inner.params()
    }

    fn set_sample_rate(&mut self, sample_rate: u32, max_block: usize) {
        self.inner.set_sample_rate(sample_rate, max_block);
        let latency = self.inner.latency_samples();
        if latency == self.delay.latency() {
            self.delay.reset();
        } else {
            self.delay = BypassDelay::new(latency);
        }
    }

    fn reset(&mut self) {
        self.inner.reset();
        self.delay.reset();
    }

    fn latency_samples(&self) -> u32 {
        self.delay.latency()
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, params: &ParamBlock) {
        if self.enabled {
            self.delay.write(left, right, frames);
            self.inner.process(left, right, frames, params);
        } else {
            self.delay.process(left, right, frames);
        }
    }
}

/// A test device that delays audio by a fixed number of samples and reports
/// that latency (R-DSP-04 verification). Available in this crate's tests and
/// to other crates via the `test-devices` feature.
#[cfg(any(test, feature = "test-devices"))]
#[derive(Debug, Clone, PartialEq)]
pub struct LatencyTestDevice {
    delay: BypassDelay,
}

#[cfg(any(test, feature = "test-devices"))]
impl LatencyTestDevice {
    /// A device with `latency` samples of latency (allocates).
    #[must_use]
    pub fn new(latency: u32) -> Self {
        Self {
            delay: BypassDelay::new(latency),
        }
    }
}

#[cfg(any(test, feature = "test-devices"))]
impl Processor for LatencyTestDevice {
    fn params(&self) -> &'static [ParamDesc] {
        &[]
    }

    fn set_sample_rate(&mut self, _sample_rate: u32, _max_block: usize) {
        self.delay.reset();
    }

    fn reset(&mut self) {
        self.delay.reset();
    }

    fn latency_samples(&self) -> u32 {
        self.delay.latency()
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, _: &ParamBlock) {
        self.delay.process(left, right, frames);
    }
}
