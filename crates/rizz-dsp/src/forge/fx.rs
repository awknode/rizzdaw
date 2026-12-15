//! V7: Forge's post-voice serial insert chain (up to four slots).

use std::fmt;
use std::sync::Arc;

use rizz_core::document::{BuiltinKind, ParamValues};
use rizz_core::params::ParamDesc;
use rizz_core::processor::{ParamBlock, Processor};

use crate::{Bypass, builtin_params, create_builtin};

/// Number of serial post-voice insert slots.
pub const SLOTS: usize = 4;

/// Built-in processors available to Forge insert slots.
pub const SUPPORTED_KINDS: [BuiltinKind; 7] = [
    BuiltinKind::Distortion,
    BuiltinKind::Saturation,
    BuiltinKind::Chorus,
    BuiltinKind::Delay,
    BuiltinKind::Reverb,
    BuiltinKind::Equalizer,
    BuiltinKind::Compressor,
];

/// Whether `kind` is a supported Forge insert processor.
#[must_use]
pub const fn supports(kind: BuiltinKind) -> bool {
    matches!(
        kind,
        BuiltinKind::Distortion
            | BuiltinKind::Saturation
            | BuiltinKind::Chorus
            | BuiltinKind::Delay
            | BuiltinKind::Reverb
            | BuiltinKind::Equalizer
            | BuiltinKind::Compressor
    )
}

/// Descriptors for a supported slot kind, straight from the rizz-dsp registry.
#[must_use]
pub fn kind_params(kind: BuiltinKind) -> Option<&'static [ParamDesc]> {
    if supports(kind) {
        Some(builtin_params(kind))
    } else {
        None
    }
}

/// Stable registry key for `key` in one-based `slot` (`1..=4`).
#[must_use]
pub fn param_key(slot: usize, key: &str) -> Option<String> {
    if !(1..=SLOTS).contains(&slot) || key.is_empty() {
        return None;
    }
    Some(format!("fx.{slot}.{key}"))
}

/// One slot parameter with its qualified stable Forge key `fx.<slot>.<key>`.
#[derive(Clone, Debug, PartialEq)]
pub struct FxParam {
    pub key: String,
    pub desc: ParamDesc,
}

/// Descriptors for `kind` in `slot`, keyed under `fx.<slot>.<key>`.
#[must_use]
pub fn slot_descriptors(slot: usize, kind: BuiltinKind) -> Option<Vec<FxParam>> {
    let descs = kind_params(kind)?;
    let mut out = Vec::with_capacity(descs.len());
    for desc in descs {
        out.push(FxParam {
            key: param_key(slot, desc.key)?,
            desc: *desc,
        });
    }
    Some(out)
}

/// Errors from plan-time FX chain construction and state transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FxError {
    UnsupportedKind(BuiltinKind),
    ParamCount { expected: usize, actual: usize },
    SampleRateMismatch { current: u32, previous: u32 },
    MaxBlockMismatch { current: usize, previous: usize },
    TopologyMismatch,
}

impl fmt::Display for FxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedKind(kind) => write!(f, "unsupported Forge FX kind: {kind:?}"),
            Self::ParamCount { expected, actual } => {
                write!(f, "parameter block has {actual} slots, expected {expected}")
            }
            Self::SampleRateMismatch { current, previous } => {
                write!(
                    f,
                    "FX chain at {current} Hz cannot receive {previous} Hz state"
                )
            }
            Self::MaxBlockMismatch { current, previous } => {
                write!(
                    f,
                    "FX chain block capacity {current} cannot receive {previous}"
                )
            }
            Self::TopologyMismatch => write!(f, "FX chain slot topology differs from previous"),
        }
    }
}

impl std::error::Error for FxError {}

/// Plan-time description of one insert slot.
#[derive(Clone, Debug)]
pub struct FxSlot {
    pub kind: BuiltinKind,
    pub enabled: bool,
    pub params: Arc<ParamBlock>,
}

impl FxSlot {
    /// Build a slot with descriptor defaults.
    pub fn new(kind: BuiltinKind) -> Result<Self, FxError> {
        let descs = kind_params(kind).ok_or(FxError::UnsupportedKind(kind))?;
        Ok(Self {
            kind,
            enabled: true,
            params: Arc::new(ParamBlock::from_descs(descs)),
        })
    }

    /// Build a slot from plain parameter values keyed by processor key.
    pub fn with_values(kind: BuiltinKind, values: &ParamValues) -> Result<Self, FxError> {
        let descs = kind_params(kind).ok_or(FxError::UnsupportedKind(kind))?;
        Ok(Self {
            kind,
            enabled: true,
            params: Arc::new(ParamBlock::from_values(descs, values)),
        })
    }

    /// Build a slot around a preallocated shared parameter block.
    pub fn with_params(
        kind: BuiltinKind,
        enabled: bool,
        params: Arc<ParamBlock>,
    ) -> Result<Self, FxError> {
        let descs = kind_params(kind).ok_or(FxError::UnsupportedKind(kind))?;
        if params.len() != descs.len() {
            return Err(FxError::ParamCount {
                expected: descs.len(),
                actual: params.len(),
            });
        }
        Ok(Self {
            kind,
            enabled,
            params,
        })
    }
}

