//! Inserts whose wet path requires real project time. Keep the typed
//! processor so the host cannot accidentally select its clockless fallback.

use crate::{
    auto_filter::AutoFilter,
    forge::Seed,
    motion::lfo::{Clock, Frame},
    pump::Pump,
};
use rizz_core::{
    BuiltinKind, ConstantTempoMap, PPQ, TimeMap,
    processor::{ParamBlock, Processor},
};

/// Allocated during compilation; the box moves intact between compatible plans.
pub enum Effect {
    /// X4: transport-anchored filter modulation.
    AutoFilter(Box<AutoFilter>),
    /// X5: tempo-synchronous gain or external-key detection.
    Pump(Box<Pump>),
}

impl Effect {
    /// Whether the device needs sample positions even with no automation lanes.
    pub fn requires_time(kind: BuiltinKind) -> bool {
        matches!(kind, BuiltinKind::Pump | BuiltinKind::AutoFilter)
    }

    /// Only the transport-aware factory calls this, off-thread.
    pub fn new(kind: BuiltinKind) -> Option<Self> {
        match kind {
            BuiltinKind::AutoFilter => Some(Self::AutoFilter(Box::default())),
            BuiltinKind::Pump => Some(Self::Pump(Box::default())),
            _ => None,
        }
    }

    /// Standard lifecycle and keyed input for the same instance.
    pub fn processor(&mut self) -> &mut dyn Processor {
        match self {
            Self::AutoFilter(p) => p.as_mut(),
            Self::Pump(p) => p.as_mut(),
        }
    }

    /// Render one contiguous, latency-aligned segment. The host splits on
    /// jumps and loops. Pre-roll and stopped positions have no audible phase.
    pub fn process_at(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        block: &ParamBlock,
        start: i64,
        map: &ConstantTempoMap,
    ) {
        if start < 0 {
            return;
        }
        let bpm = map.tempo().get();
        let sample_rate = map.sample_rate();
        let clock = |absolute| Clock {
            tick: absolute as f64 * bpm * PPQ as f64 / (60. * f64::from(sample_rate)),
            frame: Some(Frame {
                absolute,
                sample_rate,
            }),
            bpm,
            pattern: None,
            voice_start: 0,
            seed: Seed {
                note_tick: 0,
                key: 60,
            },
        };
        let n = left.len().min(right.len());
        match self {
            Self::AutoFilter(p) => p.process_at(left, right, n, block, start, clock),
            Self::Pump(p) => p.process_at(left, right, n, block, start, clock),
        }
    }
}
