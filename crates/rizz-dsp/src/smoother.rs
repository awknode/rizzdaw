//! Parameter smoothing (R-DSP-05).

use crate::util::ramp_samples;

/// A per-sample linear ramp towards a target (R-DSP-05).
///
/// - The first [`Smoother::set_target`] after construction or
///   [`Smoother::reset`] jumps straight to the target, so a freshly created
///   device does not sweep in from zero.
/// - Each later *change* of target starts a new linear ramp from the current
///   value that lasts exactly `ramp_len` samples. Setting the same target
///   again (as happens when the engine re-reads a `ParamBlock` every block)
///   does not restart the ramp. Because of this, output depends only on the
///   sample-by-sample history and not on block size (R-ENG-06).
/// - Allocation-free and `Copy`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Smoother {
    current: f32,
    target: f32,
    /// Value at the start of the running ramp.
    start: f32,
    remaining: u32,
    ramp_len: u32,
    initialized: bool,
}

impl Smoother {
    /// A smoother with a ramp of `ramp_len` samples, starting at `value`.
    /// The first `set_target` still snaps.
    #[must_use]
    pub const fn new(value: f32, ramp_len: u32) -> Self {
        Self {
            current: value,
            target: value,
            start: value,
            remaining: 0,
            ramp_len,
            initialized: false,
        }
    }

    /// Sets the ramp length from a time in milliseconds at a sample rate.
    /// Call only between ramps (at configuration time).
    pub fn set_ramp_ms(&mut self, ms: f32, sample_rate: u32) {
        self.ramp_len = ramp_samples(ms, sample_rate);
    }

    /// The ramp length in samples.
    #[must_use]
    pub const fn ramp_len(&self) -> u32 {
        self.ramp_len
    }

    /// Sets a new target value (RT-safe).
    #[inline]
    pub fn set_target(&mut self, target: f32) {
        if !target.is_finite() {
            return;
        }
        if !self.initialized || self.ramp_len == 0 {
            self.initialized = true;
            self.snap(target);
        } else if target != self.target {
            self.target = target;
            self.start = self.current;
            self.remaining = self.ramp_len;
        }
    }

    /// Jumps to `value` immediately and stops any ramp.
    #[inline]
    pub fn snap(&mut self, value: f32) {
        self.current = value;
        self.target = value;
        self.start = value;
        self.remaining = 0;
    }

    /// Advances one sample and returns the new current value.
    #[inline]
    pub fn next_value(&mut self) -> f32 {
        if self.remaining > 0 {
            self.remaining -= 1;
            if self.remaining == 0 {
                self.current = self.target;
            } else {
                // Computed from the ramp start (not accumulated) so f32
                // rounding cannot drift and cause a jump at the ramp end.
                let n = f64::from(self.ramp_len);
                let k = n - f64::from(self.remaining);
                let (a, b) = (f64::from(self.start), f64::from(self.target));
                self.current = (a + (b - a) * (k / n)) as f32;
            }
        }
        self.current
    }

    /// The current value, without advancing.
    #[must_use]
    pub const fn current(&self) -> f32 {
        self.current
    }

    /// The target value.
    #[must_use]
    pub const fn target(&self) -> f32 {
        self.target
    }

    /// Whether a ramp is in progress.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.remaining > 0
    }

    /// Forgets the state, so the next `set_target` snaps (RT-safe).
    pub fn reset(&mut self) {
        self.initialized = false;
        self.remaining = 0;
    }
}

/// A linear ramp in the natural-log domain, used for frequency parameters
/// (R-DSP-05: "frequency, which is smoothed in the log domain").
/// Values must be positive; non-positive targets are ignored.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogSmoother {
    inner: Smoother,
    current: f32,
}

impl LogSmoother {
    /// A log-domain smoother starting at `value` (> 0).
    #[must_use]
    pub fn new(value: f32, ramp_len: u32) -> Self {
        Self {
            inner: Smoother::new(value.ln(), ramp_len),
            current: value,
        }
    }

    /// See [`Smoother::set_ramp_ms`].
    pub fn set_ramp_ms(&mut self, ms: f32, sample_rate: u32) {
        self.inner.set_ramp_ms(ms, sample_rate);
    }

    /// Sets a new (positive) target.
    #[inline]
    pub fn set_target(&mut self, target: f32) {
        if target > 0.0 && target.is_finite() {
            self.inner.set_target(target.ln());
            if !self.inner.is_active() {
                // Snapped (or unchanged): keep `current` in sync.
                self.current = self.inner.current().exp();
            }
        }
    }

    /// Advances one sample and returns the new value.
    #[inline]
    pub fn next_value(&mut self) -> f32 {
        if self.inner.is_active() {
            self.current = self.inner.next_value().exp();
        }
        self.current
    }

    /// Current value.
    #[must_use]
    pub const fn current(&self) -> f32 {
        self.current
    }

    /// Whether a ramp is in progress.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.inner.is_active()
    }

    /// See [`Smoother::reset`].
    pub fn reset(&mut self) {
        self.inner.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_target_snaps_then_ramps_linearly() {
        let mut s = Smoother::new(0.0, 4);
        s.set_target(1.0);
        assert_eq!(s.next_value(), 1.0);
        s.set_target(2.0);
        let v: Vec<f32> = (0..6).map(|_| s.next_value()).collect();
        assert_eq!(v, vec![1.25, 1.5, 1.75, 2.0, 2.0, 2.0]);
        assert!(!s.is_active());
    }

    #[test]
    fn same_target_does_not_restart_ramp() {
        let mut s = Smoother::new(0.0, 4);
        s.set_target(0.0);
        s.set_target(1.0);
        s.next_value();
        s.set_target(1.0);
        assert_eq!(s.next_value(), 0.5);
    }

    #[test]
    fn log_smoother_midpoint_is_geometric() {
        let mut s = LogSmoother::new(100.0, 2);
        s.set_target(100.0);
        s.set_target(10_000.0);
        assert!((s.next_value() - 1000.0).abs() < 0.1);
        assert!((s.next_value() - 10_000.0).abs() < 0.5);
        s.reset();
        s.set_target(50.0);
        assert!((s.current() - 50.0).abs() < 1e-3);
    }
}