struct LiveSlot {
    kind: BuiltinKind,
    params: Arc<ParamBlock>,
    bypass: Bypass,
}

/// Internal serial chain of up to four processors.
pub struct FxChain {
    slots: [Option<LiveSlot>; SLOTS],
    sample_rate: u32,
    max_block: usize,
    invalid: [u64; SLOTS],
}

fn sanitize(left: &mut [f32], right: &mut [f32]) -> u64 {
    let mut invalid = 0_u64;
    for s in left.iter_mut().chain(right.iter_mut()) {
        if !s.is_finite() {
            *s = 0.0;
            invalid += 1;
        } else if s.is_subnormal() {
            *s = 0.0;
        }
    }
    invalid
}

impl FxChain {
    /// Builds all slots off the audio thread through the rizz-dsp factory.
    pub fn build(
        sample_rate: u32,
        max_block: usize,
        slots: [Option<FxSlot>; SLOTS],
    ) -> Result<Self, FxError> {
        let mut live: [Option<LiveSlot>; SLOTS] = std::array::from_fn(|_| None);
        for (i, slot) in slots.into_iter().enumerate() {
            let Some(slot) = slot else { continue };
            let descs = kind_params(slot.kind).ok_or(FxError::UnsupportedKind(slot.kind))?;
            if slot.params.len() != descs.len() {
                return Err(FxError::ParamCount {
                    expected: descs.len(),
                    actual: slot.params.len(),
                });
            }
            let processor =
                create_builtin(slot.kind).map_err(|_| FxError::UnsupportedKind(slot.kind))?;
            let mut bypass = Bypass::new(processor);
            bypass.set_sample_rate(sample_rate, max_block);
            bypass.set_enabled(slot.enabled);
            live[i] = Some(LiveSlot {
                kind: slot.kind,
                params: slot.params,
                bypass,
            });
        }
        Ok(Self {
            slots: live,
            sample_rate,
            max_block,
            invalid: [0; SLOTS],
        })
    }

