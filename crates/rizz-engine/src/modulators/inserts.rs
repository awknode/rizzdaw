//! Track-local insert bindings. Resolve identities against the document, then
//! bind to the processor's actual descriptor table after compensation is known.
use super::{
    Destination, InsertReading, InsertRoute, Owner, Plan, Resolved, Sample, Source, Write,
};
use crate::forge_node::{CONTROLS, Controls as ForgeControls, Hooks};
use crate::mix::Route;
use crate::music_rack::{Layers, RackChain, RackControl};
use crate::plan::{DeviceInfo, DeviceRt, TrackInfo, TrackRt};
use crate::rack::macro_lanes::{self, Playback};
use crate::rt::{PositionHistory, StereoDelay};
use rizz_core::ConstantTempoMap;
use rizz_core::{DeviceId, Document, TrackId, processor::ParamBlock};
use rizz_dsp::forge::{matrix::TrackInput, params::Registry};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) struct GlobalInputs<'a> {
    pub plan: &'a Plan,
    pub positions: std::slice::Iter<'a, i64>,
    pub delay: usize,
}
impl Hooks for GlobalInputs<'_> {
    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        // Forge skips stopped/unprimed frames. Consume the actual clock in
        // order, even across repeated loop positions within the same block.
        let Some(&at) = self.positions.find(|&&at| at >= 0) else {
            return;
        };
        let lag = self.delay + self.positions.len();
        for &(output, index) in &self.plan.globals {
            if let Some(input) = inputs.get_mut(index)
                && input.sample == at
                && let Some(Write::Forge { offset, .. }) =
                    self.plan.write(output, lag, at, input.base_plain as f32)
            {
                input.offset = offset;
            }
        }
    }
}

pub(crate) struct Sources {
    rack_keys: Vec<(DeviceId, usize)>,
    rack_arrival: usize,
    rack_owner: Option<TrackId>,
    resolved: Resolved,
    pub taps: Vec<(TrackId, usize)>,
    pub delays: Vec<(DeviceId, StereoDelay)>,
    pub path: blake3::Hash,
    pub forge_delay: usize,
}

impl Sources {
    /// Only align the actual consumers, not earlier inserts on this strip.
    pub fn arrival(&self, id: Option<DeviceId>, departures: &[u32]) -> u32 {
        self.resolved
            .live
            .iter()
            .filter_map(|s| {
                let Source::Follower(from, ..) = s.source else {
                    return None;
                };
                if !s.links.iter().any(|l| match l.dest {
                    Destination::Device { device, .. } => Some(device) == id,
                    Destination::Forge { .. } => id.is_none(),
                    _ => false,
                }) {
                    return None;
                }
                self.taps
                    .iter()
                    .find(|t| t.0 == from)
                    .map(|t| departures[t.1])
            })
            .max()
            .unwrap_or(0)
            .max(
                self.rack_keys
                    .iter()
                    .filter(|(device, _)| Some(*device) == id)
                    .map(|(_, i)| departures[*i])
                    .max()
                    .unwrap_or(0),
            )
    }
}

// The stage and device arrays were produced together by rack expansion.
// Check the actual processor descriptor before admitting an edge.
fn mappings(chain: &RackChain, info: &TrackInfo) -> Vec<(usize, usize, usize, RackControl)> {
    let mut out = Vec::new();
    for (i, (stage, d)) in chain.stages.iter().zip(&info.devices).enumerate() {
        if !d.enabled || !d.has_instance {
            continue;
        }
        for (index, desc) in rizz_dsp::builtin_params(stage.kind).iter().enumerate() {
            if let Some(&control) = stage.params.get(desc.key)
                && let Some((m, a, b)) = control.mapping
                && a != b
                && desc.key != "bpm"
                && !desc.is_discrete()
                && desc.check().is_ok()
                && d.descs.get(index) == Some(desc)
            {
                out.push((usize::from(m), i, index, control));
            }
        }
    }
    out
}

