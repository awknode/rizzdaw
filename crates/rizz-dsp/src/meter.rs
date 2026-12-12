//! Metering helpers (R-DSP-06).
//!
//! - [`PeakMeter`]: sample peak with instant attack. It holds the maximum
//!   since the last [`PeakMeter::take`]. The 20 dB/s decay is applied in the
//!   UI by [`decay_peak_db`].
//! - [`RmsMeter`]: RMS over a moving window (300 ms for track and master
//!   meters, [`RMS_WINDOW_MS`]).
//! - [`ClipLatch`]: set when any `|sample| >= 1.0` and held until cleared.
//! - [`StereoMeter`]: all three for a stereo bus, producing the values of a
//!   `MeterFrame`.
//!
//! The `process` methods are allocation-free. Constructors allocate.

/// RMS window for track and master meters (R-DSP-06).
pub const RMS_WINDOW_MS: f32 = 300.0;
/// Peak meter decay rate applied in the UI (R-DSP-06), in dB per second.
pub const PEAK_DECAY_DB_PER_S: f32 = 20.0;

/// UI-side peak decay (R-DSP-06): the displayed peak falls at 20 dB/s and
/// jumps up instantly to a higher new reading.
#[must_use]
pub fn decay_peak_db(displayed_db: f32, new_peak_db: f32, elapsed_s: f32) -> f32 {
    let decayed = displayed_db - PEAK_DECAY_DB_PER_S * elapsed_s.max(0.0);
    if new_peak_db.is_nan() {
        decayed
    } else {
        decayed.max(new_peak_db)
    }
}

/// Sample-peak meter with instant attack (R-DSP-06).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PeakMeter {
    peak: f32,
}

impl PeakMeter {
    /// Feeds samples. Non-finite samples are ignored.
    #[inline]
    pub fn process(&mut self, samples: &[f32]) {
        for &s in samples {
            let a = s.abs();
            if a > self.peak && a.is_finite() {
                self.peak = a;
            }
        }
    }

    /// The peak (linear) since the last `take`, without resetting.
    #[must_use]
    pub const fn peak(&self) -> f32 {
        self.peak
    }

    /// Returns the peak (linear) since the last call and resets it.
    pub fn take(&mut self) -> f32 {
        std::mem::take(&mut self.peak)
    }
}

/// Moving-window RMS meter (R-DSP-06).
#[derive(Debug, Clone, PartialEq)]
pub struct RmsMeter {
    buf: Box<[f32]>,
    pos: usize,
    sum: f64,
}

impl RmsMeter {
    /// A meter with a window of `window_ms` at `sample_rate` (allocates).
    #[must_use]
    pub fn new(window_ms: f32, sample_rate: u32) -> Self {
        let len = (f64::from(window_ms) * f64::from(sample_rate) / 1000.0)
            .round()
            .max(1.0) as usize;
        Self {
            buf: vec![0.0; len].into_boxed_slice(),
            pos: 0,
            sum: 0.0,
        }
    }

    /// The standard 300 ms track/master meter.
    #[must_use]
    pub fn standard(sample_rate: u32) -> Self {
        Self::new(RMS_WINDOW_MS, sample_rate)
    }

    /// Window length in samples.
    #[must_use]
    pub fn window_len(&self) -> usize {
        self.buf.len()
    }

    /// Feeds samples. Non-finite samples count as 0.
    #[inline]
    pub fn process(&mut self, samples: &[f32]) {
        let len = self.buf.len();
        for &s in samples {
            let sq = if s.is_finite() { s * s } else { 0.0 };
            let old = self.buf[self.pos];
            self.buf[self.pos] = sq;
            self.sum += f64::from(sq) - f64::from(old);
            self.pos += 1;
            if self.pos == len {
                self.pos = 0;
                // Exact recompute once per window cancels rounding drift.
                self.sum = self.buf.iter().map(|&v| f64::from(v)).sum();
            }
        }
    }

    /// The current RMS (linear) over the window.
    #[must_use]
    pub fn rms(&self) -> f32 {
        (self.sum.max(0.0) / self.buf.len() as f64).sqrt() as f32
    }

    /// Clears the window.
    pub fn reset(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
        self.sum = 0.0;
    }
}

/// Clip indicator (R-DSP-06): latched when any `|sample| >= 1.0`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClipLatch {
    clipped: bool,
}

impl ClipLatch {
    /// Feeds samples.
    #[inline]
    pub fn process(&mut self, samples: &[f32]) {
        if !self.clipped {
            self.clipped = samples.iter().any(|s| s.abs() >= 1.0);
        }
    }

    /// Whether clipping occurred since the last clear.
    #[must_use]
    pub const fn is_clipped(&self) -> bool {
        self.clipped
    }

    /// Clears the latch (the user clicked the indicator).
    pub fn clear(&mut self) {
        self.clipped = false;
    }
}

/// Peak, RMS, and clip metering for one stereo bus.
#[derive(Debug, Clone, PartialEq)]
pub struct StereoMeter {
    /// Left peak.
    pub peak_l: PeakMeter,
    /// Right peak.
    pub peak_r: PeakMeter,
    /// Left RMS.
    pub rms_l: RmsMeter,
    /// Right RMS.
    pub rms_r: RmsMeter,
    /// Clip latch (either channel).
    pub clip: ClipLatch,
}

impl StereoMeter {
    /// A standard (300 ms RMS) stereo meter (allocates).
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        Self {
            peak_l: PeakMeter::default(),
            peak_r: PeakMeter::default(),
            rms_l: RmsMeter::standard(sample_rate),
            rms_r: RmsMeter::standard(sample_rate),
            clip: ClipLatch::default(),
        }
    }

    /// Feeds one block of planar stereo audio (RT-safe).
    pub fn process(&mut self, left: &[f32], right: &[f32]) {
        self.peak_l.process(left);
        self.peak_r.process(right);
        self.rms_l.process(left);
        self.rms_r.process(right);
        self.clip.process(left);
        self.clip.process(right);
    }

    /// Takes a reading `(peak_l, peak_r, rms_l, rms_r)` in linear units,
    /// matching the fields of `rizz_core::engine_api::MeterFrame`. Resets
    /// the peaks.
    pub fn take_reading(&mut self) -> (f32, f32, f32, f32) {
        (
            self.peak_l.take(),
            self.peak_r.take(),
            self.rms_l.rms(),
            self.rms_r.rms(),
        )
    }
}
