//! Small real-time building blocks: smoothers, delay lines, pan law, meters.
//!
//! Everything here is allocation-free after construction (R-RT-01).

use std::f64::consts::FRAC_PI_4;

use rizz_core::TempoBpm;

/// Linear ramp smoother (R-DSP-05). The ramp restarts whenever the target
/// changes; the per-sample evolution does not depend on block boundaries
/// (R-ENG-06).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LinearSmoother {
    current: f32,
    target: f32,
    start: f32,
    remaining: u32,
    ramp_len: u32,
}

impl LinearSmoother {
    /// A smoother resting at `value`, ramping over `ramp_len` samples.
    pub(crate) fn new(value: f32, ramp_len: u32) -> Self {
        Self {
            current: value,
            target: value,
            start: value,
            remaining: 0,
            ramp_len,
        }
    }

    /// Ramp length in samples for `ms` at `sample_rate`.
    pub(crate) fn ramp_samples(ms: f32, sample_rate: u32) -> u32 {
        let n = (f64::from(ms) * 1e-3 * f64::from(sample_rate)).round();
        if n.is_finite() && n > 0.0 {
            n as u32
        } else {
            0
        }
    }

    /// Sets a new target; restarts the ramp from the current value.
    pub(crate) fn set_target(&mut self, target: f32) {
        if target == self.target {
            return;
        }
        self.target = target;
        if self.ramp_len == 0 {
            self.current = target;
            self.remaining = 0;
        } else {
            self.remaining = self.ramp_len;
            self.start = self.current;
        }
    }

    /// Whether a ramp is in progress.
    pub(crate) fn is_ramping(&self) -> bool {
        self.remaining > 0
    }

    /// Current value.
    pub(crate) fn value(&self) -> f32 {
        self.current
    }

    /// Advances one sample and returns the new value.
    #[inline]
    pub(crate) fn next_value(&mut self) -> f32 {
        if self.remaining > 0 {
            self.remaining -= 1;
            if self.remaining == 0 {
                self.current = self.target;
            } else {
                let k = f64::from(self.ramp_len - self.remaining) / f64::from(self.ramp_len);
                self.current = (f64::from(self.start)
                    + (f64::from(self.target) - f64::from(self.start)) * k)
                    as f32;
            }
        }
        self.current
    }

    /// Takes over the running state (value, target, ramp) of `other`,
    /// including its ramp length.
    pub(crate) fn continue_from(&mut self, other: &Self) {
        *self = *other;
    }
}

/// Fixed delay of `len` samples (preallocated ring; `len == 0` is a no-op).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DelayLine {
    buf: Box<[f32]>,
    pos: usize,
    priming: bool,
}

impl DelayLine {
    /// A delay line of `len` samples, filled with silence (non-RT).
    pub(crate) fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len].into_boxed_slice(),
            pos: 0,
            priming: false,
        }
    }

    /// Delays `x` in place.
    #[inline]
    pub(crate) fn process(&mut self, x: &mut [f32]) {
        let n = self.buf.len();
        if n == 0 {
            return;
        }
        // After a discontinuity, invalidate history in constant time. Write
        // over the old contents before resuming normal ring reads.
        let mut samples = x;
        if self.priming {
            let count = samples.len().min(n - self.pos);
            let (fill, rest) = samples.split_at_mut(count);
            self.buf[self.pos..self.pos + count].copy_from_slice(fill);
            fill.fill(0.0);
            self.pos += count;
            if self.pos < n {
                return;
            }
            self.priming = false;
            self.pos = 0;
            samples = rest;
        }
        for s in samples {
            std::mem::swap(&mut self.buf[self.pos], s);
            self.pos += 1;
            if self.pos == n {
                self.pos = 0;
            }
        }
    }

    /// Swaps contents with `other` if both have the same length (state
    /// carry-over without allocation).
    pub(crate) fn swap_if_same_len(&mut self, other: &mut Self) {
        if self.buf.len() == other.buf.len() {
            std::mem::swap(self, other);
        }
    }
}

// Full pages form the recent ring. Its evictions feed a separate short ring
// for the oldest frames. Thus a wrap never shifts the full pages relative to
// one another, even when the exact history length isn't a multiple of PAGE.
const PAGE: usize = 1024;

struct History<T> {
    pages: Box<[Box<[T]>]>,
    len: usize,
    main_len: usize,
    next: usize,
    older_next: usize,
    valid: usize,
}

impl<T: Copy> History<T> {
    fn new(len: usize, init: T) -> Self {
        Self {
            pages: (0..len)
                .step_by(PAGE)
                .map(|i| vec![init; (len - i).min(PAGE)].into_boxed_slice())
                .collect(),
            len,
            // Keep short histories entirely in the first page.
            main_len: if len <= PAGE { len } else { len - len % PAGE },
            next: 0,
            older_next: 0,
            valid: 0,
        }
    }