/// Resolve against the actual factory before adding any graph edge. Preserve
/// the legacy order exactly when no follower survives compatibility and SCCs.
pub(crate) fn schedule(
    doc: &Document,
    layers: &Layers,
    routes: &mut [Route],
    tracks: &mut [TrackInfo],
    states: &mut [TrackRt],
) -> Result<Vec<Sources>, String> {
    let keys = doc.tracks().iter().map(|t| t.id()).collect::<BTreeSet<_>>();
    let mut consumers = BTreeMap::<_, BTreeSet<_>>::new();
    for info in tracks.iter() {
        if let Some((owner, chain)) = layers.get(&info.id) {
            for (index, ..) in mappings(chain, info) {
                consumers
                    .entry((*owner, index))
                    .or_default()
                    .insert(info.id);
            }
        }
    }
    let mut followers = Vec::new();
    let mut sources = Vec::with_capacity(routes.len());
    for (route, info) in routes.iter().zip(tracks.iter()) {
        let mut resolved = if let Some(track) = doc.tracks().get(route.document_index) {
            Owner {
                track,
                keys: &keys,
                forge: info
                    .forge
                    .as_ref()
                    .and_then(|node| {
                        track
                            .native_instrument()
                            .filter(|s| s.enabled && s.id == node.id)
                    })
                    .map(|_| &ForgeControls as &dyn Registry),
            }
            .resolve()
        } else {
            Resolved {
                owner: info.id,
                live: vec![],
            }
        };
        followers.extend(resolved.expand(|dest| {
            if let Destination::Macro { index, .. } = dest {
                return consumers
                    .get(&(info.id, index))
                    .into_iter()
                    .flatten()
                    .copied()
                    .collect();
            }
            if matches!(dest, Destination::Forge { .. }) {
                return vec![info.id];
            }
            if let Destination::Device {
                device,
                index,
                desc,
            } = dest
                && info.devices.iter().any(|d| {
                    d.id == device
                        && d.has_instance
                        && d.enabled
                        && d.descs.get(index) == Some(desc)
                })
            {
                vec![info.id]
            } else {
                vec![]
            }
        }));
        sources.push(Sources {
            rack_owner: layers.get(&info.id).map(|l| l.0),
            rack_keys: vec![],
            rack_arrival: 0,
            forge_delay: 0,
            resolved,
            taps: vec![],
            delays: vec![],
            path: blake3::hash(&[]),
        });
    }
    if followers.is_empty() {
        return Ok(sources);
    }
    let n = tracks.len();
    let mut audio = Vec::new();
    for (i, route) in routes.iter().enumerate() {
        audio.extend(route.destinations().map(|j| (tracks[i].id, tracks[j].id)));
        audio.extend(
            route
                .side
                .into_iter()
                .chain(route.keys.iter().map(|k| k.0))
                .map(|j| (tracks[j].id, tracks[i].id)),
        );
    }
    let disabled = super::cycles(&audio, &followers);
    for source in &mut sources {
        source.resolved.prune(&disabled);
    }
    followers.retain(|(slot, ..)| !disabled.contains(slot));
    if followers.is_empty() {
        return Ok(sources);
    }

    let indices: BTreeMap<_, _> = tracks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
    let mut degree = vec![0usize; n];
    let mut outgoing = vec![Vec::new(); n];
    for (from, to) in audio
        .into_iter()
        .chain(followers.iter().map(|&(_, from, to)| (from, to)))
    {
        outgoing[indices[&from]].push(indices[&to]);
        degree[indices[&to]] += 1;
    }
    let mut ready: BTreeSet<_> = (0..n).filter(|&i| degree[i] == 0).collect();
    let mut rank = vec![0; n];
    for next in 0..n {
        let i = ready
            .pop_first()
            .ok_or("Unresolved modulation dependency")?;
        rank[i] = next;
        for &j in &outgoing[i] {
            degree[j] -= 1;
            if degree[j] == 0 {
                ready.insert(j);
            }
        }
    }
    for (_, from, to) in followers {
        let taps = &mut sources[indices[&to]].taps;
        let tap = (from, rank[indices[&from]]);
        if !taps.contains(&tap) {
            taps.push(tap);
        }
    }
    for r in &mut *routes {
        #[cfg(test)]
        if let Some(j) = &mut r.send {
            *j = rank[*j];
        }
        for j in r
            .output
            .iter_mut()
            .chain(&mut r.side)
            .chain(r.sends.iter_mut().map(|s| &mut s.0))
            .chain(r.keys.iter_mut().map(|k| &mut k.0))
        {
            *j = rank[*j];
        }
    }
    for i in 0..n {
        while rank[i] != i {
            let j = rank[i];
            routes.swap(i, j);
            tracks.swap(i, j);
            states.swap(i, j);
            sources.swap(i, j);
            rank.swap(i, j);
        }
    }
    // Open upstream paths for control-only solo dependencies without opening
    // their dry outputs. Through paths already contain the isolated mix.
    for i in (0..n).rev() {
        let feeds_solo = routes[i].destinations().any(|j| routes[j].needed);
        routes[i].needed |= feeds_solo;
        let (before, rest) = routes.split_at_mut(i);
        let r = &rest[0];
        if r.through || r.needed {
            for j in r
                .side
                .into_iter()
                .chain(r.keys.iter().map(|k| k.0))
                .chain(sources[i].taps.iter().map(|t| t.1))
            {
                if !before[j].through {
                    before[j].needed = true;
                }
            }
        }
    }
    fingerprint(routes, tracks, &mut sources);
    Ok(sources)
}

