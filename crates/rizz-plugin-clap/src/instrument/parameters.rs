//! Main-thread parameter discovery and score preparation. Never retain CLAP
//! cookies or trust a previous instance's ranges, flags or ordering.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::Ordering;

use clack_extensions::params::{ParamInfoBuffer, ParamInfoFlags, PluginParams};

use super::{Edge, Message, Patch, Prepared, worker};

/// Hard limit on the full table, including parameters we won't automate.
/// Kontakt 8 exposes 4145 host-automation parameters; complex workstations
/// need generous headroom beyond typical effect counts.
pub const MAX_INSTRUMENT_PARAMETERS: u32 = 16384;
/// Maximum number of steps in a print, across all parameters.
pub const MAX_INSTRUMENT_CHANGES: usize = 1024;
/// (tick within pattern, CLAP ID, normalized 0..=1 value).
pub type InstrumentChange = (u32, u32, f64);

/// One visible, writable, continuous parameter supporting global automation.
#[derive(Clone, Debug, PartialEq)]
pub struct InstrumentParameter {
    pub id: u32,
    pub name: String,
    /// Plain CLAP values at the endpoints.
    pub min: f64,
    pub max: f64,
    /// Current value after any restore, normalized to 0..=1.
    pub current: f64,
}

/// Query a fresh trusted instrument, optionally restoring matching state first.
/// Runs native code here as in [`super::render_instrument`]; use an isolated child.
/// No activation, processing or state capture. Missing params gives an empty list.
///
/// # Errors
/// Fails on load, identity, layout, restore or timeout errors, or an oversized,
/// ambiguous or changing parameter table.
pub fn instrument_parameters(
    path: &Path,
    plugin_id: &str,
    state: Option<&[u8]>,
) -> Result<Vec<InstrumentParameter>, String> {
    let patch = state.map_or(Ok(Patch::Default), Patch::restore)?;
    worker(path, plugin_id, move |path, id, _| {
        if id.as_bytes().starts_with(b"vst3:") {
            return super::vst_print::parameters(&super::vst_print::open(path, id, patch)?);
        }
        Prepared::open(path, id, patch)?.parameters()
    })
}

impl Prepared {
    pub(super) fn parameters(&mut self) -> Result<Vec<InstrumentParameter>, String> {
        // A restore may have requested a rescan; read the entire table now.
        self.flags.params_rescan.store(false, Ordering::Release);
        let handle = self.instance.plugin_handle();
        let Some(ext) = handle.get_extension::<PluginParams>() else {
            return Ok(Vec::new());
        };
        let count = ext.count(&handle);
        if count > MAX_INSTRUMENT_PARAMETERS {
            return Err("Too many CLAP instrument parameters".into());
        }
        let excluded = ParamInfoFlags::IS_STEPPED
            | ParamInfoFlags::IS_ENUM
            | ParamInfoFlags::IS_BYPASS
            | ParamInfoFlags::IS_READONLY
            | ParamInfoFlags::IS_HIDDEN;
        let mut seen = BTreeSet::new();
        let mut params = Vec::new();
        let mut buf = ParamInfoBuffer::new();
        for i in 0..count {
            let info = ext
                .get_info(&handle, i, &mut buf)
                .ok_or("Invalid CLAP parameter table")?;
            let id = info.id.get();
            if !seen.insert(id) {
                return Err("Duplicate CLAP parameter ID".into());
            }
            let (min, max) = (info.min_value, info.max_value);
            if !info.flags.contains(ParamInfoFlags::IS_AUTOMATABLE)
                || info.flags.intersects(excluded)
                || min >= max
                || !(max - min).is_finite()
                || !(min..=max).contains(&info.default_value)
            {
                continue;
            }
            let Some(value) = ext
                .get_value(&handle, info.id)
                .filter(|v| (min..=max).contains(v))
            else {
                continue;
            };
            let name: String = String::from_utf8_lossy(info.name)
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(128)
                .collect();
            params.push(InstrumentParameter {
                id,
                min,
                max,
                name: if name.is_empty() {
                    format!("Parameter {id}")
                } else {
                    name
                },
                current: (value - min) / (max - min),
            });
        }
        if self.flags.params_rescan.load(Ordering::Acquire)
            || self.flags.restart.load(Ordering::Acquire)
            || self.flags.ports_invalid.load(Ordering::Acquire)
        {
            return Err("CLAP instrument requested reconfiguration".into());
        }
        Ok(params)
    }
}