    /// Processes matching stereo slices in slot order (RT-safe). Returns the
    /// non-finite samples replaced in each slot during this call and adds them
    /// to the per-chain counters. Subnormal outputs are flushed to zero.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize) -> [u64; SLOTS] {
        let mut counts = [0_u64; SLOTS];
        let n = frames.min(left.len()).min(right.len());
        if n == 0 {
            return counts;
        }
        let slots = &mut self.slots;
        let invalid = &mut self.invalid;
        for (i, slot) in slots.iter_mut().enumerate() {
            let Some(slot) = slot.as_mut() else {
                continue;
            };
            let enabled = slot.bypass.is_enabled();
            let params: &ParamBlock = &slot.params;
            slot.bypass
                .process(&mut left[..n], &mut right[..n], n, params);
            if enabled {
                let bad = sanitize(&mut left[..n], &mut right[..n]);
                counts[i] = bad;
                invalid[i] = invalid[i].saturating_add(bad);
            }
        }
        counts
    }

    /// Clears every slot's history and tails (RT-safe). Invalid-sample
    /// counters are retained for reporting.
    pub fn reset(&mut self) {
        for slot in self.slots.iter_mut().flatten() {
            slot.bypass.reset();
        }
    }

    /// Sample rate the processors were prepared at.
    #[must_use]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Maximum block frames the processors were prepared for.
    #[must_use]
    pub fn max_block(&self) -> usize {
        self.max_block
    }

    /// Cumulative non-finite samples replaced in every slot.
    #[must_use]
    pub fn invalid_counts(&self) -> [u64; SLOTS] {
        self.invalid
    }

    /// Cumulative non-finite samples replaced in one slot.
    #[must_use]
    pub fn invalid_count(&self, slot: usize) -> u64 {
        self.invalid.get(slot).copied().unwrap_or(0)
    }

    /// Total latency in frames reported for delay compensation.
    #[must_use]
    pub fn latency_samples(&self) -> u32 {
        self.slots.iter().flatten().fold(0, |sum, slot| {
            sum.saturating_add(slot.bypass.latency_samples())
        })
    }

    /// Kind of an occupied slot.
    #[must_use]
    pub fn slot_kind(&self, slot: usize) -> Option<BuiltinKind> {
        self.slots.get(slot)?.as_ref().map(|slot| slot.kind)
    }

    /// Enabled state of an occupied slot.
    #[must_use]
    pub fn slot_enabled(&self, slot: usize) -> Option<bool> {
        self.slots
            .get(slot)?
            .as_ref()
            .map(|slot| slot.bypass.is_enabled())
    }

    /// Updates a slot's bypass flag. Returns false for an empty slot.
    pub fn set_slot_enabled(&mut self, slot: usize, enabled: bool) -> bool {
        if let Some(Some(slot)) = self.slots.get_mut(slot) {
            slot.bypass.set_enabled(enabled);
            true
        } else {
            false
        }
    }

    /// Shared fast-path parameter block of an occupied slot.
    #[must_use]
    pub fn slot_params(&self, slot: usize) -> Option<&Arc<ParamBlock>> {
        self.slots.get(slot)?.as_ref().map(|slot| &slot.params)
    }

    /// Latency contributed by one slot.
    #[must_use]
    pub fn slot_latency(&self, slot: usize) -> Option<u32> {
        self.slots
            .get(slot)?
            .as_ref()
            .map(|slot| slot.bypass.latency_samples())
    }

    /// Moves matching processor state from a previous plan into this one.
    ///
    /// Requires equal preparation sample rate, block capacity, and slot
    /// topology (occupied positions and processor kinds). On refusal neither
    /// chain is modified. Parameters and enable flags stay those of `self`.
    pub fn transfer_from(&mut self, previous: &mut Self) -> Result<(), FxError> {
        if self.sample_rate != previous.sample_rate {
            return Err(FxError::SampleRateMismatch {
                current: self.sample_rate,
                previous: previous.sample_rate,
            });
        }
        if self.max_block != previous.max_block {
            return Err(FxError::MaxBlockMismatch {
                current: self.max_block,
                previous: previous.max_block,
            });
        }
        for (new, old) in self.slots.iter().zip(previous.slots.iter()) {
            let same = match (new, old) {
                (None, None) => true,
                (Some(new), Some(old)) => new.kind == old.kind,
                _ => false,
            };
            if !same {
                return Err(FxError::TopologyMismatch);
            }
        }
        for (new, old) in self.slots.iter_mut().zip(previous.slots.iter_mut()) {
            if let (Some(new), Some(old)) = (new, old) {
                let new_enabled = new.bypass.is_enabled();
                let old_enabled = old.bypass.is_enabled();
                std::mem::swap(&mut new.bypass, &mut old.bypass);
                new.bypass.set_enabled(new_enabled);
                old.bypass.set_enabled(old_enabled);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc_guard::assert_no_alloc;
    use rizz_core::processor::ParamBlock;

    const SR: u32 = 48_000;
    const MAX_BLOCK: usize = 4096;

    fn sig(frames: usize, active: usize) -> (Vec<f32>, Vec<f32>) {
        let mut l = Vec::with_capacity(frames);
        let mut r = Vec::with_capacity(frames);
        for i in 0..frames {
            if i < active {
                let t = i as f32 / SR as f32;
                let x = if i == 0 {
                    0.7
                } else {
                    0.3 * (std::f32::consts::TAU * 220.0 * t).sin()
                        + 0.2 * (std::f32::consts::TAU * 1310.0 * t).cos()
                };
                l.push(x + 0.05 * ((i * 7919) % 17) as f32 / 17.0 - 0.025);
                r.push(-0.6 * x + 0.02 * ((i * 104729) % 13) as f32 / 13.0);
            } else {
                l.push(0.0);
                r.push(0.0);
            }
        }
        (l, r)
    }

    fn bits(x: &[f32]) -> Vec<u32> {
        x.iter().map(|v| v.to_bits()).collect()
    }

    fn make(kinds: [Option<BuiltinKind>; SLOTS]) -> [Option<FxSlot>; SLOTS] {
        kinds.map(|k| k.map(|kind| FxSlot::new(kind).unwrap()))
    }

    fn delay_slot(time_ms: f32, feedback: f32, mix: f32) -> FxSlot {
        FxSlot::with_values(
            BuiltinKind::Delay,
            &ParamValues::new()
                .with("sync", 0.0)
                .with("time_ms", time_ms)
                .with("feedback", feedback)
                .with("mix", mix),
        )
        .unwrap()
    }

    fn short_delay() -> FxSlot {
        delay_slot(12.0, 60.0, 100.0)
    }

    fn tail_config() -> [Option<FxSlot>; SLOTS] {
        let mut slots = make([
            Some(BuiltinKind::Saturation),
            Some(BuiltinKind::Chorus),
            None,
            Some(BuiltinKind::Reverb),
        ]);
        slots[2] = Some(short_delay());
        slots
    }

    fn render(chain: &mut FxChain, block: usize, l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let mut l = l.to_vec();
        let mut r = r.to_vec();
        for (cl, cr) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
            chain.process(cl, cr, cl.len());
        }
        (l, r)
    }

    fn check_refusal(
        build_old: impl Fn() -> FxChain,
        build_new: impl Fn() -> FxChain,
        pre_l: &[f32],
        pre_r: &[f32],
        probe_l: &[f32],
        probe_r: &[f32],
    ) -> FxError {
        let mut old = build_old();
        let mut old_ref = build_old();
        let _ = render(&mut old, 64, pre_l, pre_r);
        let _ = render(&mut old_ref, 64, pre_l, pre_r);
        let mut new = build_new();
        let mut fresh = build_new();
        let result = assert_no_alloc(|| new.transfer_from(&mut old));
        let error = result.unwrap_err();
        let got_new = render(&mut new, 128, probe_l, probe_r);
        let fresh_new = render(&mut fresh, 128, probe_l, probe_r);
        assert_eq!(bits(&got_new.0), bits(&fresh_new.0));
        assert_eq!(bits(&got_new.1), bits(&fresh_new.1));
        let got_old = render(&mut old, 128, probe_l, probe_r);
        let ref_old = render(&mut old_ref, 128, probe_l, probe_r);
        assert_eq!(bits(&got_old.0), bits(&ref_old.0));
        assert_eq!(bits(&got_old.1), bits(&ref_old.1));
        error
    }

    #[test]
    fn v7_registry_keys_and_supported_processors() {
        assert_eq!(
            SUPPORTED_KINDS,
            [
                BuiltinKind::Distortion,
                BuiltinKind::Saturation,
                BuiltinKind::Chorus,
                BuiltinKind::Delay,
                BuiltinKind::Reverb,
                BuiltinKind::Equalizer,
                BuiltinKind::Compressor,
            ]
        );
        for kind in SUPPORTED_KINDS {
            assert!(supports(kind));
            let descs = crate::builtin_params(kind);
            assert_eq!(kind_params(kind), Some(descs));
            assert_eq!(crate::create_builtin(kind).unwrap().params(), descs);
            let slot = FxSlot::new(kind).unwrap();
            assert_eq!(slot.params.len(), descs.len());
            assert_eq!(slot.params.get(0), descs[0].default);
            for n in 1..=SLOTS {
                let qualified = slot_descriptors(n, kind).unwrap();
                assert_eq!(qualified.len(), descs.len());
                for (q, d) in qualified.iter().zip(descs) {
                    assert_eq!(q.key, format!("fx.{n}.{}", d.key));
                    assert_eq!(q.desc, *d);
                }
            }
            let slot = if kind == BuiltinKind::Equalizer {
                FxSlot::with_values(kind, &ParamValues::new().with("band3_gain_db", 6.0)).unwrap()
            } else {
                FxSlot::new(kind).unwrap()
            };
            let mut slots: [Option<FxSlot>; SLOTS] = std::array::from_fn(|_| None);
            slots[0] = Some(slot);
            let mut chain = FxChain::build(SR, MAX_BLOCK, slots).unwrap();
            assert_eq!(chain.slot_kind(0), Some(kind));
            assert_eq!(chain.slot_enabled(0), Some(true));
            assert!(chain.slot_params(0).is_some());
            let (l, r) = sig(2048, 2048);
            let (ol, or) = render(&mut chain, 256, &l, &r);
            assert!(ol != l || or != r, "{kind:?} did not process audio");
        }
        assert_eq!(param_key(1, "mode"), Some("fx.1.mode".to_owned()));
        assert_eq!(param_key(SLOTS, "mix"), Some("fx.4.mix".to_owned()));
        assert_eq!(param_key(0, "mode"), None);
        assert_eq!(param_key(SLOTS + 1, "mode"), None);
        assert_eq!(param_key(2, ""), None);
        assert_eq!(slot_descriptors(0, BuiltinKind::Delay), None);
        assert!(!supports(BuiltinKind::Filter));
        assert!(!supports(BuiltinKind::Limiter));
        assert!(kind_params(BuiltinKind::Filter).is_none());
        assert_eq!(
            FxSlot::new(BuiltinKind::Filter).unwrap_err(),
            FxError::UnsupportedKind(BuiltinKind::Filter)
        );
        assert_eq!(
            FxSlot::with_params(BuiltinKind::Limiter, true, Arc::new(ParamBlock::new(0)))
                .unwrap_err(),
            FxError::UnsupportedKind(BuiltinKind::Limiter)
        );
        let expected = crate::builtin_params(BuiltinKind::Equalizer).len();
        assert_eq!(
            FxSlot::with_params(
                BuiltinKind::Equalizer,
                true,
                Arc::new(ParamBlock::new(expected - 1))
            )
            .unwrap_err(),
            FxError::ParamCount {
                expected,
                actual: expected - 1,
            }
        );
    }

    #[test]
    fn v7_bypassed_slots_are_bit_identical_to_no_slots() {
        let (l, r) = sig(4096, 1024);
        let mut empty = FxChain::build(SR, MAX_BLOCK, make([None; SLOTS])).unwrap();
        let dry = render(&mut empty, 480, &l, &r);
        assert_eq!(bits(&dry.0), bits(&l));
        assert_eq!(bits(&dry.1), bits(&r));

        let mut disabled = make([
            Some(BuiltinKind::Distortion),
            Some(BuiltinKind::Delay),
            Some(BuiltinKind::Reverb),
            Some(BuiltinKind::Compressor),
        ]);
        for slot in disabled.iter_mut().flatten() {
            slot.enabled = false;
        }
        let mut bypass = FxChain::build(SR, MAX_BLOCK, disabled).unwrap();
        assert_eq!(bypass.latency_samples(), 0);
        let got = render(&mut bypass, 512, &l, &r);
        assert_eq!(bits(&got.0), bits(&dry.0));
        assert_eq!(bits(&got.1), bits(&dry.1));

        let build = |with_bypassed: bool| {
            let mut slots = make([
                Some(BuiltinKind::Equalizer),
                Some(BuiltinKind::Saturation),
                with_bypassed.then_some(BuiltinKind::Delay),
                Some(BuiltinKind::Compressor),
            ]);
            if with_bypassed {
                slots[2].as_mut().unwrap().enabled = false;
            }
            FxChain::build(SR, MAX_BLOCK, slots).unwrap()
        };
        let a = render(&mut build(false), 256, &l, &r);
        let b = render(&mut build(true), 480, &l, &r);
        assert_eq!(bits(&a.0), bits(&b.0));
        assert_eq!(bits(&a.1), bits(&b.1));

        let mut settings = [None; SLOTS];
        settings[0] = Some(BuiltinKind::Delay);
        let mut chain = FxChain::build(SR, MAX_BLOCK, make(settings)).unwrap();
        let (pre_l, pre_r) = sig(1024, 128);
        let _ = render(&mut chain, 128, &pre_l, &pre_r);
        assert!(chain.set_slot_enabled(0, false));
        assert_eq!(chain.slot_enabled(0), Some(false));
        assert!(!chain.set_slot_enabled(1, true));
        let (l3, r3) = sig(256, 256);
        let (mut dl, mut dr) = (l3.clone(), r3.clone());
        chain.process(&mut dl, &mut dr, 256);
        assert_eq!(bits(&dl), bits(&l3));
        assert_eq!(bits(&dr), bits(&r3));
    }

    #[test]
    fn v7_populated_effects_tails_and_allocation_guard() {
        let (l, r) = sig(4096, 512);
        let mut chain = FxChain::build(SR, MAX_BLOCK, tail_config()).unwrap();
        let mut tl = l.clone();
        let mut tr = r.clone();
        assert_no_alloc(|| {
            for (cl, cr) in tl.chunks_mut(256).zip(tr.chunks_mut(256)) {
                chain.process(cl, cr, cl.len());
            }
        });
        let tail_energy: f32 = tl[1024..]
            .iter()
            .chain(tr[1024..].iter())
            .map(|x| x * x)
            .sum();
        assert!(tail_energy > 0.0, "populated effects produced no tail");
        assert!(tl.iter().chain(tr.iter()).all(|x| x.is_finite()));
        assert_no_alloc(|| chain.reset());

        for kind in SUPPORTED_KINDS {
            let mut slots: [Option<FxSlot>; SLOTS] = std::array::from_fn(|_| None);
            if kind == BuiltinKind::Delay {
                slots[0] = Some(short_delay());
            } else {
                slots[0] = FxSlot::new(kind).ok();
            }
            let mut chain = FxChain::build(SR, MAX_BLOCK, slots).unwrap();
            let (mut il, mut ir) = sig(2048, 128);
            assert_no_alloc(|| {
                for (cl, cr) in il.chunks_mut(127).zip(ir.chunks_mut(127)) {
                    chain.process(cl, cr, cl.len());
                }
            });
            assert!(il.iter().chain(ir.iter()).all(|x| x.is_finite()));
            if matches!(
                kind,
                BuiltinKind::Chorus | BuiltinKind::Delay | BuiltinKind::Reverb
            ) {
                let tail: f32 = il[640..]
                    .iter()
                    .chain(ir[640..].iter())
                    .map(|x| x * x)
                    .sum();
                assert!(tail > 0.0, "{kind:?} produced no tail");
            }
        }
    }

    #[test]
    fn v7_reset_consistency_after_tails() {
        let (l, r) = sig(4096, 1024);
        let mut fresh = FxChain::build(SR, MAX_BLOCK, tail_config()).unwrap();
        let expected = render(&mut fresh, 480, &l, &r);
        let mut used = FxChain::build(SR, MAX_BLOCK, tail_config()).unwrap();
        let _ = render(&mut used, 64, &l, &r);
        assert_no_alloc(|| used.reset());
        let got = render(&mut used, 480, &l, &r);
        assert_eq!(bits(&expected.0), bits(&got.0));
        assert_eq!(bits(&expected.1), bits(&got.1));
        let mut again = FxChain::build(SR, MAX_BLOCK, tail_config()).unwrap();
        let fresh_again = render(&mut again, 64, &l, &r);
        assert_eq!(bits(&got.0), bits(&fresh_again.0));
        assert_eq!(bits(&got.1), bits(&fresh_again.1));
    }

    #[test]
    fn v7_partition_invariant_across_block_sizes() {
        let (l, r) = sig(8192, 8192);
        let configured = || {
            let mut slots = make([
                Some(BuiltinKind::Equalizer),
                Some(BuiltinKind::Distortion),
                None,
                Some(BuiltinKind::Reverb),
            ]);
            slots[2] = Some(short_delay());
            slots
        };
        let render_with = |block: usize| {
            let mut chain = FxChain::build(SR, MAX_BLOCK, configured()).unwrap();
            render(&mut chain, block, &l, &r)
        };
        let reference = render_with(64);
        assert!(
            reference
                .0
                .iter()
                .chain(reference.1.iter())
                .any(|x| *x != 0.0)
        );
        for block in [256, 480, 512, 4096] {
            let got = render_with(block);
            assert_eq!(bits(&reference.0), bits(&got.0), "block {block} left");
            assert_eq!(bits(&reference.1), bits(&got.1), "block {block} right");
        }
        let repeat = render_with(64);
        assert_eq!(bits(&reference.0), bits(&repeat.0));
        assert_eq!(bits(&reference.1), bits(&repeat.1));
    }

    #[test]
    fn v7_extremes_are_finite_and_reset_matches_fresh() {
        let mut l = vec![
            0.0,
            1.0,
            -1.0,
            0.5,
            -0.5,
            f32::MAX,
            f32::MIN,
            f32::MIN_POSITIVE,
            1e-30,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            0.25,
            -0.75,
        ];
        let mut r = vec![
            0.0,
            -1.0,
            1.0,
            -0.5,
            0.5,
            f32::MIN,
            f32::MAX,
            -f32::MIN_POSITIVE,
            -1e-30,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::NAN,
            -0.25,
            0.75,
        ];
        let mut chain = FxChain::build(
            SR,
            MAX_BLOCK,
            make([
                Some(BuiltinKind::Distortion),
                None,
                Some(BuiltinKind::Compressor),
                Some(BuiltinKind::Reverb),
            ]),
        )
        .unwrap();
        let n = l.len();
        chain.process(&mut l, &mut r, n);
        assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()));
        let (base_l, base_r) = sig(2048, 2048);
        let (mut el, mut er) = (base_l.clone(), base_r.clone());
        let n = el.len();
        chain.process(&mut el, &mut er, n);
        assert!(el.iter().chain(er.iter()).all(|x| x.is_finite()));
        assert_no_alloc(|| chain.reset());
        let got = render(&mut chain, 128, &base_l, &base_r);
        let mut fresh = FxChain::build(
            SR,
            MAX_BLOCK,
            make([
                Some(BuiltinKind::Distortion),
                None,
                Some(BuiltinKind::Compressor),
                Some(BuiltinKind::Reverb),
            ]),
        )
        .unwrap();
        let expected = render(&mut fresh, 128, &base_l, &base_r);
        assert_eq!(bits(&expected.0), bits(&got.0));
        assert_eq!(bits(&expected.1), bits(&got.1));
    }

    #[test]
    fn v7_transfer_moves_tails_under_guard() {
        let (l, r) = sig(2048, 256);
        let mut old_a = FxChain::build(SR, MAX_BLOCK, tail_config()).unwrap();
        let mut old_b = FxChain::build(SR, MAX_BLOCK, tail_config()).unwrap();
        let _ = render(&mut old_a, 64, &l, &r);
        let _ = render(&mut old_b, 64, &l, &r);
        let (next_l, next_r) = sig(512, 0);
        let mut a_l = next_l.clone();
        let mut a_r = next_r.clone();
        let n = a_l.len();
        old_a.process(&mut a_l, &mut a_r, n);
        let mut new = FxChain::build(SR, MAX_BLOCK, tail_config()).unwrap();
        assert_no_alloc(|| new.transfer_from(&mut old_b).unwrap());
        let mut b_l = next_l;
        let mut b_r = next_r;
        let n = b_l.len();
        assert_no_alloc(|| new.process(&mut b_l, &mut b_r, n));
        assert_eq!(bits(&a_l), bits(&b_l));
        assert_eq!(bits(&a_r), bits(&b_r));
        assert!(b_l.iter().chain(b_r.iter()).any(|x| *x != 0.0));
    }

    #[test]
    fn v7_toggled_impulse_pauses_and_resumes_tail() {
        let build = || {
            let mut slots: [Option<FxSlot>; SLOTS] = std::array::from_fn(|_| None);
            slots[0] = Some(delay_slot(12.0, 0.0, 100.0));
            FxChain::build(SR, MAX_BLOCK, slots).unwrap()
        };
        let (mut pre_al, mut pre_ar) = sig(100, 1);
        let (mut pre_bl, mut pre_br) = sig(100, 1);
        let mut a = build();
        let mut b = build();
        let n = pre_al.len();
        let _ = a.process(&mut pre_al, &mut pre_ar, n);
        let _ = b.process(&mut pre_bl, &mut pre_br, n);

        let (sil_l, sil_r) = sig(1000, 0);
        let mut a_l = sil_l.clone();
        let mut a_r = sil_r.clone();
        let n = a_l.len();
        let _ = assert_no_alloc(|| a.process(&mut a_l, &mut a_r, n));
        assert!(
            a_l[..400]
                .iter()
                .chain(a_r[..400].iter())
                .all(|x| *x == 0.0)
        );
        assert!(a_l.iter().chain(a_r.iter()).any(|x| *x != 0.0));

        assert!(b.set_slot_enabled(0, false));
        let mut off_l = sil_l.clone();
        let mut off_r = sil_r.clone();
        let n = off_l.len();
        let off_counts = assert_no_alloc(|| b.process(&mut off_l, &mut off_r, n));
        assert_eq!(off_counts, [0; SLOTS]);
        assert!(off_l.iter().chain(off_r.iter()).all(|x| *x == 0.0));
        let mut skipped_l = [0.5_f32];
        let mut skipped_r = [-0.5_f32];
        let zero_counts = assert_no_alloc(|| b.process(&mut skipped_l, &mut skipped_r, 0));
        assert_eq!(zero_counts, [0; SLOTS]);
        assert_eq!((skipped_l[0], skipped_r[0]), (0.5, -0.5));
        assert!(b.set_slot_enabled(0, true));
        let mut b_l = sil_l;
        let mut b_r = sil_r;
        let n = b_l.len();
        let b_counts = assert_no_alloc(|| b.process(&mut b_l, &mut b_r, n));
        assert_eq!(b_counts, [0; SLOTS]);
        assert_eq!(bits(&a_l), bits(&b_l));
        assert_eq!(bits(&a_r), bits(&b_r));
    }

    #[test]
    fn v7_zero_mix_delay_invalid_counts_and_subnormal_flush() {
        let mut slots: [Option<FxSlot>; SLOTS] = std::array::from_fn(|_| None);
        slots[1] = Some(delay_slot(12.0, 0.0, 0.0));
        let mut chain = FxChain::build(SR, MAX_BLOCK, slots).unwrap();
        let sub = f32::from_bits(1);
        let mut l = vec![
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            sub,
            -sub,
            0.25,
            -0.5,
            1.0,
        ];
        let mut r = vec![
            f32::INFINITY,
            f32::NAN,
            f32::NEG_INFINITY,
            -sub,
            sub,
            -0.25,
            0.5,
            -1.0,
        ];
        let n = l.len();
        let counts = assert_no_alloc(|| chain.process(&mut l, &mut r, n));
        assert_eq!(counts, [0, 6, 0, 0]);
        assert_eq!(chain.invalid_counts(), [0, 6, 0, 0]);
        assert_eq!(chain.invalid_count(1), 6);
        assert!(
            l.iter()
                .chain(r.iter())
                .all(|x| x.is_finite() && !x.is_subnormal())
        );
        assert!(l[..5].iter().all(|x| x.to_bits() == 0));
        assert!(r[..5].iter().all(|x| x.to_bits() == 0));
        assert_eq!(bits(&l[5..]), bits(&[0.25, -0.5, 1.0]));
        assert_eq!(bits(&r[5..]), bits(&[-0.25, 0.5, -1.0]));

        let mut l2 = [f32::NAN, 0.125];
        let mut r2 = [0.0, f32::INFINITY];
        let counts = assert_no_alloc(|| chain.process(&mut l2, &mut r2, 2));
        assert_eq!(counts, [0, 2, 0, 0]);
        assert_eq!(chain.invalid_counts(), [0, 8, 0, 0]);
        assert_eq!(chain.invalid_count(0), 0);

        let mut slots: [Option<FxSlot>; SLOTS] = std::array::from_fn(|_| None);
        let mut slot = delay_slot(12.0, 0.0, 0.0);
        slot.enabled = false;
        slots[0] = Some(slot);
        let mut bypass = FxChain::build(SR, MAX_BLOCK, slots).unwrap();
        let mut dl = vec![
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            sub,
            -sub,
            0.0,
            1.0,
        ];
        let mut dr = vec![f32::NEG_INFINITY, sub, f32::NAN, -sub, sub, -0.0, -1.0];
        let expected_l = bits(&dl);
        let expected_r = bits(&dr);
        let n = dl.len();
        let counts = assert_no_alloc(|| bypass.process(&mut dl, &mut dr, n));
        assert_eq!(counts, [0; SLOTS]);
        assert_eq!(bypass.invalid_counts(), [0; SLOTS]);
        assert_eq!(bits(&dl), expected_l);
        assert_eq!(bits(&dr), expected_r);
    }

    #[test]
    fn v7_transfer_refuses_incompatible_atomically() {
        let (pre_l, pre_r) = sig(1000, 64);
        let (probe_l, probe_r) = sig(2000, 1);
        let delay_cfg = || {
            let mut slots: [Option<FxSlot>; SLOTS] = std::array::from_fn(|_| None);
            slots[0] = Some(short_delay());
            slots
        };
        let err = check_refusal(
            || FxChain::build(SR, MAX_BLOCK, delay_cfg()).unwrap(),
            || FxChain::build(SR * 2, MAX_BLOCK, delay_cfg()).unwrap(),
            &pre_l,
            &pre_r,
            &probe_l,
            &probe_r,
        );
        assert_eq!(
            err,
            FxError::SampleRateMismatch {
                current: SR * 2,
                previous: SR,
            }
        );

        let err = check_refusal(
            || FxChain::build(SR, MAX_BLOCK, delay_cfg()).unwrap(),
            || FxChain::build(SR, 512, delay_cfg()).unwrap(),
            &pre_l,
            &pre_r,
            &probe_l,
            &probe_r,
        );
        assert_eq!(
            err,
            FxError::MaxBlockMismatch {
                current: 512,
                previous: MAX_BLOCK,
            }
        );

        let old_kind = || {
            let mut slots: [Option<FxSlot>; SLOTS] = std::array::from_fn(|_| None);
            slots[0] = Some(short_delay());
            slots[1] = Some(FxSlot::new(BuiltinKind::Reverb).unwrap());
            slots
        };
        let new_kind = || {
            let mut slots: [Option<FxSlot>; SLOTS] = std::array::from_fn(|_| None);
            slots[0] = Some(short_delay());
            slots[1] = Some(FxSlot::new(BuiltinKind::Saturation).unwrap());
            slots
        };
        let err = check_refusal(
            || FxChain::build(SR, MAX_BLOCK, old_kind()).unwrap(),
            || FxChain::build(SR, MAX_BLOCK, new_kind()).unwrap(),
            &pre_l,
            &pre_r,
            &probe_l,
            &probe_r,
        );
        assert_eq!(err, FxError::TopologyMismatch);

        let new_upstream = || {
            let mut slots: [Option<FxSlot>; SLOTS] = std::array::from_fn(|_| None);
            slots[1] = Some(FxSlot::new(BuiltinKind::Reverb).unwrap());
            slots
        };
        let err = check_refusal(
            || FxChain::build(SR, MAX_BLOCK, old_kind()).unwrap(),
            || FxChain::build(SR, MAX_BLOCK, new_upstream()).unwrap(),
            &pre_l,
            &pre_r,
            &probe_l,
            &probe_r,
        );
        assert_eq!(err, FxError::TopologyMismatch);
    }

    #[test]
    fn v7_transfer_compatible_keeps_new_targets_and_enable() {
        let descs = kind_params(BuiltinKind::Delay).unwrap();
        let new_values = ParamValues::new()
            .with("sync", 0.0)
            .with("time_ms", 20.0)
            .with("feedback", 30.0)
            .with("mix", 100.0);
        let new_params = Arc::new(ParamBlock::from_values(descs, &new_values));
        let old_cfg = || {
            let mut slots: [Option<FxSlot>; SLOTS] = std::array::from_fn(|_| None);
            slots[0] = Some(delay_slot(12.0, 60.0, 100.0));
            slots
        };
        let new_cfg = || {
            let mut slots: [Option<FxSlot>; SLOTS] = std::array::from_fn(|_| None);
            slots[0] = Some(
                FxSlot::with_params(BuiltinKind::Delay, false, Arc::clone(&new_params)).unwrap(),
            );
            slots
        };
        let (pre_l, pre_r) = sig(1000, 1);
        let mut old = FxChain::build(SR, MAX_BLOCK, old_cfg()).unwrap();
        let mut old_ref = FxChain::build(SR, MAX_BLOCK, old_cfg()).unwrap();
        let _ = render(&mut old, 64, &pre_l, &pre_r);
        let _ = render(&mut old_ref, 64, &pre_l, &pre_r);
        let mut new = FxChain::build(SR, MAX_BLOCK, new_cfg()).unwrap();
        assert_eq!(new.slot_enabled(0), Some(false));
        assert!(assert_no_alloc(|| new.transfer_from(&mut old).is_ok()));
        assert_eq!(new.slot_enabled(0), Some(false));
        assert_eq!(old.slot_enabled(0), Some(true));
        assert!(Arc::ptr_eq(new.slot_params(0).unwrap(), &new_params));
        let time_index = descs.iter().position(|d| d.key == "time_ms").unwrap();
        assert_eq!(new.slot_params(0).unwrap().get(time_index), 20.0);

        assert!(old_ref.set_slot_enabled(0, false));
        let ref_params = old_ref.slot_params(0).unwrap();
        for i in 0..descs.len() {
            ref_params.set(i, new_params.get(i));
        }
        let (sil_l, sil_r) = sig(1500, 0);
        let mut new_l = sil_l.clone();
        let mut new_r = sil_r.clone();
        let mut ref_l = sil_l;
        let mut ref_r = sil_r;
        let n = new_l.len();
        let zero = assert_no_alloc(|| new.process(&mut new_l, &mut new_r, n));
        assert_eq!(zero, [0; SLOTS]);
        let _ = old_ref.process(&mut ref_l, &mut ref_r, n);
        assert!(new_l.iter().chain(new_r.iter()).all(|x| *x == 0.0));
        assert_eq!(bits(&new_l), bits(&ref_l));
        assert_eq!(bits(&new_r), bits(&ref_r));

        assert!(new.set_slot_enabled(0, true));
        assert!(old_ref.set_slot_enabled(0, true));
        let (mut new_tail_l, mut new_tail_r) = sig(1500, 0);
        let (mut ref_tail_l, mut ref_tail_r) = sig(1500, 0);
        let n = new_tail_l.len();
        let _ = assert_no_alloc(|| new.process(&mut new_tail_l, &mut new_tail_r, n));
        let _ = old_ref.process(&mut ref_tail_l, &mut ref_tail_r, n);
        assert_eq!(bits(&new_tail_l), bits(&ref_tail_l));
        assert_eq!(bits(&new_tail_r), bits(&ref_tail_r));
        assert!(
            new_tail_l
                .iter()
                .chain(new_tail_r.iter())
                .any(|x| *x != 0.0)
        );
    }
}
