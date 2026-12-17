//! Effect automation. Only compiled curves and preallocated scratch cross the
//! audio boundary. A point describes the segment *leaving* that point.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use rizz_core::plugin_api::ParamEvent;
use rizz_core::processor::{ParamBlock, Processor};
use rizz_core::time::{ConstantTempoMap, TimeMap};
use rizz_core::{BuiltinKind, DeviceId, Passthrough, TempoBpm, Ticks, Track};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::modulators::inserts::Controls;
use crate::plan::{DeviceInfo, DeviceSig};

const KEY: &str = "org.rizzdaw.effect-lanes";
pub const MAX_POINTS: usize = 4096;
pub const MAX_LANES: usize = 64;
pub const PER_DEVICE: usize = 8;
// Reserve half the wrapper's event space for concurrent manual changes.
const EVENTS: usize = rizz_plugin_clap::MAX_EVENTS_PER_BLOCK / 2;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Step,
    #[default]
    Linear,
    Curved,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub tick: i64,
    pub value: f64,
    pub shape: Shape,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Parameter {
    Builtin { kind: BuiltinKind, key: String },
    Plugin { plugin_id: String, id: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lane {
    pub device: DeviceId,
    pub parameter: Parameter,
    pub points: Vec<Point>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lanes {
    version: u8,
    /// This track also carries the master bus lanes.
    pub master: bool,
    pub lanes: Vec<Lane>,
}

impl Default for Lanes {
    fn default() -> Self {
        Self {
            version: 1,
            master: false,
            lanes: vec![],
        }
    }
}

fn data(track: &Track) -> Result<Map<String, Value>, String> {
    serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
        .map_err(|_| "Invalid track data · original preserved".into())
}

impl Lanes {
    pub fn read(track: &Track) -> Result<Self, String> {
        let Some(raw) = data(track)?.remove(KEY) else {
            return Ok(Self::default());
        };
        let lanes: Self = serde_json::from_value(raw)
            .map_err(|_| "Unknown effect automation · original preserved")?;
        lanes.validate()?;
        Ok(lanes)
    }

    pub fn apply(&self, track: &Track) -> Result<Passthrough, String> {
        Self::read(track)?;
        self.validate()?;
        let mut map = data(track)?;
        map.insert(
            KEY.into(),
            serde_json::to_value(self).map_err(|e| e.to_string())?,
        );
        Ok(Passthrough::from_json(Value::Object(map).to_string()))
    }

    fn validate(&self) -> Result<(), String> {
        if self.version != 1 || self.lanes.len() > MAX_LANES {
            return Err("Unsupported automation version or too many lanes".into());
        }
        for (i, lane) in self.lanes.iter().enumerate() {
            let mut previous = self.lanes[..i].iter().filter(|l| l.device == lane.device);
            if previous.clone().count() >= PER_DEVICE
                || previous.any(|l| l.parameter == lane.parameter)
            {
                return Err("Use up to 8 distinct lanes per device".into());
            }
            let p = &lane.points;
            if p.is_empty()
                || p.len() > MAX_POINTS
                || p.iter().any(|x| x.tick < 0 || !x.value.is_finite())
                || p.windows(2).any(|w| w[0].tick >= w[1].tick)
            {
                return Err("Use 1–4096 finite points at distinct, increasing ticks".into());
            }
        }
        Ok(())
    }
}

impl Lane {
    /// Replace at a coincident tick. A rejected insertion leaves the lane intact.
    pub fn put(&mut self, point: Point) -> Result<(), String> {
        put_point(&mut self.points, point)
    }

    #[must_use]
    pub fn at(&self, tick: i64) -> Option<f64> {
        evaluate(&self.points, tick)
    }
}

/// Editor insertion shared by effect and instrument lanes. Off-thread only.
pub fn put_point(points: &mut Vec<Point>, point: Point) -> Result<(), String> {
    if point.tick < 0 || !point.value.is_finite() {
        return Err("Invalid automation point".into());
    }
    match points.binary_search_by_key(&point.tick, |p| p.tick) {
        Ok(i) => points[i] = point,
        Err(_) if points.len() >= MAX_POINTS => {
            return Err("Lane full · remove a point first".into());
        }
        Err(i) => points.insert(i, point),
    }
    Ok(())
}

/// Same evaluator in the graph (ticks) and renderer (converted sample times).
pub fn evaluate(points: &[Point], at: i64) -> Option<f64> {
    evaluate_at(points, at, |tick| tick)
}

pub(crate) fn evaluate_at(points: &[Point], at: i64, time: impl Fn(i64) -> i64) -> Option<f64> {
    let i = points.partition_point(|p| time(p.tick) <= at);
    let a = points.get(i.saturating_sub(1))?;
    let Some(b) = points.get(i) else {
        return Some(a.value);
    };
    if i == 0 || a.shape == Shape::Step {
        return Some(a.value);
    }
    let start = time(a.tick);
    let mut t = (at - start) as f64 / (time(b.tick) - start) as f64;
    if a.shape == Shape::Curved {
        t = t * t * (3. - 2. * t);
    }
    Some(a.value * (1. - t) + b.value * t)
}

pub(crate) struct Curve {
    pub(crate) id: u32,
    bounds: std::ops::RangeInclusive<f64>,
    samples: Vec<Point>,
    clock_points: Vec<Point>,
    preview: AtomicU64,
    remaining: AtomicUsize,
}

impl Curve {
    fn value_on(&self, at: i64, previous: Option<&ConstantTempoMap>) -> f64 {
        let remaining = self.remaining.load(Ordering::Acquire);
        if remaining > 0 {
            let _ = self.remaining.compare_exchange(
                remaining,
                remaining - 1,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
            return f64::from_bits(self.preview.load(Ordering::Relaxed));
        }
        // The new plan's sample table is valid only for its own tempo. Map
        // original tick anchors in place for in-flight audio, avoiding both
        // sample-rate quantization of the playhead and a callback-side table.
        if let Some(map) = previous {
            evaluate_at(&self.clock_points, at, |t| {
                map.ticks_to_samples(Ticks(t)).get()
            })
        } else {
            evaluate(&self.samples, at)
        }
        .unwrap_or_default()
    }
}

impl crate::RenderPlan {
    /// Short, renewable write-monitor lease. A hidden window cannot leave an
    /// override latched forever; a new plan always starts in Read.
    pub fn preview_lane(&self, device: DeviceId, id: u32, value: Option<f64>) {
        let Some(loc) = self.find_device(device) else {
            return;
        };
        let Some(c) = self.device_info(loc).curves.iter().find(|c| c.id == id) else {
            return;
        };
        let frames = if let Some(v) = value.filter(|v| v.is_finite() && c.bounds.contains(v)) {
            c.preview.store(v.to_bits(), Ordering::Relaxed);
            self.config().sample_rate as usize / 4
        } else {
            0
        };
        c.remaining.store(frames, Ordering::Release);
    }
}

/// Consume validated lanes only once, resolving stable keys to RT slots.
pub(crate) fn bind(
    lanes: &[Lane],
    device: &mut DeviceInfo,
    map: &ConstantTempoMap,
    host: Option<&rizz_plugin_clap::host_service::PluginHostService>,
) -> bool {
    if !device.has_instance || device.score.is_some() {
        return true;
    }
    let mut valid = true;
    let mut params = None;
    for lane in lanes.iter().filter(|l| l.device == device.id) {
        let control = match (&lane.parameter, &device.sig) {
            (Parameter::Builtin { kind, key }, DeviceSig::Builtin(k)) if k == kind => device
                .descs
                .iter()
                .enumerate()
                .find(|(_, d)| d.key == key && !d.is_discrete() && d.key != "bpm")
                .map(|(i, d)| (i as u32, f64::from(d.min), f64::from(d.max))),
            (
                Parameter::Plugin { plugin_id, id },
                DeviceSig::Plugin {
                    plugin_id: actual,
                    instance,
                },
            ) if actual == plugin_id => {
                match host {
                    Some(host) => params
                        .get_or_insert_with(|| {
                            let ids = host.effect_automation_ids(*instance);
                            let mut params = host.generic_params(*instance).unwrap_or_default();
                            params.retain(|p| ids.contains(&p.info.id));
                            params
                        })
                        .iter()
                        .find(|p| {
                            p.info.id == *id
                                && p.is_editable()
                                && !p.info.is_hidden
                                && !p.info.is_stepped
                        })
                        .map(|p| (*id, p.info.min, p.info.max)),
                    // A custom provider has no descriptor service. The engine's
                    // normal native provider always supplies one.
                    None => Some((*id, f64::MIN, f64::MAX)),
                }
            }
            _ => None,
        };
        let Some((id, min, max)) = control else {
            valid = false;
            continue;
        };
        if device.curves.len() >= PER_DEVICE
            || device.curves.iter().any(|c| c.id == id)
            || lane.points.iter().any(|p| !(min..=max).contains(&p.value))
        {
            valid = false;
            continue;
        }
        let samples = lane
            .points
            .iter()
            .map(|p| Point {
                tick: map.ticks_to_samples(Ticks(p.tick)).get(),
                ..*p
            })
            .collect();
        // Only delayed audio can still be on a previous tempo map.
        let clock_points = if device.arrival != 0 {
            lane.points.clone()
        } else {
            Vec::new()
        };
        device.curves.push(Curve {
            id,
            bounds: min..=max,
            samples,
            clock_points,
            preview: AtomicU64::new(0),
            remaining: AtomicUsize::new(0),
        });
    }
    valid
}

fn copy_controls(info: &DeviceInfo, scratch: &ParamBlock) {
    for i in 0..scratch.len() {
        scratch.set(i, info.params.get(i));
    }
}

fn override_controls(
    info: &DeviceInfo,
    scratch: &ParamBlock,
    at: i64,
    previous: Option<&ConstantTempoMap>,
) {
    if at >= 0 {
        for c in &info.curves {
            scratch.set(c.id as usize, c.value_on(at, previous) as f32);
        }
    }
}

/// Only coalesce contiguous timeline frames. PDC may start a span in the
/// previous block; loop wraps must restart from the actual transport frame.
pub(crate) fn clocked(
    proc: &mut rizz_dsp::clocked::Effect,
    info: &DeviceInfo,
    controls: Controls<'_>,
    [l, r]: [&mut [f32]; 2],
    positions: impl Iterator<Item = (i64, TempoBpm)>,
    map: &ConstantTempoMap,
    key: Option<(&[f32], &[f32])>,
) {
    let scratch = controls.scratch;
    let automated = !info.curves.is_empty() || !info.modulation.is_empty();
    if automated {
        copy_controls(info, scratch);
    }
    let mut span = positions.enumerate().peekable();
    let mut source = *map;
    while let Some((first, (start, tempo))) = span.next() {
        // Both alignment delays have advanced, but padding must not prime
        // the key envelope, gain smoother or controls. Keep original indices.
        if start < 0 {
            continue;
        }
        if source.tempo() != tempo {
            source = ConstantTempoMap::new(tempo, map.sample_rate()).unwrap_or(*map);
        }
        let mut end = first + 1;
        let params = if automated {
            let previous = (tempo != map.tempo()).then_some(&source);
            override_controls(info, scratch, start, previous);
            controls.apply(info, start, l.len() - first - 1, previous);
            scratch
        } else {
            while span
                .next_if(|&(i, (at, bpm))| {
                    bpm == tempo && start.checked_add((i - first) as i64) == Some(at)
                })
                .is_some()
            {
                end += 1;
            }
            &info.params
        };
        let (left, right) = (&mut l[first..end], &mut r[first..end]);
        if let Some((a, b)) = key {
            proc.processor().process_with_key(
                left,
                right,
                end - first,
                params,
                Some((&a[first..end], &b[first..end])),
            );
        } else {
            proc.process_at(left, right, params, start, &source);
        }
    }
}

pub(crate) fn builtin_timed(
    proc: &mut dyn Processor,
    info: &DeviceInfo,
    controls: Controls<'_>,
    l: &mut [f32],
    r: &mut [f32],
    clock: (impl Iterator<Item = (i64, TempoBpm)>, &ConstantTempoMap),
    key: Option<(&[f32], &[f32])>,
) {
    process_builtin(proc, info, controls, l, r, source_frames(clock), key);
}

// Resolve the source map once per tempo transition, even for dense plugin
// lanes. None keeps the ordinary path on the plan's compiled sample table.
fn source_frames(
    (positions, map): (impl Iterator<Item = (i64, TempoBpm)>, &ConstantTempoMap),
) -> impl Iterator<Item = (i64, Option<ConstantTempoMap>)> {
    let mut source = *map;
    positions.map(move |(at, tempo)| {
        if tempo != source.tempo() {
            source = ConstantTempoMap::new(tempo, map.sample_rate()).unwrap_or(*map);
        }
        (at, (tempo != map.tempo()).then_some(source))
    })
}

#[cfg(test)]
pub(crate) fn builtin<'a>(
    proc: &mut dyn Processor,
    info: &DeviceInfo,
    controls: Controls<'_>,
    l: &mut [f32],
    r: &mut [f32],
    positions: impl Iterator<Item = &'a i64>,
    key: Option<(&[f32], &[f32])>,
) {
    process_builtin(
        proc,
        info,
        controls,
        l,
        r,
        positions.map(|&at| (at, None)),
        key,
    );
}

fn process_builtin(
    proc: &mut dyn Processor,
    info: &DeviceInfo,
    controls: Controls<'_>,
    l: &mut [f32],
    r: &mut [f32],
    positions: impl Iterator<Item = (i64, Option<ConstantTempoMap>)>,
    key: Option<(&[f32], &[f32])>,
) {
    // Never write into the document's fast-parameter block. Preserve the
    // processor's own smoothing, envelope, and coefficient-update phases.
    let scratch = controls.scratch;
    let frames = l.len();
    copy_controls(info, scratch);
    for (i, ((left, right), (at, previous))) in l.iter_mut().zip(r).zip(positions).enumerate() {
        override_controls(info, scratch, at, previous.as_ref());
        controls.apply(info, at, frames - i - 1, previous.as_ref());
        let l = std::slice::from_mut(left);
        let r = std::slice::from_mut(right);
        if let Some((a, b)) = key {
            // The key and main planes cover the same complete processing span.
            proc.process_with_key(l, r, 1, scratch, Some((&a[i..=i], &b[i..=i])));
        } else {
            proc.process(l, r, 1, scratch);
        }
    }
}

pub(crate) fn plugin(
    proc: &mut crate::plan::Effect,
    curves: &[Curve],
    inputs: [&[f32]; 2],
    [left, right]: [&mut [f32]; 2],
    clock: (impl Iterator<Item = (i64, TempoBpm)>, &ConstantTempoMap),
    time: rizz_plugin_clap::PluginTransport,
) {
    // Offset-major ordering, including both sides of a step. Subdivide for
    // the CLAP/VST3 wrapper limits, never truncate a dense timeline block.
    let mut events = [ParamEvent {
        sample_offset: 0,
        param_id: 0,
        value: 0.,
    }; EVENTS];
    let mut positions = source_frames(clock);
    let size = EVENTS / curves.len().max(1);
    for start in (0..left.len()).step_by(size) {
        let end = (start + size).min(left.len());
        let mut count = 0;
        for (offset, (at, previous)) in positions.by_ref().take(end - start).enumerate() {
            if at < 0 {
                continue;
            }
            for c in curves {
                events[count] = ParamEvent {
                    sample_offset: offset as u32,
                    param_id: c.id,
                    value: c.value_on(at, previous.as_ref()),
                };
                count += 1;
            }
        }
        proc.process(
            &[&inputs[0][start..end], &inputs[1][start..end]],
            &mut [&mut left[start..end], &mut right[start..end]],
            end - start,
            &events[..count],
            time.offset(start),
        );
    }
}
