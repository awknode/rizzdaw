//! Track-local insert bindings. Resolve identities against the document, then
//! bind to the processor's actual descriptor table after compensation is known.
use super::{Destination, Owner, Plan, Sample, Write};
use crate::plan::{DeviceInfo, DeviceRt};
use rizz_core::{Track, processor::ParamBlock};
use std::collections::BTreeSet;

pub(crate) struct Binding {
    output: usize,
    param: usize,
    automated: bool,
}

/// Keep control history under a project-wide byte limit, separate from audio
/// compensation. A track with no live targets retains the old render path.
pub(crate) fn prepare(
    track: &Track,
    devices: &mut [DeviceInfo],
    states: &mut [DeviceRt],
    rate: u32,
    tempo: f64,
    block: usize,
    remaining: &mut usize,
) -> Result<Option<Box<Plan>>, String> {
    if devices.is_empty() {
        return Ok(None);
    }
    // Only local device destinations and available clock sources participate
    // in this pass. Never approximate a missing tap with a zero-valued source.
    let mut resolved = Owner {
        track,
        keys: &BTreeSet::new(),
        forge: None,
    }
    .resolve();
    let mut arrival = 0;
    resolved.expand(|dest| {
        if let Destination::Device {
            device,
            index,
            desc,
        } = dest
            && let Some(actual) = devices.iter().find(|d| d.id == device)
            && actual.has_instance
            && actual.descs.get(index) == Some(desc)
        {
            arrival = arrival.max(actual.arrival);
            return vec![track.id()];
        }
        vec![]
    });
    if resolved.active() == 0 {
        return Ok(None);
    }
    let history = arrival
        .checked_add(block)
        .filter(|&n| (1..=super::MAX_LAG + 1).contains(&n))
        .ok_or("Modulator delay exceeds 65536 frames")?;
    let bytes = history * resolved.live.len() * size_of::<Sample>();
    *remaining = remaining
        .checked_sub(bytes)
        .ok_or("Modulator history exceeds 64 MiB")?;
    let plan = resolved.compile(rate, tempo, history - 1, &[])?;
    for (output, dest) in plan.destinations().enumerate() {
        if let Destination::Device { device, index, .. } = dest
            && let Some((d, state)) = devices
                .iter_mut()
                .zip(&mut *states)
                .find(|(d, _)| d.id == device)
        {
            d.modulation.push(Binding {
                output,
                param: index,
                automated: d.curves.iter().any(|c| c.id as usize == index),
            });
            if state.automation.len() != d.descs.len() {
                state.automation = ParamBlock::new(d.descs.len());
            }
        }
    }
    Ok(Some(Box::new(plan)))
}

pub(crate) fn advance(plan: &mut Plan, mut positions: &[i64]) {
    while let Some(&start) = positions.first() {
        let count = super::span(start, positions.len());
        for &at in &positions[..count] {
            // Use the absolute position at each sample, including loop wraps.
            plan.push(at, &[]);
        }
        positions = &positions[count..];
    }
}

/// Insert-major rendering reads earlier positions from the source cache. Both
/// compensated lag and the unconsumed block suffix count towards readback.
#[derive(Clone, Copy)]
pub(crate) struct Controls<'a> {
    pub scratch: &'a ParamBlock,
    pub plan: Option<&'a Plan>,
}

impl Controls<'_> {
    pub fn apply(&self, info: &DeviceInfo, at: i64, suffix: usize) {
        let Some(plan) = self.plan else { return };
        for binding in &info.modulation {
            // Flow overwrote a lane in this frame. A manual value must always
            // be read from the actual controls, never the previous result.
            let base = if binding.automated && at >= 0 {
                self.scratch.get(binding.param)
            } else {
                info.params.get(binding.param)
            };
            let value = match plan.write(binding.output, info.arrival + suffix, at, base) {
                Some(Write::Plain(value)) => value,
                _ => base,
            };
            self.scratch.set(binding.param, value);
        }
    }
}
