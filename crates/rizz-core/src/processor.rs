//! Built-in DSP processor contract and the fast parameter path
//! (SPEC §2.1 "Fast parameter path", R-RT-01, R-DSP).
//!
//! - [`Processor`] is implemented by every built-in device in `rizz-dsp`
//!   (T-10) and driven by `rizz-engine` (T-13).
//! - [`ParamBlock`] is a fixed array of atomic `f32` slots shared as
//!   `Arc<ParamBlock>` between the UI thread (writer) and the audio thread
//!   (reader). Slot `i` corresponds to `Processor::params()[i]`. Moving a knob
//!   writes a slot; it never triggers a plan recompile.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::document::ParamValues;
use crate::params::ParamDesc;

/// An `f32` stored in an [`AtomicU32`] by bit-casting. Lock-free and
/// wait-free on all supported targets.
#[derive(Debug, Default)]
pub struct AtomicF32(AtomicU32);

impl AtomicF32 {
    /// Creates a new atomic with the given value.
    #[must_use]
    pub fn new(value: f32) -> Self {
        Self(AtomicU32::new(value.to_bits()))
    }

    /// Loads the value.
    #[inline]
    pub fn load(&self, order: Ordering) -> f32 {
        f32::from_bits(self.0.load(order))
    }

    /// Stores a value.
    #[inline]
    pub fn store(&self, value: f32, order: Ordering) {
        self.0.store(value.to_bits(), order);
    }
}

/// Shared atomic parameter slots for one device instance (SPEC §2.1).
///
/// - Writers (UI thread) call [`ParamBlock::set`]; readers (audio thread) call
///   [`ParamBlock::get`] once per block and smooth towards the value over the
///   descriptor's `smoothing_ms`.
/// - All operations are wait-free, allocation-free and use `Relaxed`
///   ordering: each slot is an independent value and no other memory is
///   published through it.
/// - The block is allocated once (non-RT) and never resized. Out-of-range
///   indices are a programming error: `get` returns `0.0` and `set` is ignored
///   (with a debug assertion) so the audio thread can never panic here.
#[derive(Debug)]
pub struct ParamBlock {
    slots: Box<[AtomicF32]>,
}

impl ParamBlock {
    /// A block of `len` slots, all `0.0`.
    #[must_use]
    pub fn new(len: usize) -> Self {
        Self {
            slots: (0..len).map(|_| AtomicF32::new(0.0)).collect(),
        }
    }

    /// A block initialised to each descriptor's default.
    #[must_use]
    pub fn from_descs(descs: &[ParamDesc]) -> Self {
        Self {
            slots: descs.iter().map(|d| AtomicF32::new(d.default)).collect(),
        }
    }

    /// A block initialised from persisted values (by key), falling back to
    /// defaults; values are clamped to each descriptor's range.
    #[must_use]
    pub fn from_values(descs: &[ParamDesc], values: &ParamValues) -> Self {
        Self {
            slots: descs
                .iter()
                .map(|d| AtomicF32::new(values.get(d.key).map_or(d.default, |v| d.clamp(v))))
                .collect(),
        }
    }

    /// Number of slots.
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Whether the block has no slots.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Reads slot `index` (RT-safe). Returns `0.0` if out of range.
    #[inline]
    #[must_use]
    pub fn get(&self, index: usize) -> f32 {
        debug_assert!(index < self.slots.len(), "ParamBlock index out of range");
        self.slots
            .get(index)
            .map_or(0.0, |s| s.load(Ordering::Relaxed))
    }

    /// Reads slot `index`, or `None` if out of range.
    #[inline]
    #[must_use]
    pub fn try_get(&self, index: usize) -> Option<f32> {
        self.slots.get(index).map(|s| s.load(Ordering::Relaxed))
    }

    /// Writes slot `index` (RT-safe). Non-finite values and out-of-range
    /// indices are ignored. Callers clamp to the descriptor range first
    /// (see [`ParamDesc::clamp`]).
    #[inline]
    pub fn set(&self, index: usize, value: f32) {
        debug_assert!(index < self.slots.len(), "ParamBlock index out of range");
        if !value.is_finite() {
            return;
        }
        if let Some(s) = self.slots.get(index) {
            s.store(value, Ordering::Relaxed);
        }
    }

    /// Snapshot of all slots as persisted values keyed by descriptor key
    /// (non-RT; allocates). `descs` must be the table this block was built from.
    #[must_use]
    pub fn to_values(&self, descs: &[ParamDesc]) -> ParamValues {
        descs
            .iter()
            .enumerate()
            .map(|(i, d)| (d.key.to_owned(), self.get(i)))
            .collect()
    }
}

/// A built-in DSP device (SPEC §2.1, R-RT-01, R-DSP).
///
/// # Real-time rules (R-RT-01)
///
/// [`Processor::process`] and [`Processor::reset`] run on the audio thread:
/// no allocation or deallocation, no locks, no I/O, no logging, no panics.
/// [`Processor::set_sample_rate`] runs off the audio thread (during plan
/// compile/activation) and may allocate (e.g. delay lines sized for
/// `max_block`).
///
/// # State continuity (R-RT-02)
///
/// Instances carry DSP state (filter memories, envelopes). The engine moves an
/// instance into a new plan when its `DeviceId` is unchanged; implementations
/// must not reset state on their own except in `reset`/`set_sample_rate`.
pub trait Processor: Send {
    /// The device's parameter table. Slot `i` of the [`ParamBlock`] passed to
    /// `process` corresponds to `params()[i]`.
    fn params(&self) -> &'static [ParamDesc];