    // Age is in 1..=len, hence at most one wrap in the selected ring.
    fn index(&self, age: usize) -> usize {
        if age > self.main_len {
            let older = age - self.main_len;
            if older > self.older_next {
                self.len - (older - self.older_next)
            } else {
                self.main_len + (self.older_next - older)
            }
        } else if age > self.next {
            self.main_len - (age - self.next)
        } else {
            self.next - age
        }
    }

    fn recent(&self, age: usize) -> &T {
        let i = self.index(age);
        &self.pages[i / PAGE][i % PAGE]
    }

    fn push(&mut self, value: T) {
        let evicted = std::mem::replace(&mut self.pages[self.next / PAGE][self.next % PAGE], value);
        if self.len > self.main_len && self.valid >= self.main_len {
            self.pages[self.main_len / PAGE][self.older_next] = evicted;
            self.older_next += 1;
            if self.older_next == self.len - self.main_len {
                self.older_next = 0;
            }
        }
        self.next += 1;
        if self.next == self.main_len {
            self.next = 0;
        }
        self.valid = self.len.min(self.valid + 1);
    }

    fn carry(&mut self, old: &mut Self) {
        if self.len == old.len {
            std::mem::swap(self, old);
            return;
        }
        let keep = self.len.min(old.valid);
        if keep <= PAGE {
            // Also handles either side being empty or only partly primed.
            for age in (1..=keep).rev() {
                self.push(*old.recent(age));
            }
            return;
        }
        // Align the write cursors *within* a page. Walking back by age now
        // hits both main rings' page boundaries at the same time, including
        // across wraps. Neither ring's short page can change owners here.
        self.next = old.next % PAGE;
        self.older_next = 0;
        self.valid = keep;
        let shared = keep.min(self.main_len).min(old.main_len);
        let mut moved = self.next;
        while moved + PAGE <= shared {
            moved += PAGE;
            let dst = self.index(moved) / PAGE;
            let src = old.index(moved) / PAGE;
            std::mem::swap(&mut self.pages[dst], &mut old.pages[src]);
        }
        // At most two incomplete main pages and one short page remain.
        // The 64 MiB plan limit bounds full-page swaps to 8192 in aggregate.
        for age in (1..=self.next).chain(moved + 1..=keep) {
            let i = self.index(age);
            self.pages[i / PAGE][i % PAGE] = *old.recent(age);
        }
    }
}

/// Shared transport history, tapped at each node's compensated departure.
/// Store actual positions: subtracting latency from a playhead cannot recover
/// loop wraps, especially if the loop changes with audio still in flight.
pub(crate) struct PositionHistory {
    frames: History<i64>,
    // Sample rate is fixed for the engine. BPM is the remaining provenance
    // needed to reconstruct each frame's exact ConstantTempoMap, even across
    // several plan swaps within one delay.
    tempos: History<TempoBpm>,
    unstamped: TempoBpm,
}

impl PositionHistory {
    #[cfg(test)]
    pub(crate) fn new(len: usize) -> Self {
        Self::for_plan(len, true)
    }

    /// Exact payload in stereo f32 frames: one i64 per position, plus one
    /// f64 tempo only for transport-aware plans. No padding at either end.
    pub(crate) fn storage_frames(len: usize, timed: bool) -> u64 {
        len as u64 * if timed { 2 } else { 1 }
    }

    pub(crate) fn for_plan(len: usize, timed: bool) -> Self {
        let frames = History::new(len, -1);
        let tempos = History::new(if timed { len } else { 0 }, TempoBpm::DEFAULT);
        debug_assert_eq!(
            Self::storage_frames(len, timed),
            (frames.pages.iter().map(|p| p.len()).sum::<usize>()
                + tempos.pages.iter().map(|p| p.len()).sum::<usize>()) as u64
        );
        Self {
            frames,
            tempos,
            unstamped: TempoBpm::DEFAULT,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.frames.valid = 0;
        self.tempos.valid = 0;
    }

    pub(crate) fn carry(&mut self, old: &mut Self, old_tempo: TempoBpm) {
        if self.tempos.len == 0 && old.tempos.len == 0 && self.frames.len != old.frames.len {
            // Preserve the legacy (untimed) reset on incompatible lengths.
            return;
        }
        self.frames.carry(&mut old.frames);
        // Adding the first timed insert can acquire previously unstamped
        // history. Its predecessor's map is the last known clock for it.
        self.unstamped = if old.tempos.len == 0 {
            old_tempo
        } else {
            old.unstamped
        };
        self.tempos.carry(&mut old.tempos);
    }

    /// Unprimed samples have no automation. Follow the retained suffix with
    /// the start of this block; never traverse more than one block.
    pub(crate) fn delayed<'a>(
        &'a self,
        delay: usize,
        block: &'a [i64],
    ) -> impl Iterator<Item = &'a i64> {
        let ready = delay.min(self.frames.valid);
        std::iter::repeat_n(&-1, delay - ready)
            .chain((1..=ready).rev().map(|age| self.frames.recent(age)))
            .chain(block)
            .take(block.len())
    }

    pub(crate) fn clocked<'a>(
        &'a self,
        delay: usize,
        block: &'a [i64],
        current: TempoBpm,
    ) -> impl Iterator<Item = (i64, TempoBpm)> + 'a {
        self.delayed(delay, block).enumerate().map(move |(i, &at)| {
            let age = delay.saturating_sub(i);
            let tempo = if age == 0 {
                current
            } else if age <= self.tempos.valid {
                *self.tempos.recent(age)
            } else {
                self.unstamped
            };
            (at, tempo)
        })
    }

    pub(crate) fn record(&mut self, block: &[i64], tempo: TempoBpm) {
        for &at in &block[block.len().saturating_sub(self.frames.len)..] {
            self.frames.push(at);
            if self.tempos.len != 0 {
                self.tempos.push(tempo);
            }
        }
    }
}

