//! Main-thread parameter discovery and score preparation. Never retain CLAP
//! cookies or trust a previous instance's ranges, flags or ordering.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::Ordering;

use clack_extensions::params::{ParamInfoBuffer, ParamInfoFlags, PluginParams};

use super::{Edge, Message, Patch, Prepared, worker};

/// Hard limit on the full table, including parameters we won't automate.
pub const MAX_INSTRUMENT_PARAMETERS: u32 = 4096;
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