// Carry an envelope only if the upstream route is still the same. IDs rather
// than schedule indices make unrelated reordering harmless. Worker only.
fn fingerprint(routes: &[Route], tracks: &[TrackInfo], sources: &mut [Sources]) {
    let mut paths = vec![blake3::Hasher::new(); tracks.len()];
    for (i, r) in routes.iter().enumerate() {
        let mut hash = paths[i].clone();
        hash.update(tracks[i].id.as_uuid().as_bytes());
        if let Some(node) = &tracks[i].forge {
            hash.update(node.id.as_uuid().as_bytes());
        }
        hash.update(&[r.patch.role as u8, r.through as u8, r.needed as u8]);
        for d in &tracks[i].devices {
            hash.update(d.id.as_uuid().as_bytes());
            hash.update(&[d.enabled as u8]);
            hash.update(&d.latency.to_le_bytes());
        }
        if let Some(j) = r.side {
            hash.update(&[1, r.duck.key_tap as u8])
                .update(sources[j].path.as_bytes());
        }
        for (j, k) in &r.keys {
            hash.update(&[2, k.tap as u8])
                .update(k.device.as_uuid().as_bytes())
                .update(sources[*j].path.as_bytes());
        }
        for &(_, j) in &sources[i].taps {
            hash.update(&[3]).update(sources[j].path.as_bytes());
        }
        let path = hash.finalize();
        sources[i].path = path;
        if let Some(j) = r.output {
            paths[j].update(&[4]).update(path.as_bytes());
        }
        for (j, send) in &r.sends {
            paths[*j]
                .update(&[5, send.tap as u8])
                .update(path.as_bytes());
        }
    }
}

/// After SCC pruning, a lane has dependencies only for its own live stages.
pub(crate) fn link_layers(tracks: &[TrackInfo], sources: &mut [Sources], layers: &Layers) {
    for (i, info) in tracks.iter().enumerate() {
        let Some((owner, chain)) = layers.get(&info.id) else {
            continue;
        };
        let Some(j) = tracks.iter().position(|t| t.id == *owner) else {
            continue;
        };
        let (before, after) = sources.split_at_mut(j);
        let Some(lane) = before.get_mut(i) else {
            continue;
        };
        for (index, stage, ..) in mappings(chain, info) {
            for s in &after[0].resolved.live {
                if let Source::Follower(key, ..) = s.source
                    && s.links
                        .iter()
                        .any(|l| matches!(l.dest,Destination::Macro{index:m,..} if m==index))
                    && let Some(&(_, from)) = lane.taps.iter().find(|t| t.0 == key)
                {
                    lane.rack_keys.push((info.devices[stage].id, from));
                }
            }
        }
    }
}

