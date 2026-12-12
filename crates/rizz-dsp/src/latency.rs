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

/// Fixed-latency dry/wet switch shared by the engine and standalone [`Bypass`].
/// Contains history only: the caller owns the enabled flag (R-DSP-04).
///
/// The dry history always advances. Disabled devices don't run. On resuming,
/// run the wet path immediately but use delayed dry audio for the first L
/// output frames, until the wet delay contains post-enable input. This works
/// even for a one-frame bypass or a transition spanning multiple blocks.
#[derive(Debug)]
pub struct BypassState {
    dry: BypassDelay,
    warmup: usize,
    prefix_l: Box<[f32]>,
    prefix_r: Box<[f32]>,
}

impl BypassState {
    /// Preallocates a stereo dry delay and at most L frames of transition
    /// audio (non-RT; zero latency needs no buffers).
    #[must_use]
    pub fn new(latency: u32) -> Self {
        Self {
            dry: BypassDelay::new(latency),
            warmup: 0,
            prefix_l: vec![0.; latency as usize].into_boxed_slice(),
            prefix_r: vec![0.; latency as usize].into_boxed_slice(),
        }
    }

    /// Processes matching stereo slices in place, calling `wet` only when
    /// enabled. No block splitting or allocation, including on transitions.
    #[inline]
    pub fn process(
        &mut self,
        enabled: bool,
        left: &mut [f32],
        right: &mut [f32],
        wet: impl FnOnce(&mut [f32], &mut [f32]),
    ) {
        let n = left.len().min(right.len());
        if n == 0 {
            return;
        }
        if !enabled {
            self.dry.process(left, right, n);
            self.warmup = self.prefix_l.len();
            return;
        }
        let k = self.warmup.min(n);
        if k > 0 {
            self.prefix_l[..k].copy_from_slice(&left[..k]);
            self.prefix_r[..k].copy_from_slice(&right[..k]);
            self.dry.process(&mut self.prefix_l, &mut self.prefix_r, k);
            self.warmup -= k;
        }
        self.dry.write(&left[k..], &right[k..], n - k);
        wet(&mut left[..n], &mut right[..n]);
        if k > 0 {
            left[..k].copy_from_slice(&self.prefix_l[..k]);
            right[..k].copy_from_slice(&self.prefix_r[..k]);
        }
    }

    fn reset(&mut self) {
        self.dry.reset();
        self.warmup = 0;
    }
}

/// Standalone wrapper around a processor and its [`BypassState`]. The engine
/// owns its own switch, so engine factories return unwrapped processors.
pub struct Bypass {
    inner: Box<dyn Processor>,
    state: BypassState,
    enabled: bool,
}

impl std::fmt::Debug for Bypass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bypass")
            .field("latency", &self.latency_samples())
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl Bypass {
    /// Wraps `inner`, initially enabled (non-RT; allocates the delay).
    #[must_use]
    pub fn new(inner: Box<dyn Processor>) -> Self {
        let state = BypassState::new(inner.latency_samples());
        Self {
            inner,
            state,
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
        if latency == self.latency_samples() {
            self.state.reset();
        } else {
            self.state = BypassState::new(latency);
        }
    }

    fn reset(&mut self) {
        self.inner.reset();
        self.state.reset();
    }

    fn latency_samples(&self) -> u32 {
        self.state.dry.latency()
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, params: &ParamBlock) {
        let n = frames.min(left.len()).min(right.len());
        self.state
            .process(self.enabled, &mut left[..n], &mut right[..n], |l, r| {
                self.inner.process(l, r, n, params);
            });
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
