//! Control-thread adapter for an installed plan's direct insert observations.
//! Never hold a reading across a stop, seek, document edit or plan replacement.
use super::{Id, Value, valid_span};
use rizz_core::{DeviceId, TrackId, params::ParamDesc};
use rizz_engine::{RenderPlan, modulators::InsertRoute};

/// Borrowed routes carry stable source identities, signed depth and polarity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring<'a> {
    pub id: Id,
    pub generation: u64,
    pub desc: &'static ParamDesc,
    pub base: Value,
    /// Configured travel, not sampled extrema.
    pub normalized_range: [f32; 2],
    /// Last pre-smoothing target at this base, not the audible output.
    pub observed: Option<Value>,
    pub routes: &'a [InsertRoute],
}

/// Supply the generation acknowledged by the playback host. While a plan is
/// pending, withhold observations rather than substituting a prior reading.
pub fn ring(plan: &RenderPlan, installed: u64, id: Id) -> Option<Ring<'_>> {
    if plan.generation() != installed {
        return None;
    }
    let reading = plan.modulation_reading(id.device, id.key)?;
    if !valid_span(reading.desc, reading.normalized_span) {
        return None;
    }
    let [low, normalized, high] = reading.normalized_span;
    Some(Ring {
        id,
        generation: reading.generation,
        desc: reading.desc,
        base: Value {
            plain: reading.base_plain,
            normalized,
        },
        normalized_range: [low, high],
        observed: reading.target_plain.map(|plain| Value {
            plain,
            normalized: reading.desc.normalize(plain),
        }),
        routes: reading.routes,
    })
}

/// Linear peak of the aligned stereo key at a device, with source identity.
/// A routed silent signal reads zero. This is not gain reduction in dB.
pub fn key_peak(plan: &RenderPlan, installed: u64, device: DeviceId) -> Option<(TrackId, f32)> {
    if plan.generation() != installed {
        return None;
    }
    plan.device_key_peak(device)
}
