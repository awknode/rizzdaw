//! Isolated M2 timeline. No inserts, keys, racks or delay compensation before
//! the instrument; each origin-relative source sample is consumed at lag zero.
use super::{Hooks, PrintHooks, Result, Track, Value, invalid, json};
use crate::{
    forge_node::{CONTROLS, control_id},
    modulators::{self, Destination, Owner, Plan, Resolved, Write},
};
use rizz_dsp::forge::{
    matrix::TrackInput,
    params::{Descriptor, ParamId, Registry, Taper},
};

// Owner requires dense descriptors even for raw offsets. Forge itself applies
// the taper after adding the internal matrix, just as in live playback.
/// Dense, qualified destinations supported by the live node and local prints.
pub struct Controls;
impl Registry for Controls {
    fn resolve(&self, key: &str) -> Option<ParamId> {
        control_id(key.strip_prefix("forge.")?)
    }
    fn descriptors(&self) -> &[Descriptor] {
        const fn desc(key: &'static str, min: f32, max: f32, taper: Taper) -> Descriptor {
            Descriptor {
                key,
                min,
                max,
                default: min,
                taper,
                unit: "",
                help: "",
                smoothing_ms: 5.,
            }
        }
        static TABLE: [Descriptor; CONTROLS] = [
            desc("forge.filter1.cutoff", 20., 20000., Taper::Log),
            desc("forge.filter2.cutoff", 20., 20000., Taper::Log),
            desc("forge.osc1.pos", 0., 1., Taper::Linear),
            desc("forge.osc2.pos", 0., 1., Taper::Linear),
            desc("forge.osc1.level", 0., 1., Taper::Linear),
            desc("forge.osc2.level", 0., 1., Taper::Linear),
            desc("forge.glide.time", 0., 2., Taper::Linear),
        ];
        &TABLE
    }
}

pub(super) fn resolve(track: &Track) -> Result<(Value, Resolved)> {
    let fields: Value = serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
    let graph = &fields[modulators::KEY];
    modulators::decode(graph).map_err(|_| invalid("Invalid Forge modulation"))?;
    let slots = graph["modulators"]
        .as_array()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid("Expected local Forge sources"))?;
    for slot in slots {
        if slot["source"]["type"] == "follower"
            || !slot["targets"].as_array().is_some_and(|targets| {
                !targets.is_empty()
                    && targets.iter().all(|t| {
                        t.get("device").is_none()
                            && t["param"]
                                .as_str()
                                .and_then(|key| Controls.resolve(key))
                                .is_some()
                    })
            })
        {
            return Err(invalid(
                "Expected local sources and continuous Forge targets only",
            ));
        }
    }
    let resolved = Owner {
        track,
        keys: &Default::default(),
        forge: Some(&Controls),
    }
    .resolve();
    Ok((json!({"m2":1,"owner":track.id(),"graph":graph}), resolved))
}

pub(super) struct Motion {
    plan: Plan,
    outputs: Vec<(usize, usize)>,
}
impl Motion {
    pub(super) fn compile(resolved: Resolved, rate: u32, bpm: f64) -> Result<Self> {
        let plan = resolved
            .compile(rate, bpm, 0, &[])
            .map_err(|_| invalid("Invalid Forge modulation clock"))?;
        let outputs = plan
            .destinations()
            .enumerate()
            .filter_map(|(output, d)| match d {
                Destination::Forge { id, .. } => Some((output, usize::from(id.0))),
                _ => None,
            })
            .collect();
        Ok(Self { plan, outputs })
    }
}
impl Hooks for Motion {
    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        let at = inputs[0].sample;
        self.plan.push(at, &[]);
        for &(output, index) in &self.outputs {
            if let Some(input) = inputs.get_mut(index)
                && let Some(Write::Forge { offset, .. }) =
                    self.plan.write(output, 0, at, input.base_plain as f32)
            {
                input.offset = offset;
            }
        }
    }
}
impl PrintHooks for Motion {
    fn tail_pending(&self) -> bool {
        false
    }
}