/// Stereo delay line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StereoDelay {
    pub(crate) l: DelayLine,
    pub(crate) r: DelayLine,
}

impl StereoDelay {
    pub(crate) fn same_len(&self, other: &Self) -> bool {
        self.l.buf.len() == other.l.buf.len()
    }

    pub(crate) fn reset(&mut self) {
        for line in [&mut self.l, &mut self.r] {
            line.pos = 0;
            line.priming = !line.buf.is_empty();
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.l.buf.is_empty()
    }

    pub(crate) fn new(len: usize) -> Self {
        Self {
            l: DelayLine::new(len),
            r: DelayLine::new(len),
        }
    }
    pub(crate) fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.l.process(l);
        self.r.process(r);
    }
    pub(crate) fn swap_if_same_len(&mut self, other: &mut Self) {
        self.l.swap_if_same_len(&mut other.l);
        self.r.swap_if_same_len(&mut other.r);
    }
}

/// Constant-power pan gains `(gL, gR)` for `p ∈ [-1, 1]` (R-ENG-03):
/// `gL = cos((p+1)·π/4)`, `gR = sin((p+1)·π/4)`; centre gives 0.7071 each.
#[must_use]
pub fn pan_gains(p: f32) -> (f32, f32) {
    let p = if p.is_finite() {
        p.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let a = (f64::from(p) + 1.0) * FRAC_PI_4;
    (a.cos() as f32, a.sin() as f32)
}

/// Per-target meter accumulator (R-DSP-06): sample peak since the last
/// emitted frame and RMS over a sliding 300 ms window.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MeterAcc {
    sq_l: Box<[f32]>,
    sq_r: Box<[f32]>,
    pos: usize,
    sum_l: f64,
    sum_r: f64,
    peak_l: f32,
    peak_r: f32,
    since_emit: u32,
    interval: u32,
}

/// Result of one meter interval: `(peak_l, peak_r, rms_l, rms_r)`.
pub(crate) type MeterReading = (f32, f32, f32, f32);

impl MeterAcc {
    /// RMS window 300 ms; emits every `sample_rate / 60` samples (≥ 30 Hz).
    pub(crate) fn new(sample_rate: u32) -> Self {
        let win = ((f64::from(sample_rate) * 0.3).round() as usize).max(1);
        Self {
            sq_l: vec![0.0; win].into_boxed_slice(),
            sq_r: vec![0.0; win].into_boxed_slice(),
            pos: 0,
            sum_l: 0.0,
            sum_r: 0.0,
            peak_l: 0.0,
            peak_r: 0.0,
            since_emit: 0,
            interval: sample_rate.div_ceil(60).max(1),
        }
    }

    /// Feeds one stereo sample. Returns a reading when an interval completes.
    #[inline]
    pub(crate) fn push(&mut self, l: f32, r: f32) -> Option<MeterReading> {
        self.peak_l = self.peak_l.max(l.abs());
        self.peak_r = self.peak_r.max(r.abs());
        let (ql, qr) = (l * l, r * r);
        self.sum_l += f64::from(ql) - f64::from(self.sq_l[self.pos]);
        self.sum_r += f64::from(qr) - f64::from(self.sq_r[self.pos]);
        self.sq_l[self.pos] = ql;
        self.sq_r[self.pos] = qr;
        self.pos += 1;
        if self.pos == self.sq_l.len() {
            self.pos = 0;
            // Re-sum once per window to cancel floating-point drift.
            self.sum_l = self.sq_l.iter().map(|&v| f64::from(v)).sum();
            self.sum_r = self.sq_r.iter().map(|&v| f64::from(v)).sum();
        }
        self.since_emit += 1;
        if self.since_emit < self.interval {
            return None;
        }
        self.since_emit = 0;
        let n = self.sq_l.len() as f64;
        let reading = (
            self.peak_l,
            self.peak_r,
            (self.sum_l.max(0.0) / n).sqrt() as f32,
            (self.sum_r.max(0.0) / n).sqrt() as f32,
        );
        self.peak_l = 0.0;
        self.peak_r = 0.0;
        Some(reading)
    }