    /// Prepares for a sample rate and maximum block size (non-RT; may allocate).
    /// Implies a reset.
    fn set_sample_rate(&mut self, sample_rate: u32, max_block: usize);

    /// Clears all DSP state (filter memories, envelopes, smoothers) without
    /// allocating (RT-safe).
    fn reset(&mut self);

    /// Processing latency in samples, reported for delay compensation (R-ENG-05).
    fn latency_samples(&self) -> u32 {
        0
    }

    /// Processes `frames` frames of planar stereo audio in place (RT-safe).
    ///
    /// `left.len()` and `right.len()` are both `>= frames` and
    /// `frames <= max_block`. Parameter targets are read from `params` (once
    /// per block or per sub-block) and smoothed internally.
    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, params: &ParamBlock);

    /// As [`Self::process`], with an optional, latency-aligned stereo detector
    /// input (CR-015). Both key slices cover `frames`; they are borrowed for
    /// this call only. Non-keyable processors never mix or inspect this input.
    fn process_with_key(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
        params: &ParamBlock,
        _key: Option<(&[f32], &[f32])>,
    ) {
        self.process(left, right, frames, params);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::{ParamScale, ParamUnit};
    use std::sync::Arc;

    const DESCS: &[ParamDesc] = &[
        ParamDesc {
            key: "gain_db",
            name: "Gain",
            unit: ParamUnit::Db,
            min: -60.0,
            max: 6.0,
            default: 0.0,
            scale: ParamScale::Db,
            smoothing_ms: 20.0,
            choices: &[],
        },
        ParamDesc {
            key: "pan",
            name: "Pan",
            unit: ParamUnit::Pan,
            min: -1.0,
            max: 1.0,
            default: 0.0,
            scale: ParamScale::Linear,
            smoothing_ms: 20.0,
            choices: &[],
        },
    ];

    #[test]
    fn atomic_round_trip_exact_bits() {
        let b = ParamBlock::new(3);
        for v in [0.0f32, -0.0, 1.5, -123.456, f32::MIN_POSITIVE, f32::MAX] {
            b.set(1, v);
            assert_eq!(b.get(1).to_bits(), v.to_bits());
        }
        b.set(1, f32::NAN);
        assert_eq!(b.get(1), f32::MAX, "non-finite writes are ignored");
        assert_eq!(b.try_get(3), None);
    }

    #[test]
    fn shared_between_threads() {
        let block = Arc::new(ParamBlock::from_descs(DESCS));
        assert_eq!(block.get(0), 0.0);
        let writer = Arc::clone(&block);
        std::thread::spawn(move || {
            for i in 0..1000 {
                writer.set(1, i as f32 / 1000.0);
            }
            writer.set(0, -6.0);
        })
        .join()
        .unwrap();
        assert_eq!(block.get(0), -6.0);
        assert_eq!(block.get(1), 0.999);
    }

    #[test]
    fn values_round_trip() {
        let pv = ParamValues::new().with("pan", 0.25).with("gain_db", 100.0);
        let b = ParamBlock::from_values(DESCS, &pv);
        assert_eq!(b.get(0), 6.0, "clamped");
        assert_eq!(b.get(1), 0.25);
        let back = b.to_values(DESCS);
        assert_eq!(back.get("pan"), Some(0.25));
        assert_eq!(back.get("gain_db"), Some(6.0));
    }

    struct Gain;
    impl Processor for Gain {
        fn params(&self) -> &'static [ParamDesc] {
            DESCS
        }
        fn set_sample_rate(&mut self, _: u32, _: usize) {}
        fn reset(&mut self) {}
        fn process(&mut self, l: &mut [f32], r: &mut [f32], frames: usize, p: &ParamBlock) {
            let g = 10f32.powf(p.get(0) / 20.0);
            for s in l[..frames].iter_mut().chain(r[..frames].iter_mut()) {
                *s *= g;
            }
        }
    }

    #[test]
    fn processor_trait_is_object_safe_and_usable() {
        let mut p: Box<dyn Processor> = Box::new(Gain);
        let block = ParamBlock::from_descs(p.params());
        block.set(0, -20.0);
        let (mut l, mut r) = ([1.0f32; 4], [1.0f32; 4]);
        p.process(&mut l, &mut r, 4, &block);
        assert!((l[0] - 0.1).abs() < 1e-6 && (r[3] - 0.1).abs() < 1e-6);
        assert_eq!(p.latency_samples(), 0);
    }

    #[test]
    fn default_key_dispatch_preserves_the_main_signal_and_frame_bound() {
        let mut p: Box<dyn Processor> = Box::new(Gain);
        let block = ParamBlock::from_descs(p.params());
        block.set(0, -20.0);
        let input = ([1.0, -0.0, 0.25], [-0.25, 0.5, -1.0]);
        let (mut expected_l, mut expected_r) = input;
        p.process(&mut expected_l, &mut expected_r, 2, &block);
        let key = [1.0, -1.0];
        for detector in [None, Some((&key[..], &key[..]))] {
            let (mut l, mut r) = input;
            p.process_with_key(&mut l, &mut r, 2, &block, detector);
            assert_eq!(l.map(f32::to_bits), expected_l.map(f32::to_bits));
            assert_eq!(r.map(f32::to_bits), expected_r.map(f32::to_bits));
            assert_eq!((l[2], r[2]), (0.25, -1.0));
        }
    }
}