pub(super) fn validate(changes: &[InstrumentChange], length: u32) -> Result<(), &'static str> {
    if changes.len() > MAX_INSTRUMENT_CHANGES {
        return Err("Too many instrument parameter changes");
    }
    if changes
        .iter()
        .any(|&(tick, id, value)| tick >= length || id == u32::MAX || !(0.0..=1.0).contains(&value))
    {
        return Err("Invalid instrument parameter change");
    }
    Ok(())
}

pub(super) fn resolve(edges: &mut [Edge], params: &[InstrumentParameter]) -> Result<(), String> {
    let by_id: BTreeMap<_, _> = params.iter().map(|p| (p.id, p)).collect();
    for edge in edges {
        let Message::Parameter(event) = &mut edge.message else {
            continue;
        };
        let id = event.param_id().ok_or("Invalid parameter ID")?.get();
        let p = by_id
            .get(&id)
            .ok_or_else(|| format!("Instrument parameter {id} cannot be automated"))?;
        let plain = if event.value() == 1.0 {
            p.max
        } else {
            event
                .value()
                .mul_add(p.max - p.min, p.min)
                .clamp(p.min, p.max)
        };
        event.set_value(plain);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instrument::{InstrumentSequence, common};

    const ID: &str = "org.rizzdaw.test-pulse";

    fn sequence(changes: &[InstrumentChange]) -> InstrumentSequence<'_> {
        InstrumentSequence {
            notes: &[(0, 32, 60, 127), (32, 32, 60, 127)],
            length_ticks: 64,
            bpm: 125.,
            rate: 32_000,
            changes,
        }
    }

    #[test]
    fn discovery_reads_only_supported_live_parameters_after_restore() {
        let path = common::plugin_path(common::Variant::Instrument);
        let table = instrument_parameters(&path, ID, Some(b"RZP1\x20")).unwrap();
        assert_eq!(
            table,
            [InstrumentParameter {
                id: 73,
                name: "Level".into(),
                min: 0.,
                max: 128.,
                current: 0.25,
            }]
        );
        assert_eq!(
            instrument_parameters(&path, ID, None).unwrap()[0].current,
            1.
        );
        assert!(instrument_parameters(&path, ID, Some(b"bad")).is_err());
        assert!(instrument_parameters(&path, "wrong.id", None).is_err());
    }

    #[test]
    fn ordered_plain_steps_at_block_retrigger_and_inside_notes() {
        let path = common::plugin_path(common::Variant::Instrument);
        // 16 frames/tick. Pulse rejects a parameter following a note at the
        // same sample. The second change at frame 512 must win.
        let changes = [(32, 73, 0.), (47, 73, 1.), (16, 73, 0.25), (32, 73, 0.75)];
        let print = sequence(&changes)
            .render_with_state(&path, ID, Some(b"RZP1\x40"))
            .unwrap();
        assert_eq!(print.state, b"RZP1\x80");
        assert_eq!(print.frames.len(), 1029);
        for (frame, pair) in print.frames.iter().enumerate() {
            let level = match frame {
                0..256 => 0.5,
                256..512 => 0.25,
                512..752 => 0.75,
                752..1024 => 1.,
                _ => 0.125,
            };
            assert_eq!(*pair, [level, -level], "frame {frame}");
        }
    }

    #[test]
    fn dense_steps_under_allocation_guard_and_limits() {
        let path = common::plugin_path(common::Variant::Instrument);
        let mut changes = vec![(0, 73, 0.); 1024];
        changes[1023].2 = 0.5;
        let frames = sequence(&changes).render(&path, ID).unwrap();
        assert_eq!(frames[..1024], [[0.5, -0.5]; 1024]);
        changes.push((0, 73, 1.));
        assert!(sequence(&changes).render(&path, ID).is_err());
        for value in [-0.1, 1.1, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(sequence(&[(1, 73, value)]).render(&path, ID).is_err());
        }
        assert!(sequence(&[(64, 73, 0.)]).render(&path, ID).is_err());
        for id in [1, 74, 75, 76, 77, u32::MAX] {
            let result = sequence(&[(0, 73, 0.), (63, id, 1.)]).render(&path, ID);
            assert!(result.unwrap_err().contains("parameter"));
        }
    }
}