/// All lanes precede their group. Pool delay lines and history at the owner
/// so a shared follower advances once even with several compensated reads.
pub(crate) fn gather(tracks: &[TrackInfo], sources: &mut [Sources], layers: &Layers) {
    for (i, info) in tracks.iter().enumerate() {
        let Some(owner) = sources[i].rack_owner else {
            continue;
        };
        let Some(j) = tracks.iter().position(|t| t.id == owner) else {
            continue;
        };
        let (before, after) = sources.split_at_mut(j);
        let Some(lane) = before.get_mut(i) else {
            continue;
        };
        let parent = &mut after[0];
        parent.delays.append(&mut lane.delays);
        for &tap in &lane.taps {
            if !parent.taps.contains(&tap) {
                parent.taps.push(tap);
            }
        }
        let Some((_, chain)) = layers.get(&info.id) else {
            continue;
        };
        for (index, stage, ..) in mappings(chain, info) {
            if parent.resolved.live.iter().any(|s| {
                s.links
                    .iter()
                    .any(|l| matches!(l.dest,Destination::Macro{index:m,..} if m==index))
            }) {
                parent.rack_arrival = parent.rack_arrival.max(info.devices[stage].arrival);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Mapping {
    owner: usize,
    manual: f32,
    control: RackControl,
}

pub(crate) fn bind_layers(
    tracks: &mut [TrackInfo],
    states: &mut [TrackRt],
    layers: &Layers,
    doc: &Document,
    map: &ConstantTempoMap,
) {
    let mut banks = BTreeMap::new();
    for i in 0..tracks.len() {
        let Some((id, chain)) = layers.get(&tracks[i].id) else {
            continue;
        };
        let Some(owner) = tracks.iter().position(|t| t.id == *id) else {
            continue;
        };
        let (before, after) = states.split_at_mut(owner);
        let Some(lane) = before.get_mut(i) else {
            continue;
        };
        let plan = after[0].modulation.as_deref();
        let bank = banks
            .entry(*id)
            .or_insert_with(|| doc.track(*id).and_then(|t| macro_lanes::compile(t, map)));
        for (m, stage, param, control) in mappings(chain, &tracks[i]) {
            let route = plan.and_then(|plan| {
                plan.destinations().enumerate().find_map(|(o, d)| match d {
                    Destination::Macro { index, manual } if index == m => {
                        Some((o, manual, DisplayRange::new(plan, &plan.outputs[o])))
                    }
                    _ => None,
                })
            });
            let playback = bank.as_ref().and_then(|b| b[m].as_ref()).map(Playback::new);
            let (output, manual, display) = if let Some(route) = route {
                route
            } else if let Some(p) = &playback {
                (usize::MAX, p.manual(), None)
            } else {
                continue;
            };
            let d = &mut tracks[i].devices[stage];
            d.modulation.push(Binding {
                output,
                param,
                automated: false,
                display,
                playback,
                mapping: Some(Mapping {
                    owner,
                    manual,
                    control,
                }),
            });
            let scratch = &mut lane.devices[stage].automation;
            if scratch.len() != d.descs.len() {
                *scratch = ParamBlock::new(d.descs.len());
            }
        }
    }
}

pub(crate) fn rack_owner(info: &TrackInfo) -> Option<usize> {
    info.devices
        .iter()
        .find_map(|d| d.modulation.first()?.mapping.map(|m| m.owner))
}

pub(crate) struct Binding {
    playback: Option<Playback>,
    mapping: Option<Mapping>,
    output: usize,
    param: usize,
    automated: bool,
    display: Option<DisplayRange>,
}
impl Binding {
    pub(crate) fn reset_observation(&self) {
        if let Some(range) = &self.display {
            // This plan has a single RT writer. Preserve the historical read
            // through repeated seeks while the new span is still padding.
            let last = range.observed.load(Ordering::Relaxed);
            if last != u64::MAX {
                range.previous.store(last, Ordering::Relaxed);
                range.observed.store(u64::MAX, Ordering::Release);
            }
        }
    }

    pub(crate) fn has_macro_lane(&self) -> bool {
        self.playback.is_some()
    }
}

/// Immutable route data plus one latest-value mailbox per destination.
struct DisplayRange {
    offsets: [f64; 2],
    routes: Box<[InsertRoute]>,
    observed: AtomicU64,
    previous: AtomicU64,
}

impl DisplayRange {
    fn bounds(&self, base: f32) -> [f32; 3] {
        let [lo, hi] = self
            .offsets
            .map(|delta| (f64::from(base) + delta).clamp(0., 1.) as f32);
        [lo, base, hi]
    }

    fn new(plan: &Plan, output: &super::Output) -> Option<Self> {
        let mut offsets = [0., 0.];
        let mut routes = Vec::new();
        for route in &output.routes {
            if matches!(output.dest, Destination::Device { .. }) {
                routes.push(InsertRoute {
                    source: (plan.owner, plan.states[route.state].slot),
                    depth: route.depth,
                    bipolar: route.bipolar,
                });
            }
            let depth = f64::from(route.depth);
            let from = if route.bipolar { -depth } else { 0. };
            offsets[0] += from.min(depth);
            offsets[1] += from.max(depth);
        }
        (offsets[0] < offsets[1]).then(|| Self {
            offsets,
            routes: routes.into_boxed_slice(),
            observed: AtomicU64::new(u64::MAX), // two NaNs until the first span
            previous: AtomicU64::new(u64::MAX),
        })
    }

    // Pair the precise lane/knob base and processor target from the same
    // frame. No other mutable state is published through this atomic.
    fn publish(&self, base: f32, target: Option<f32>) {
        let pair =
            (u64::from(base.to_bits()) << 32) | u64::from(target.unwrap_or(f32::NAN).to_bits());
        self.observed.store(pair, Ordering::Relaxed);
    }

    fn last(&self, live: bool) -> (f32, f32) {
        let mut pair = self.observed.load(Ordering::Acquire);
        if !live && pair == u64::MAX {
            pair = self.previous.load(Ordering::Relaxed);
        }
        (
            f32::from_bits((pair >> 32) as u32),
            f32::from_bits(pair as u32),
        )
    }
}

impl crate::RenderPlan {
    /// Renew a quarter-second monitor override for a one-based rack address.
    pub fn preview_macro(&self, owner: TrackId, target: &str, value: Option<f32>) {
        let Ok(index) = macro_lanes::index(target) else {
            return;
        };
        for b in self
            .tracks
            .iter()
            .flat_map(|t| &t.devices)
            .flat_map(|d| &d.modulation)
        {
            if let (Some(m), Some(p)) = (b.mapping, &b.playback)
                && self.tracks.get(m.owner).is_some_and(|t| t.id == owner)
                && m.control
                    .mapping
                    .is_some_and(|(i, _, _)| usize::from(i) == index)
            {
                p.preview(value, self.config().sample_rate);
            }
        }
    }
    /// Possible normalized [low, applied base, high] per rack macro. Read
    /// each destination once even if many stages map it in opposite directions.
    pub fn rack_macro_ranges(&self, owner: TrackId) -> [Option<[f32; 3]>; 8] {
        let mut ranges = [None; 8];
        for binding in self
            .tracks
            .iter()
            .flat_map(|t| &t.devices)
            .filter(|d| d.enabled && d.has_instance)
            .flat_map(|d| &d.modulation)
        {
            if let Some(m) = binding.mapping
                && self.tracks.get(m.owner).is_some_and(|t| t.id == owner)
                && let Some((index, _, _)) = m.control.mapping
                && let Some(slot) = ranges.get_mut(usize::from(index))
                && slot.is_none()
            {
                let base = binding.playback.as_ref().map_or(m.manual, Playback::base);
                *slot = binding
                    .display
                    .as_ref()
                    .map(|d| d.bounds(base))
                    .or_else(|| binding.playback.as_ref().map(|_| [base; 3]));
            }
        }
        ranges
    }

    /// Normalized [low, base, high] for an enabled, directly modulated
    /// built-in parameter. This is an envelope of possible travel, not a
    /// peak measurement. Read only immutable metadata and shared controls.
    pub fn modulation_range(&self, device: DeviceId, key: &str) -> Option<[f32; 3]> {
        Some(self.modulation_reading(device, key)?.normalized_span)
    }

    /// Look up an enabled direct insert by descriptor key. A Flow-controlled
    /// base needs one rendered span. A manual knob is readable immediately,
    /// but its previous target is hidden when the live control has moved.
    pub fn modulation_reading(&self, device: DeviceId, key: &str) -> Option<InsertReading<'_>> {
        self.read_insert(device, key, false)
    }

    pub(crate) fn read_insert(
        &self,
        device: DeviceId,
        key: &str,
        live: bool,
    ) -> Option<InsertReading<'_>> {
        let info = self.device_info(self.find_device(device)?);
        if !info.enabled || !info.has_instance {
            return None;
        }
        let binding = info.modulation.iter().find(|binding| {
            binding.mapping.is_none()
                && binding.display.is_some()
                && info.descs.get(binding.param).is_some_and(|d| d.key == key)
        })?;
        let range = binding.display.as_ref()?;
        let desc = info.descs.get(binding.param)?;
        let (observed_base, target) = range.last(live);
        let plain = if binding.automated {
            observed_base
        } else {
            info.params.get(binding.param)
        };
        if !plain.is_finite() {
            return None;
        }
        Some(InsertReading {
            generation: self.generation(),
            device,
            desc,
            base_plain: plain,
            target_plain: (plain.to_bits() == observed_base.to_bits() && target.is_finite())
                .then_some(target),
            normalized_span: range.bounds(desc.normalize(plain)),
            routes: &range.routes,
        })
    }
}

/// Keep control history under a project-wide byte limit, separate from audio
/// compensation. A track with no live targets retains the old render path.
pub(crate) fn prepare(
    (sources, paths): (Sources, &[(usize, blake3::Hash)]),
    devices: &mut [DeviceInfo],
    states: &mut [DeviceRt],
    rate: u32,
    tempo: f64,
    block: usize,
    remaining: &mut usize,
) -> Result<Option<Box<Plan>>, String> {
    let Sources {
        resolved,
        rack_arrival,
        forge_delay,
        taps,
        delays,
        ..
    } = sources;
    if resolved.active() == 0 {
        return Ok(None);
    }
    let arrival = resolved
        .live
        .iter()
        .flat_map(|s| &s.links)
        .filter_map(|l| {
            let Destination::Device { device, .. } = l.dest else {
                return None;
            };
            devices.iter().find(|d| d.id == device).map(|d| d.arrival)
        })
        .max()
        .unwrap_or(0)
        .max(rack_arrival)
        .max(forge_delay);
    let history = arrival
        .checked_add(block)
        .filter(|&n| (1..=super::MAX_LAG + 1).contains(&n))
        .ok_or("Modulator delay exceeds 65536 frames")?;
    let bytes = history * resolved.live.len() * size_of::<Sample>();
    *remaining = remaining
        .checked_sub(bytes)
        .ok_or("Modulator history exceeds 64 MiB")?;
    let keys: Vec<_> = taps.iter().map(|&(id, i)| (id, paths[i].0)).collect();
    let mut plan = resolved.compile(rate, tempo, history - 1, &keys)?;
    plan.delays = delays;
    plan.globals = plan
        .destinations()
        .enumerate()
        .filter_map(|(output, d)| match d {
            Destination::Forge { id, .. } => Some((output, usize::from(id.0))),
            _ => None,
        })
        .collect();
    for s in &mut plan.states {
        if let Some((index, lag)) = s.tap {
            let source = taps[index].1;
            s.input = Some((source, lag, paths[source].1));
        }
    }
    for (output, dest) in plan.destinations().enumerate() {
        if let Destination::Device { device, index, .. } = dest
            && let Some((d, state)) = devices
                .iter_mut()
                .zip(&mut *states)
                .find(|(d, _)| d.id == device)
        {
            d.modulation.push(Binding {
                mapping: None,
                playback: None,
                output,
                param: index,
                automated: d.curves.iter().any(|c| c.id as usize == index),
                display: DisplayRange::new(&plan, &plan.outputs[output]),
            });
            if state.automation.len() != d.descs.len() {
                state.automation = ParamBlock::new(d.descs.len());
            }
        }
    }
    Ok(Some(Box::new(plan)))
}

pub(crate) fn advance(
    plan: &mut Plan,
    positions: &[i64],
    history: &PositionHistory,
    done: &[TrackRt],
    layer: bool,
) {
    // Clocks run at the common timeline. A follower advances once per actual
    // post-fader frame and stamps that envelope with its source's delayed time.
    let mut remaining = if plan.advanced == 0 { positions } else { &[] };
    plan.advanced |= 1;
    while let Some(&start) = remaining.first() {
        let count = super::span(start, remaining.len());
        for &at in &remaining[..count] {
            plan.push(at, &[]);
        }
        remaining = &remaining[count..];
    }
    for (i, s) in plan.states.iter_mut().enumerate() {
        let mask = 2u16 << i;
        if plan.advanced & mask != 0 {
            continue;
        }
        let Some((index, delay, _)) = s.input else {
            continue;
        };
        let (Some(track), Some(follower)) = (done.get(index), s.follower.as_mut()) else {
            continue;
        };
        plan.advanced |= mask;
        for ((&at, &left), &right) in history
            .delayed(delay, positions)
            .zip(&track.l)
            .zip(&track.r)
        {
            let sample = if at < 0 {
                super::EMPTY
            } else {
                Sample {
                    at,
                    value: follower.push([left, right]),
                }
            };
            s.cursor = (s.cursor + 1) % s.history.len();
            s.history[s.cursor] = sample;
        }
    }
    // The group always follows all its lanes, closing this render span.
    if !layer {
        plan.advanced = 0;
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
    pub fn apply(
        &self,
        info: &DeviceInfo,
        at: i64,
        suffix: usize,
        previous: Option<&ConstantTempoMap>,
    ) {
        for binding in &info.modulation {
            if let Some(m) = binding.mapping {
                let base = binding
                    .playback
                    .as_ref()
                    .filter(|_| at >= 0)
                    .map_or(m.manual, |p| p.value(at, previous, suffix == 0));
                let x = match self
                    .plan
                    .and_then(|plan| plan.write(binding.output, info.arrival + suffix, at, base))
                {
                    Some(Write::Plain(x)) => x,
                    _ => base,
                };
                let value = m.control.resolve(&info.descs[binding.param], &[x; 8]);
                self.scratch.set(binding.param, value);
                continue;
            }
            let Some(plan) = self.plan else { continue };
            // Flow overwrote a lane in this frame. A manual value must always
            // be read from the actual controls, never the previous result.
            let base = if binding.automated && at >= 0 {
                self.scratch.get(binding.param)
            } else {
                info.params.get(binding.param)
            };
            let target = match plan.write(binding.output, info.arrival + suffix, at, base) {
                Some(Write::Plain(value)) => Some(value),
                _ => None,
            };
            self.scratch.set(binding.param, target.unwrap_or(base));
            if suffix == 0
                && at >= 0
                && let Some(range) = &binding.display
            {
                range.publish(base, target);
            }
        }
    }
}