    /// Swaps state with `other` if both use the same window (carry-over).
    pub(crate) fn swap_if_compatible(&mut self, other: &mut Self) {
        if self.sq_l.len() == other.sq_l.len() && self.interval == other.interval {
            std::mem::swap(self, other);
        }
    }
}

/// Callback load statistics (R-RT-04): EMA with a 1 s time constant and the
/// maximum over the last 2 s (9 buckets of 250 ms, so the window covers
/// between 2.0 and 2.25 s).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LoadMeter {
    avg: f64,
    buckets: [f32; 9],
    bucket: usize,
    bucket_elapsed: f64,
}

impl LoadMeter {
    const BUCKET_S: f64 = 0.25;

    pub(crate) fn new() -> Self {
        Self {
            avg: 0.0,
            buckets: [0.0; 9],
            bucket: 0,
            bucket_elapsed: 0.0,
        }
    }

    /// Records one callback of `block_s` seconds of audio at `load_pct`.
    /// Returns `(avg, max_recent)`.
    pub(crate) fn record(&mut self, load_pct: f64, block_s: f64) -> (f32, f32) {
        let alpha = 1.0 - (-block_s).exp();
        self.avg += alpha * (load_pct - self.avg);
        if self.bucket_elapsed >= Self::BUCKET_S {
            self.bucket = (self.bucket + 1) % self.buckets.len();
            self.buckets[self.bucket] = 0.0;
            self.bucket_elapsed = 0.0;
        }
        let b = &mut self.buckets[self.bucket];
        *b = b.max(load_pct as f32);
        self.bucket_elapsed += block_s;
        let max = self.buckets.iter().fold(0.0f32, |m, &v| m.max(v));
        (self.avg as f32, max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_law_examples() {
        let (l, r) = pan_gains(0.0);
        // Spec value 0.7071 (= 1/sqrt 2 within 1e-4).
        let c = std::f32::consts::FRAC_1_SQRT_2;
        assert!((l - c).abs() < 1e-4 && (r - c).abs() < 1e-4);
        let (l, r) = pan_gains(-1.0);
        assert!((l - 1.0).abs() < 1e-6 && r.abs() < 1e-6);
        let (l, r) = pan_gains(1.0);
        assert!(l.abs() < 1e-6 && (r - 1.0).abs() < 1e-6);
    }

    #[test]
    fn smoother_ramps_linearly_and_lands() {
        let mut s = LinearSmoother::new(0.0, 4);
        s.set_target(1.0);
        let v: Vec<f32> = (0..6).map(|_| s.next_value()).collect();
        assert_eq!(v, vec![0.25, 0.5, 0.75, 1.0, 1.0, 1.0]);
        assert!(!s.is_ramping());
    }

    #[test]
    fn delay_line_delays() {
        let mut d = DelayLine::new(3);
        let mut x = [1.0, 2.0, 3.0, 4.0, 5.0];
        d.process(&mut x);
        assert_eq!(x, [0.0, 0.0, 0.0, 1.0, 2.0]);
    }

    /// R-DSP-06: a full-scale sine has an RMS of -3.01 dBFS.
    #[test]
    fn meter_rms_of_full_scale_sine() {
        let sr = 48_000;
        let mut m = MeterAcc::new(sr);
        let mut last = None;
        for n in 0..sr {
            let ph = 2.0 * std::f64::consts::PI * 1000.0 * f64::from(n) / f64::from(sr);
            let x = ph.sin() as f32;
            if let Some(r) = m.push(x, x) {
                last = Some(r);
            }
        }
        let (pl, _, rl, rr) = last.unwrap();
        let db = 20.0 * rl.log10();
        assert!((db + 3.01).abs() < 0.01, "{db}");
        assert!((rl - rr).abs() < 1e-7);
        assert!((pl - 1.0).abs() < 1e-3);
    }

    #[test]
    fn meter_emits_at_least_30_hz() {
        let mut m = MeterAcc::new(48_000);
        let n = (0..48_000).filter(|_| m.push(0.1, 0.1).is_some()).count();
        assert!(n >= 30, "{n}");
    }

    #[test]
    fn load_meter_ema_and_window() {
        let mut lm = LoadMeter::new();
        let mut out = (0.0, 0.0);
        for _ in 0..1000 {
            out = lm.record(50.0, 0.01);
        }
        assert!((out.0 - 50.0).abs() < 0.01 && out.1 == 50.0);
    }
}
