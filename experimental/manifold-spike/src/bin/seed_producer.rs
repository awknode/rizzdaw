//! Standalone Manifold Level 3.5 seeded differential producer speaking the
//! `tools/renderer_lab/seed_suite.py` external producer protocol (`static` and
//! `live` modes).
//!
//! Runs every track, bus, send, sidechain key, automated builtin, Forge voice
//! (written score + live polyphonic MIDI), tap capture, and per-edge PDC
//! directly inside `manifold-core::ExecutionPlan` using lifted `CustomNode`s —
//! never routing back through `rizz-engine::OfflineRenderer` or `Engine`.
//!
//! Invocation (no shell):
//!   seed_producer <MODE> <ABS_PLAN_JSON> <ABS_SESSION_RIZZ_JSON> <ABS_DIRECTORY>
//!
//! Exit codes:
//!   0  — success (empty stderr)
//!   77 — unsupported input feature (diagnostic on stderr, never emulated)
//!   2  — invalid arguments or I/O error

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};

use manifold_core::events::{EventKind, TimedEvent};
use manifold_core::graph::{
    CompileLimits, Connection, ExecutionPlan, GraphDescription, GraphError, NodeId, NodeKind,
    NodeSpec,
};
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, NodeCapabilities, NodeRegistry,
};
use rizz_core::processor::{ParamBlock, Processor};
use rizz_core::time::{ConstantTempoMap, Samples, TempoBpm, Ticks, TimeMap};
use rizz_core::{
    BuiltinKind, DeviceId, DeviceKind, DeviceSlot, Document, MediaRef, NativeInstrumentSlot,
    ParamValues, Track, TrackId,
};
use rizz_dsp::{BypassState, db_to_lin};
use rizz_engine::automation::{
    Lanes as EffectLanes, Parameter as EffectParam, Point as EffectPoint, Shape as EffectShape,
};
use rizz_engine::forge_node::ForgeNode;
use rizz_engine::forge_patch::RecipeBanks;
use rizz_engine::forge_print::BoundSource;
use rizz_engine::forge_studio::{self, StudioInstrument};
use rizz_engine::mix::v2::{DeviceKey, Patch as MixPatch, Role as MixRole, Tap as MixTap};
use rizz_engine::{MediaBuffer, MediaCacheProvider, MediaProvider, pan_gains};
use rizz_manifold_spike::nodes::{DEVICE_PARAM_ENABLED, MasterOutFactory, volume_to_linear};
use rizz_media::{MediaCache, decode_file};
use rizz_persist::{ParamCodec, open_project};
use serde_json::{Value, json};

const EXPECTED_SCHEMA: &str = "rizz-seeded-graph/v1";
const EXPECTED_RATE: u32 = 48_000;
const MAX_CLOCK_CHUNK: usize = 512;
const HISTORY_LEN: usize = 2048;
const RES_TAP_FULL_L: u32 = 2;
const RES_TAP_FULL_R: u32 = 3;

const MASTER_OUT_NODE_ID: NodeId = 0x1000_0000_0000_0001;
const GRAPH_OUTPUT_NODE_ID: NodeId = 0x1000_0000_0000_0002;
const SILENCE_INPUT_NODE_ID: NodeId = 0x1000_0000_0000_0003;

fn stable_node_id(tag: u64, key: &impl Hash) -> NodeId {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    tag.hash(&mut h);
    key.hash(&mut h);
    let raw = h.finish() & 0x00FF_FFFF_FFFF_FFFF;
    (tag << 56) | raw.max(1)
}

fn track_source_node_id(id: TrackId) -> NodeId {
    stable_node_id(1, &id)
}
fn track_strip_node_id(id: TrackId) -> NodeId {
    stable_node_id(2, &id)
}
fn device_node_id(id: DeviceId) -> NodeId {
    stable_node_id(3, &id)
}
fn track_mix_node_id(id: TrackId) -> NodeId {
    stable_node_id(4, &id)
}
fn forge_node_id(slot_id: DeviceId) -> NodeId {
    stable_node_id(5, &slot_id)
}
fn post_tap_node_id(track_id: TrackId) -> NodeId {
    stable_node_id(6, &track_id)
}
fn stem_tap_node_id(track_id: TrackId) -> NodeId {
    stable_node_id(7, &track_id)
}

enum RunErr {
    Unsupported(String),
    Invalid(String),
}

// =========================================================================
// Minimal SHA-256 (matching compare.py / seed_suite.py byte-for-byte)
// =========================================================================

fn sha256_bytes(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let total_bits = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&total_bits.to_be_bytes());
    let (chunks, _) = padded.as_chunks::<64>();
    for chunk in chunks {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut hex = String::with_capacity(64);
    for word in h {
        hex.push_str(&format!("{word:08x}"));
    }
    hex
}

fn interleaved_f32le(l: &[f32], r: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(l.len() * 8);
    for (&sl, &sr) in l.iter().zip(r) {
        out.extend_from_slice(&sl.to_le_bytes());
        out.extend_from_slice(&sr.to_le_bytes());
    }
    out
}

// =========================================================================
// Lock-free shared transport clock & compensated PositionHistory
// =========================================================================

struct SeedClock {
    positions: Box<[AtomicI64]>,
    chunk_len: AtomicUsize,
    tempo_bpm_bits: AtomicU64,
    stopped_at: AtomicI64,
    history_pos: Box<[AtomicI64]>,
    history_tempo: Box<[AtomicU64]>,
    history_head: AtomicUsize,
    history_valid: AtomicUsize,
}

impl SeedClock {
    fn new(initial_bpm: f64) -> Self {
        let bpm_bits = initial_bpm.to_bits();
        Self {
            positions: (0..MAX_CLOCK_CHUNK).map(|_| AtomicI64::new(-1)).collect(),
            chunk_len: AtomicUsize::new(0),
            tempo_bpm_bits: AtomicU64::new(bpm_bits),
            stopped_at: AtomicI64::new(0),
            history_pos: (0..HISTORY_LEN).map(|_| AtomicI64::new(-1)).collect(),
            history_tempo: (0..HISTORY_LEN).map(|_| AtomicU64::new(bpm_bits)).collect(),
            history_head: AtomicUsize::new(0),
            history_valid: AtomicUsize::new(0),
        }
    }

    fn set_chunk(&self, positions: &[i64], tempo_bpm: f64) {
        let n = positions.len().min(self.positions.len());
        for (slot, &pos) in self.positions[..n].iter().zip(positions) {
            slot.store(pos, Ordering::Relaxed);
        }
        self.chunk_len.store(n, Ordering::Relaxed);
        self.tempo_bpm_bits
            .store(tempo_bpm.to_bits(), Ordering::Relaxed);
    }

    fn current_tempo(&self) -> f64 {
        f64::from_bits(self.tempo_bpm_bits.load(Ordering::Relaxed))
    }

    #[inline]
    fn chunk_pos(&self, i: usize) -> i64 {
        self.positions[i].load(Ordering::Relaxed)
    }

    /// Position and tempo at `delay` frames before sample `i` in the current chunk
    /// (matching `rizz_engine::rt::PositionHistory::clocked`).
    #[inline]
    fn delayed(&self, delay: usize, i: usize) -> (i64, f64) {
        if i >= delay {
            return (self.chunk_pos(i - delay), self.current_tempo());
        }
        let age = delay - i; // 1-based age into recorded history
        let valid = self.history_valid.load(Ordering::Relaxed);
        if age > valid || age > HISTORY_LEN {
            return (-1, self.current_tempo());
        }
        let head = self.history_head.load(Ordering::Relaxed);
        let idx = (head + HISTORY_LEN - age) % HISTORY_LEN;
        (
            self.history_pos[idx].load(Ordering::Relaxed),
            f64::from_bits(self.history_tempo[idx].load(Ordering::Relaxed)),
        )
    }

    fn record_history(&self, count: usize) {
        let n = count.min(self.chunk_len.load(Ordering::Relaxed));
        let bpm_bits = self.tempo_bpm_bits.load(Ordering::Relaxed);
        let mut head = self.history_head.load(Ordering::Relaxed);
        let mut valid = self.history_valid.load(Ordering::Relaxed);
        for i in 0..n {
            let pos = self.positions[i].load(Ordering::Relaxed);
            self.history_pos[head].store(pos, Ordering::Relaxed);
            self.history_tempo[head].store(bpm_bits, Ordering::Relaxed);
            head = (head + 1) % HISTORY_LEN;
            valid = HISTORY_LEN.min(valid + 1);
        }
        self.history_head.store(head, Ordering::Relaxed);
        self.history_valid.store(valid, Ordering::Relaxed);
    }
}

// =========================================================================
// Lifted CustomNodes for seeded graphs
// =========================================================================

struct PreparedPcmClip {
    start: i64,
    end: i64,
    source_offset: usize,
    gain: f32,
    fade_in: i64,
    fade_out: i64,
    buffer: Arc<dyn MediaBuffer>,
}

struct SeedPcmSourceNode {
    clips: Arc<[PreparedPcmClip]>,
    clock: Arc<SeedClock>,
}

impl CustomNode for SeedPcmSourceNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        out_l[..frames].fill(0.0);
        out_r[..frames].fill(0.0);
        for clip in self.clips.iter() {
            let src_l = clip.buffer.channel(0);
            let src_r = if clip.buffer.channel_count() >= 2 {
                clip.buffer.channel(1)
            } else {
                src_l
            };
            for i in 0..frames {
                let pos = self.clock.chunk_pos(i);
                if pos < clip.start || pos >= clip.end {
                    continue;
                }
                let rel = (pos - clip.start) as usize;
                let src_idx = clip.source_offset + rel;
                if src_idx >= src_l.len() {
                    continue;
                }
                let mut g = clip.gain;
                let local = pos - clip.start;
                if clip.fade_in > 0 && local < clip.fade_in {
                    g *= (local as f64 / clip.fade_in as f64) as f32;
                }
                let rem = clip.end - pos;
                if clip.fade_out > 0 && rem < clip.fade_out {
                    g *= (rem as f64 / clip.fade_out as f64) as f32;
                }
                out_l[i] += src_l[src_idx] * g;
                out_r[i] += src_r[src_idx] * g;
            }
        }
    }
    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }
    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }
}

struct SeedPcmSourceFactory {
    spec: CustomNodeSpec,
    clips_by_track: Arc<HashMap<u32, Arc<[PreparedPcmClip]>>>,
    clock: Arc<SeedClock>,
}

impl SeedPcmSourceFactory {
    fn new(
        clips_by_track: Arc<HashMap<u32, Arc<[PreparedPcmClip]>>>,
        clock: Arc<SeedClock>,
    ) -> Self {
        Self {
            spec: CustomNodeSpec {
                type_id: "rizz/seed/pcm-source".into(),
                display_name: "Rizz Seed PCM Source".into(),
                version: "1.0.0".into(),
                inputs: vec![],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: vec![],
            },
            clips_by_track,
            clock,
        }
    }
    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for SeedPcmSourceFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        _sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let track_idx = config.get("track").unwrap_or(0.0).round() as u32;
        let clips = self
            .clips_by_track
            .get(&track_idx)
            .cloned()
            .unwrap_or_else(|| Arc::from([]));
        Ok(Box::new(SeedPcmSourceNode {
            clips,
            clock: Arc::clone(&self.clock),
        }))
    }
}

/// Forge instrument track node: renders BOTH written score (`ForgeNode`) AND
/// live polyphonic MIDI (`StudioInstrument`, receiving `EventKind::{NoteOnId,
/// NoteOffId, ControlChange(64), PitchBend, ChannelPressure, AllNotesOff, Panic}`),
/// transferring both click-free across live graph swaps.
struct SeedForgeTrackNode {
    slot_id: DeviceId,
    score: ForgeNode,
    live_inst: Option<StudioInstrument>,
    clock: Arc<SeedClock>,
    pos_buf: Vec<i64>,
    live_l: Vec<f32>,
    live_r: Vec<f32>,
    pending_events: Vec<forge_studio::Event>,
    tempo_bpm: f64,
    latency: usize,
}

impl CustomNode for SeedForgeTrackNode {
    fn send_event(&mut self, event: EventKind) {
        let Some(mapped) = (match event {
            EventKind::NoteOnId {
                channel,
                note,
                note_id,
                velocity,
            } => Some(forge_studio::Event::NoteOn {
                sample: 0,
                channel,
                pitch: note,
                note_id,
                velocity,
            }),
            EventKind::NoteOffId {
                channel,
                note,
                note_id,
            } => Some(forge_studio::Event::NoteOff {
                sample: 0,
                channel,
                pitch: note,
                note_id,
            }),
            EventKind::ControlChange {
                controller: 64,
                value,
                ..
            } => Some(forge_studio::Event::Sustain {
                sample: 0,
                on: value >= 64,
            }),
            EventKind::ControlChange {
                controller: 1,
                value,
                ..
            } => Some(forge_studio::Event::Wheel {
                sample: 0,
                value: f32::from(value) / 127.0,
            }),
            EventKind::PitchBend { value, .. } => Some(forge_studio::Event::Bend {
                sample: 0,
                value: (f32::from(value) - 8192.0) / 8192.0,
            }),
            EventKind::ChannelPressure { pressure, .. } => Some(forge_studio::Event::Pressure {
                sample: 0,
                value: f32::from(pressure) / 127.0,
            }),
            EventKind::AllNotesOff => Some(forge_studio::Event::AllNotesOff { sample: 0 }),
            EventKind::Panic => Some(forge_studio::Event::Panic { sample: 0 }),
            _ => None,
        }) else {
            return;
        };
        if self.pending_events.len() < self.pending_events.capacity() {
            self.pending_events.push(mapped);
        }
    }

    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            self.pending_events.clear();
            return;
        };
        for i in 0..frames {
            self.pos_buf[i] = self.clock.chunk_pos(i);
        }
        self.score.render(
            &self.pos_buf[..frames],
            &mut out_l[..frames],
            &mut out_r[..frames],
        );

        if let Some(live) = &mut self.live_inst {
            let stopped_at = self.clock.stopped_at.load(Ordering::Relaxed);
            self.live_l[..frames].fill(0.0);
            self.live_r[..frames].fill(0.0);
            let _ = live.process_following(
                &self.pending_events,
                &self.pos_buf[..frames],
                stopped_at,
                &mut self.live_l[..frames],
                &mut self.live_r[..frames],
            );
            for i in 0..frames {
                let l = out_l[i] + self.live_l[i];
                let r = out_r[i] + self.live_r[i];
                out_l[i] = if l.is_finite() { l } else { 0.0 };
                out_r[i] = if r.is_finite() { r } else { 0.0 };
            }
        }
        self.pending_events.clear();
    }

    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }
    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }
    fn latency_samples(&self) -> usize {
        self.latency
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        if prev.slot_id != self.slot_id {
            return false;
        }
        let _ = self.score.transfer_from(&mut prev.score);
        if let (Some(new_live), Some(old_live)) = (&mut self.live_inst, &mut prev.live_inst) {
            std::mem::swap(new_live, old_live);
            if (self.tempo_bpm - prev.tempo_bpm).abs() > 1e-9 {
                let sample = self.clock.chunk_pos(0).max(0);
                if let Ok(tempo) = TempoBpm::new(self.tempo_bpm)
                    && let Ok(map) = ConstantTempoMap::new(tempo, EXPECTED_RATE)
                {
                    let ticks = map.samples_to_ticks(Samples(sample)).get();
                    new_live.set_transport(self.tempo_bpm, sample, ticks as f64 / 960.0);
                }
            }
        }
        true
    }
}

struct PreparedForgeEntry {
    slot_id: DeviceId,
    doc: Document,
    track: Track,
    slot: NativeInstrumentSlot,
    time_map: ConstantTempoMap,
    live_mode: bool,
}

struct SeedForgeFactory {
    spec: CustomNodeSpec,
    entries: Arc<HashMap<u32, PreparedForgeEntry>>,
    clock: Arc<SeedClock>,
}

impl SeedForgeFactory {
    fn new(entries: Arc<HashMap<u32, PreparedForgeEntry>>, clock: Arc<SeedClock>) -> Self {
        Self {
            spec: CustomNodeSpec {
                type_id: "rizz/seed/forge-track".into(),
                display_name: "Rizz Seed Forge Track".into(),
                version: "1.0.0".into(),
                inputs: vec![CustomPortSpec::midi("midi")],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: vec![],
            },
            entries,
            clock,
        }
    }
    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for SeedForgeFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_state: true,
            ..NodeCapabilities::NONE
        }
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let track_idx = config.get("track").unwrap_or(0.0).round() as u32;
        let entry = self
            .entries
            .get(&track_idx)
            .ok_or(GraphError::InvalidPreparation)?;
        let mut banks = RecipeBanks::default();
        let (patch, notes) = BoundSource::live_midi(
            &entry.doc,
            &entry.track,
            &entry.slot,
            &entry.time_map,
            &mut banks,
        )
        .map_err(|_| GraphError::InvalidPreparation)?;
        let score = ForgeNode::prepare(entry.time_map, patch, &notes)
            .map_err(|_| GraphError::InvalidPreparation)?;
        let latency = score.latency_frames() as usize;
        let live_inst = if entry.live_mode {
            Some(
                StudioInstrument::prepare_following(
                    &entry.track,
                    sr.round() as u32,
                    max_frames.max(64),
                    entry.time_map.tempo().get(),
                )
                .map_err(|_| GraphError::InvalidPreparation)?,
            )
        } else {
            None
        };
        Ok(Box::new(SeedForgeTrackNode {
            slot_id: entry.slot_id,
            score,
            live_inst,
            clock: Arc::clone(&self.clock),
            pos_buf: vec![0; max_frames.max(64)],
            live_l: vec![0.0; max_frames.max(64)],
            live_r: vec![0.0; max_frames.max(64)],
            pending_events: Vec::with_capacity(forge_studio::MAX_EVENTS),
            tempo_bpm: entry.time_map.tempo().get(),
            latency,
        }))
    }
}

// =========================================================================
// Automated builtin device node (`org.rizzdaw.effect-lanes` + sidechain + bypass)
// =========================================================================

#[derive(Clone)]
struct CompiledEffectCurve {
    param_idx: usize,
    points_ticks: Vec<EffectPoint>,
    points_samples: Vec<EffectPoint>,
    plan_tempo: f64,
}

impl CompiledEffectCurve {
    fn evaluate_at(&self, at: i64, sample_tempo: f64) -> f32 {
        let eval_points = |pts: &[EffectPoint], map_fn: &dyn Fn(i64) -> i64| -> f64 {
            let i = pts.partition_point(|p| map_fn(p.tick) <= at);
            let Some(a) = pts.get(i.saturating_sub(1)) else {
                return 0.0;
            };
            let Some(b) = pts.get(i) else {
                return a.value;
            };
            if i == 0 || a.shape == EffectShape::Step {
                return a.value;
            }
            let start = map_fn(a.tick);
            let end = map_fn(b.tick);
            if end <= start {
                return a.value;
            }
            let mut t = (at - start) as f64 / (end - start) as f64;
            if a.shape == EffectShape::Curved {
                t = t * t * (3.0 - 2.0 * t);
            }
            a.value * (1.0 - t) + b.value * t
        };
        if (sample_tempo - self.plan_tempo).abs() > 1e-9
            && let Ok(bpm) = TempoBpm::new(sample_tempo)
            && let Ok(map) = ConstantTempoMap::new(bpm, EXPECTED_RATE)
        {
            eval_points(&self.points_ticks, &|tick| {
                map.ticks_to_samples(Ticks(tick)).get()
            }) as f32
        } else {
            eval_points(&self.points_samples, &|s| s) as f32
        }
    }
}

struct SeedBuiltinNode {
    device_id: DeviceId,
    kind: BuiltinKind,
    proc: Box<dyn Processor>,
    base_params: ParamBlock,
    scratch_params: ParamBlock,
    curves: Vec<CompiledEffectCurve>,
    bypass: BypassState,
    enabled: bool,
    latency: usize,
    arrival_delay: usize,
    clock: Arc<SeedClock>,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
}

impl CustomNode for SeedBuiltinNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let input = ctx.input_audio(0);
        let sidechain = ctx.input_audio(1);
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        if let Some([in_l, in_r]) = input {
            self.scratch_l[..frames].copy_from_slice(&in_l[..frames]);
            self.scratch_r[..frames].copy_from_slice(&in_r[..frames]);
        } else {
            self.scratch_l[..frames].fill(0.0);
            self.scratch_r[..frames].fill(0.0);
        }
        let l = &mut self.scratch_l[..frames];
        let r = &mut self.scratch_r[..frames];
        let key = sidechain.map(|[kl, kr]| (&kl[..frames], &kr[..frames]));

        let proc = &mut self.proc;
        let base_params = &self.base_params;
        let scratch_params = &self.scratch_params;
        let curves = &self.curves;
        let clock = &self.clock;
        let arrival = self.arrival_delay;

        self.bypass.process(self.enabled, l, r, |l, r| {
            if curves.is_empty() {
                if let Some(k) = key {
                    proc.process_with_key(l, r, frames, base_params, Some(k));
                } else {
                    proc.process(l, r, frames, base_params);
                }
            } else {
                for idx in 0..base_params.len() {
                    scratch_params.set(idx, base_params.get(idx));
                }
                for i in 0..frames {
                    let (at, tempo) = clock.delayed(arrival, i);
                    if at >= 0 {
                        for c in curves {
                            scratch_params.set(c.param_idx, c.evaluate_at(at, tempo));
                        }
                    }
                    let ls = std::slice::from_mut(&mut l[i]);
                    let rs = std::slice::from_mut(&mut r[i]);
                    if let Some((ka, kb)) = key {
                        proc.process_with_key(
                            ls,
                            rs,
                            1,
                            scratch_params,
                            Some((&ka[i..=i], &kb[i..=i])),
                        );
                    } else {
                        proc.process(ls, rs, 1, scratch_params);
                    }
                }
            }
            for s in l.iter_mut().chain(r.iter_mut()) {
                if !s.is_finite() {
                    *s = 0.0;
                }
            }
        });

        out_l[..frames].copy_from_slice(l);
        out_r[..frames].copy_from_slice(r);
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        if id == DEVICE_PARAM_ENABLED {
            self.enabled = value >= 0.5;
            return true;
        }
        let idx = id as usize;
        if idx >= self.base_params.len() {
            return false;
        }
        self.base_params.set(idx, value);
        true
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        if id == DEVICE_PARAM_ENABLED {
            return Some(if self.enabled { 1.0 } else { 0.0 });
        }
        let idx = id as usize;
        (idx < self.base_params.len()).then(|| self.base_params.get(idx))
    }

    fn latency_samples(&self) -> usize {
        self.latency
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        if prev.device_id != self.device_id
            || prev.kind != self.kind
            || prev.latency != self.latency
        {
            return false;
        }
        std::mem::swap(&mut self.proc, &mut prev.proc);
        std::mem::swap(&mut self.bypass, &mut prev.bypass);
        true
    }
}

struct PreparedBuiltinEntry {
    device_id: DeviceId,
    kind: BuiltinKind,
    enabled: bool,
    params: ParamValues,
    curves: Vec<CompiledEffectCurve>,
    arrival_delay: usize,
}

struct SeedBuiltinFactory {
    spec: CustomNodeSpec,
    entries: Arc<HashMap<u32, PreparedBuiltinEntry>>,
    clock: Arc<SeedClock>,
}

impl SeedBuiltinFactory {
    fn new(entries: Arc<HashMap<u32, PreparedBuiltinEntry>>, clock: Arc<SeedClock>) -> Self {
        Self {
            spec: CustomNodeSpec {
                type_id: "rizz/seed/builtin".into(),
                display_name: "Rizz Seed Builtin".into(),
                version: "1.0.0".into(),
                inputs: vec![
                    CustomPortSpec::audio("in"),
                    CustomPortSpec::audio("sidechain"),
                ],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: vec![CustomParamSpec::float(
                    DEVICE_PARAM_ENABLED,
                    "enabled",
                    "Enabled",
                    0.0,
                    1.0,
                    1.0,
                    "",
                )],
            },
            entries,
            clock,
        }
    }
    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for SeedBuiltinFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_state: true,
            ..NodeCapabilities::NONE
        }
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let idx = config.get("slot").unwrap_or(0.0).round() as u32;
        let entry = self
            .entries
            .get(&idx)
            .ok_or(GraphError::InvalidPreparation)?;
        let mut proc =
            rizz_dsp::create_builtin(entry.kind).map_err(|_| GraphError::InvalidPreparation)?;
        let descs = proc.params();
        let base_params = ParamBlock::from_values(descs, &entry.params);
        let scratch_params = ParamBlock::from_values(descs, &entry.params);
        proc.set_sample_rate(sr.round() as u32, max_frames);
        let latency_u32 = proc.latency_samples();
        let latency = latency_u32 as usize;
        let bypass = BypassState::new(latency_u32);
        Ok(Box::new(SeedBuiltinNode {
            device_id: entry.device_id,
            kind: entry.kind,
            proc,
            base_params,
            scratch_params,
            curves: entry.curves.clone(),
            bypass,
            enabled: entry.enabled,
            latency,
            arrival_delay: entry.arrival_delay,
            clock: Arc::clone(&self.clock),
            scratch_l: vec![0.0; max_frames.max(64)],
            scratch_r: vec![0.0; max_frames.max(64)],
        }))
    }
}

// =========================================================================
// Mix channel automation (volume / pan lanes on tracks & buses)
// =========================================================================

#[derive(Clone)]
struct MixLane {
    points_ticks: Vec<(i64, f32)>,
    points_samples: Vec<(i64, f32)>,
    plan_tempo: f64,
    default: f32,
}

impl MixLane {
    fn from_points(pts: &[rizz_engine::mix::Point], map: ConstantTempoMap, default: f32) -> Self {
        let mut points_ticks: Vec<(i64, f32)> = pts.iter().map(|p| (p.tick, p.value)).collect();
        points_ticks.sort_by_key(|&(t, _)| t);
        let points_samples: Vec<(i64, f32)> = points_ticks
            .iter()
            .map(|&(t, v)| (map.ticks_to_samples(Ticks(t)).get(), v))
            .collect();
        Self {
            points_ticks,
            points_samples,
            plan_tempo: map.tempo().get(),
            default,
        }
    }

    fn eval(&self, at: i64, tempo: f64) -> f32 {
        if self.points_ticks.is_empty() || at < 0 {
            return self.default;
        }
        let interp = |pts: &[(i64, f32)], x_of: &dyn Fn(i64) -> i64| -> f32 {
            let i = pts.partition_point(|&(t, _)| x_of(t) <= at);
            if i == 0 {
                return pts[0].1;
            }
            if i >= pts.len() {
                return pts[pts.len() - 1].1;
            }
            let (t0, v0) = pts[i - 1];
            let (t1, v1) = pts[i];
            let x0 = x_of(t0);
            let x1 = x_of(t1);
            if x1 <= x0 {
                return v0;
            }
            v0 + (v1 - v0) * ((at - x0) as f32 / (x1 - x0) as f32)
        };
        if (tempo - self.plan_tempo).abs() > 1e-9
            && let Ok(bpm) = TempoBpm::new(tempo)
            && let Ok(map) = ConstantTempoMap::new(bpm, EXPECTED_RATE)
        {
            interp(&self.points_ticks, &|t| {
                map.ticks_to_samples(Ticks(t)).get()
            })
        } else {
            interp(&self.points_samples, &|s| s)
        }
    }
}

struct SeedMixLaneNode {
    volume: MixLane,
    pan: MixLane,
    departure_delay: usize,
    clock: Arc<SeedClock>,
}

impl CustomNode for SeedMixLaneNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let input = ctx.input_audio(0);
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        for i in 0..frames {
            let (in_l, in_r) = input.as_ref().map_or((0.0, 0.0), |[il, ir]| (il[i], ir[i]));
            let (at, tempo) = self.clock.delayed(self.departure_delay, i);
            let db = self.volume.eval(at, tempo);
            let gain = if db == 0.0 { 1.0 } else { db_to_lin(db) };
            let pan = self.pan.eval(at, tempo);
            let l = in_l * gain * (1.0 - pan.max(0.0));
            let r = in_r * gain * (1.0 + pan.min(0.0));
            out_l[i] = if l.is_finite() { l } else { 0.0 };
            out_r[i] = if r.is_finite() { r } else { 0.0 };
        }
    }
    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }
    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }
}

struct SeedMixLaneFactory {
    spec: CustomNodeSpec,
    lanes: Arc<HashMap<u32, (MixLane, MixLane, usize)>>,
    clock: Arc<SeedClock>,
}

impl SeedMixLaneFactory {
    fn new(lanes: Arc<HashMap<u32, (MixLane, MixLane, usize)>>, clock: Arc<SeedClock>) -> Self {
        Self {
            spec: CustomNodeSpec {
                type_id: "rizz/seed/mix-lane".into(),
                display_name: "Rizz Seed Mix Lane".into(),
                version: "1.0.0".into(),
                inputs: vec![CustomPortSpec::audio("in")],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: vec![],
            },
            lanes,
            clock,
        }
    }
    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for SeedMixLaneFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        _sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let idx = config.get("track").unwrap_or(0.0).round() as u32;
        let (volume, pan, departure_delay) = self
            .lanes
            .get(&idx)
            .cloned()
            .ok_or(GraphError::InvalidPreparation)?;
        Ok(Box::new(SeedMixLaneNode {
            volume,
            pan,
            departure_delay,
            clock: Arc::clone(&self.clock),
        }))
    }
}

// =========================================================================
// Track strip (Track pan law vs Bus unity-center balance)
// =========================================================================

struct SeedStripNode {
    gain: f32,
    pan_l: f32,
    pan_r: f32,
}

impl CustomNode for SeedStripNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let input = ctx.input_audio(0);
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        if let Some([in_l, in_r]) = input {
            for i in 0..frames {
                out_l[i] = in_l[i] * self.gain * self.pan_l;
                out_r[i] = in_r[i] * self.gain * self.pan_r;
            }
        } else {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
        }
    }
    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }
    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }
}

struct SeedStripFactory {
    spec: CustomNodeSpec,
}

impl SeedStripFactory {
    fn new() -> Self {
        Self {
            spec: CustomNodeSpec {
                type_id: "rizz/seed/track-strip".into(),
                display_name: "Rizz Seed Track Strip".into(),
                version: "1.0.0".into(),
                inputs: vec![CustomPortSpec::audio("in")],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: vec![],
            },
        }
    }
    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for SeedStripFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        _sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let vol_db = config.get_f32("volume_db").unwrap_or(0.0);
        let pan = config.get_f32("pan").unwrap_or(0.0);
        let audible = config.get("audible").is_none_or(|v| v >= 0.5);
        let is_bus = config.get("is_bus").is_some_and(|v| v >= 0.5);
        let g = if audible {
            volume_to_linear(vol_db)
        } else {
            0.0
        };
        let (pl, pr) = if is_bus {
            (1.0 - pan.max(0.0), 1.0 + pan.min(0.0))
        } else {
            pan_gains(pan)
        };
        Ok(Box::new(SeedStripNode {
            gain: g,
            pan_l: pl,
            pan_r: pr,
        }))
    }
}

// =========================================================================
// Static tap capture nodes (raw post-fader + PDC-aligned stem sink)
// =========================================================================

struct TapCaptureNode {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
}

impl CustomNode for TapCaptureNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let input = ctx.input_audio(0);
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            if let Some([in_l, in_r]) = input {
                out_l[..frames].copy_from_slice(&in_l[..frames]);
                out_r[..frames].copy_from_slice(&in_r[..frames]);
                let end = (self.write + frames).min(self.buf_l.len());
                let n = end.saturating_sub(self.write);
                self.buf_l[self.write..end].copy_from_slice(&in_l[..n]);
                self.buf_r[self.write..end].copy_from_slice(&in_r[..n]);
                self.write = end;
            } else {
                out_l[..frames].fill(0.0);
                out_r[..frames].fill(0.0);
            }
        }
    }
    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }
    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }
    fn export_resource(
        &self,
        slot: u32,
        _kind: u32,
        offset: u32,
        _meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        let src = match slot {
            RES_TAP_FULL_L => &self.buf_l,
            RES_TAP_FULL_R => &self.buf_r,
            _ => return None,
        };
        let off = offset as usize;
        let avail = self.write.saturating_sub(off);
        let n = avail.min(data_out.len());
        data_out[..n].copy_from_slice(&src[off..off + n]);
        Some((0, n))
    }
}

struct TapCaptureFactory {
    spec: CustomNodeSpec,
    total_frames: usize,
}

impl TapCaptureFactory {
    fn new(total_frames: usize) -> Self {
        Self {
            spec: CustomNodeSpec {
                type_id: "rizz/seed/tap-capture".into(),
                display_name: "Rizz Seed Tap Capture".into(),
                version: "1.0.0".into(),
                inputs: vec![CustomPortSpec::audio("in")],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: vec![],
            },
            total_frames,
        }
    }
    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for TapCaptureFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(TapCaptureNode {
            buf_l: vec![0.0; self.total_frames],
            buf_r: vec![0.0; self.total_frames],
            write: 0,
        }))
    }
}

/// Always-active stem capture sink applying exact `remaining_frames` PDC delay
/// inside the single `ExecutionPlan` pass.
struct StemDelayCaptureNode {
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    delay_pos: usize,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
}

impl CustomNode for StemDelayCaptureNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let input = ctx.input_audio(0);
        let dlen = self.delay_l.len();
        for i in 0..frames {
            let (in_l, in_r) = input.as_ref().map_or((0.0, 0.0), |[il, ir]| (il[i], ir[i]));
            let (out_l, out_r) = if dlen == 0 {
                (in_l, in_r)
            } else {
                let dl = self.delay_l[self.delay_pos];
                let dr = self.delay_r[self.delay_pos];
                self.delay_l[self.delay_pos] = in_l;
                self.delay_r[self.delay_pos] = in_r;
                self.delay_pos = (self.delay_pos + 1) % dlen;
                (dl, dr)
            };
            if self.write < self.buf_l.len() {
                self.buf_l[self.write] = out_l;
                self.buf_r[self.write] = out_r;
                self.write += 1;
            }
        }
    }
    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }
    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }
    fn export_resource(
        &self,
        slot: u32,
        _kind: u32,
        offset: u32,
        _meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        let src = match slot {
            RES_TAP_FULL_L => &self.buf_l,
            RES_TAP_FULL_R => &self.buf_r,
            _ => return None,
        };
        let off = offset as usize;
        let avail = self.write.saturating_sub(off);
        let n = avail.min(data_out.len());
        data_out[..n].copy_from_slice(&src[off..off + n]);
        Some((0, n))
    }
}

struct StemDelayCaptureFactory {
    spec: CustomNodeSpec,
    total_frames: usize,
}

impl StemDelayCaptureFactory {
    fn new(total_frames: usize) -> Self {
        Self {
            spec: CustomNodeSpec {
                type_id: "rizz/seed/stem-delay-capture".into(),
                display_name: "Rizz Seed Stem Delay Capture".into(),
                version: "1.0.0".into(),
                inputs: vec![CustomPortSpec::audio("in")],
                outputs: vec![],
                parameters: vec![],
            },
            total_frames,
        }
    }
    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for StemDelayCaptureFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn always_active(&self) -> bool {
        true
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        _sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let delay = config.get("delay").unwrap_or(0.0).max(0.0).round() as usize;
        Ok(Box::new(StemDelayCaptureNode {
            delay_l: vec![0.0; delay],
            delay_r: vec![0.0; delay],
            delay_pos: 0,
            buf_l: vec![0.0; self.total_frames],
            buf_r: vec![0.0; self.total_frames],
            write: 0,
        }))
    }
}

fn export_tap(
    plan: &ExecutionPlan,
    node_id: NodeId,
    total_frames: usize,
) -> Result<(Vec<f32>, Vec<f32>), RunErr> {
    let mut l = vec![0.0f32; total_frames];
    let mut r = vec![0.0f32; total_frames];
    let mut meta = [0.0f32; 4];
    let (_, nl) = plan
        .export_node_resource(node_id, RES_TAP_FULL_L, 0, 0, &mut meta, &mut l)
        .ok_or_else(|| RunErr::Invalid(format!("failed to export tap L for node {node_id}")))?;
    let (_, nr) = plan
        .export_node_resource(node_id, RES_TAP_FULL_R, 0, 0, &mut meta, &mut r)
        .ok_or_else(|| RunErr::Invalid(format!("failed to export tap R for node {node_id}")))?;
    if nl != total_frames || nr != total_frames {
        return Err(RunErr::Invalid(format!(
            "short tap export for node {node_id}: got ({nl}, {nr}), expected {total_frames}"
        )));
    }
    Ok((l, r))
}

// =========================================================================
// Graph compilation from rizz_core::Document -> manifold-core::ExecutionPlan
// =========================================================================

struct CompiledSeedGraph {
    plan: ExecutionPlan,
    forge_nodes: HashMap<DeviceId, NodeId>,
    post_tap_nodes: HashMap<String, NodeId>,
    stem_tap_nodes: HashMap<String, NodeId>,
    time_map: ConstantTempoMap,
}

struct GraphLatencies {
    track_departure: HashMap<TrackId, usize>,
    device_arrival: HashMap<DeviceId, usize>,
    total_latency: usize,
}

fn compute_track_latencies(doc: &Document, patches: &[MixPatch]) -> Result<GraphLatencies, RunErr> {
    // Topological latency propagation matching Manifold's DelayAligner rules
    // (keys join before consuming device; track departure = max incoming + sum device latencies).
    let mut device_lat: HashMap<DeviceId, usize> = HashMap::new();
    for track in doc.tracks() {
        for slot in track.devices() {
            match slot.kind() {
                DeviceKind::Builtin(kind) => {
                    if matches!(kind, BuiltinKind::Pump | BuiltinKind::AutoFilter) {
                        return Err(RunErr::Unsupported(format!(
                            "clocked builtin {kind:?} unsupported in seeded producer"
                        )));
                    }
                    let mut p = rizz_dsp::create_builtin(*kind)
                        .map_err(|e| RunErr::Unsupported(format!("builtin {kind:?}: {e}")))?;
                    p.set_sample_rate(EXPECTED_RATE, MAX_CLOCK_CHUNK);
                    device_lat.insert(slot.id(), p.latency_samples() as usize);
                }
                DeviceKind::Clap { .. } => {
                    return Err(RunErr::Unsupported(
                        "CLAP plugin unsupported in seeded producer".into(),
                    ));
                }
            }
        }
    }
    if !doc.master().devices().is_empty() {
        for slot in doc.master().devices() {
            if matches!(slot.kind(), DeviceKind::Clap { .. }) {
                return Err(RunErr::Unsupported("CLAP master plugin unsupported".into()));
            }
        }
    }

    let mut deps: HashMap<TrackId, BTreeSet<TrackId>> = HashMap::new();
    for t in doc.tracks() {
        deps.insert(t.id(), BTreeSet::new());
    }
    for (ti, t) in doc.tracks().iter().enumerate() {
        let p = &patches[ti];
        if let Some(dest) = p.output
            && let Some(set) = deps.get_mut(&dest)
        {
            set.insert(t.id());
        }
        for s in &p.sends {
            if let Some(set) = deps.get_mut(&s.target) {
                set.insert(t.id());
            }
        }
        for k in &p.device_keys {
            if let Some(set) = deps.get_mut(&t.id()) {
                set.insert(k.source);
            }
        }
    }

    // Kahn topological order
    let mut departure: HashMap<TrackId, usize> = HashMap::new();
    let mut device_arrival: HashMap<DeviceId, usize> = HashMap::new();
    let track_by_id: HashMap<TrackId, usize> = doc
        .tracks()
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id(), i))
        .collect();
    let mut remaining: BTreeSet<TrackId> = doc.tracks().iter().map(|t| t.id()).collect();
    while !remaining.is_empty() {
        let next = remaining
            .iter()
            .copied()
            .find(|id| deps[id].iter().all(|d| departure.contains_key(d)));
        let Some(tid) = next else {
            return Err(RunErr::Invalid("cycle in mix graph".into()));
        };
        remaining.remove(&tid);
        let ti = track_by_id[&tid];
        let track = &doc.tracks()[ti];
        let patch = &patches[ti];
        // Main + send arrival into track start
        let mut cur = 0usize;
        for (other_i, other_t) in doc.tracks().iter().enumerate() {
            let op = &patches[other_i];
            if op.output == Some(tid) || op.sends.iter().any(|s| s.target == tid) {
                cur = cur.max(departure[&other_t.id()]);
            }
        }
        for slot in track.devices() {
            for key in &patch.device_keys {
                if key.device == slot.id() {
                    cur = cur.max(departure[&key.source]);
                }
            }
            device_arrival.insert(slot.id(), cur);
            cur += device_lat.get(&slot.id()).copied().unwrap_or(0);
        }
        departure.insert(tid, cur);
    }
    let total = departure.values().copied().max().unwrap_or(0);
    Ok(GraphLatencies {
        track_departure: departure,
        device_arrival,
        total_latency: total,
    })
}

fn compiled_track_order(doc: &Document, patches: &[MixPatch]) -> Result<Vec<usize>, RunErr> {
    // Matches `rizz_engine::mix::Graph::build` Kahn topological order with
    // `BTreeSet<usize>` document-index tie-breaking over outputs, sends,
    // duck sidechains, and device keys so fan-in and master accumulation match
    // `render.rs` compiled track/input order bit-for-bit. Explicitly refuses
    // duplicate track IDs, invalid target roles, and dangling routes before
    // building edges (never silently drops via `filter_map`).
    let tracks = doc.tracks();
    let n = tracks.len();
    let ids: HashMap<TrackId, usize> = tracks
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id(), i))
        .collect();
    if ids.len() != n {
        return Err(RunErr::Invalid(
            "duplicate track ID in routing graph".into(),
        ));
    }
    let roles: Vec<MixRole> = patches.iter().map(|p| p.role).collect();
    let mut outgoing = vec![Vec::new(); n];
    let mut degree = vec![0usize; n];
    for (i, p) in patches.iter().enumerate() {
        p.validate_targets(|id| ids.get(&id).map(|&j| roles[j]))
            .map_err(|e| RunErr::Invalid(format!("invalid routing target: {e}")))?;
        if let Some(dest) = p.output {
            let Some(&j) = ids.get(&dest) else {
                return Err(RunErr::Invalid(format!(
                    "track `{}` has dangling output route {dest}",
                    tracks[i].name()
                )));
            };
            outgoing[i].push(j);
            degree[j] += 1;
        }
        for send in &p.sends {
            let Some(&j) = ids.get(&send.target) else {
                return Err(RunErr::Invalid(format!(
                    "track `{}` has dangling send target {}",
                    tracks[i].name(),
                    send.target
                )));
            };
            outgoing[i].push(j);
            degree[j] += 1;
        }
        if let Some(src) = p.duck_from {
            let Some(&j) = ids.get(&src) else {
                return Err(RunErr::Invalid(format!(
                    "track `{}` has dangling duck_from source {src}",
                    tracks[i].name()
                )));
            };
            outgoing[j].push(i);
            degree[i] += 1;
        }
        for key in &p.device_keys {
            let Some(&j) = ids.get(&key.source) else {
                return Err(RunErr::Invalid(format!(
                    "track `{}` has dangling device_key source {}",
                    tracks[i].name(),
                    key.source
                )));
            };
            outgoing[j].push(i);
            degree[i] += 1;
        }
    }
    let mut ready: BTreeSet<usize> = (0..n).filter(|&i| degree[i] == 0).collect();
    let mut order = Vec::with_capacity(n);
    while let Some(i) = ready.pop_first() {
        order.push(i);
        for &j in &outgoing[i] {
            degree[j] -= 1;
            if degree[j] == 0 {
                ready.insert(j);
            }
        }
    }
    if order.len() != n {
        return Err(RunErr::Invalid("cycle in mix graph".into()));
    }
    Ok(order)
}

#[allow(clippy::too_many_arguments)]
fn compile_seeded_graph(
    doc: &Document,
    media: &dyn MediaProvider,
    clock: Arc<SeedClock>,
    max_frames: usize,
    total_frames: usize,
    live_mode: bool,
    capture_post_names: &BTreeSet<String>,
    capture_stem_names: &BTreeSet<String>,
) -> Result<CompiledSeedGraph, RunErr> {
    let time_map = ConstantTempoMap::new(doc.tempo(), EXPECTED_RATE)
        .map_err(|e| RunErr::Invalid(format!("invalid tempo: {e}")))?;

    let mut patches: Vec<MixPatch> = Vec::with_capacity(doc.tracks().len());
    for track in doc.tracks() {
        let patch = MixPatch::read(track)
            .map_err(|e| RunErr::Unsupported(format!("mix patch on {}: {e}", track.name())))?;
        if patch.duck_from.is_some()
            || matches!(patch.role, MixRole::Echo | MixRole::Room)
            || !patch.cutoff.is_empty()
        {
            return Err(RunErr::Unsupported(format!(
                "unsupported mix channel feature (duck/echo/room/cutoff) on {}",
                track.name()
            )));
        }
        patches.push(patch);
    }

    let GraphLatencies {
        track_departure,
        device_arrival,
        total_latency,
    } = compute_track_latencies(doc, &patches)?;

    // Prepare PCM clips, Forge tracks, automated builtins, and mix lanes.
    let mut pcm_clips: HashMap<u32, Arc<[PreparedPcmClip]>> = HashMap::new();
    let mut forge_entries: HashMap<u32, PreparedForgeEntry> = HashMap::new();
    let mut builtin_entries: HashMap<u32, PreparedBuiltinEntry> = HashMap::new();
    let mut mix_lanes: HashMap<u32, (MixLane, MixLane, usize)> = HashMap::new();
    let mut next_builtin_idx = 0u32;
    let mut builtin_slot_index: HashMap<DeviceId, u32> = HashMap::new();

    for (ti, track) in doc.tracks().iter().enumerate() {
        let patch = &patches[ti];
        if let Some(slot) = track.native_instrument() {
            if slot.enabled {
                if !rizz_engine::forge_score::live_midi(track) {
                    return Err(RunErr::Unsupported(format!(
                        "non-live-midi Forge score wrapper on {} unsupported",
                        track.name()
                    )));
                }
                forge_entries.insert(
                    ti as u32,
                    PreparedForgeEntry {
                        slot_id: slot.id,
                        doc: doc.clone(),
                        track: (**track).clone(),
                        slot: slot.clone(),
                        time_map,
                        live_mode,
                    },
                );
            }
        } else if track
            .passthrough()
            .as_json()
            .is_some_and(|raw| raw.contains("\"org.rizzdaw.forge\""))
        {
            return Err(RunErr::Unsupported(format!(
                "unaccepted Forge track `{}` unsupported in seeded producer",
                track.name()
            )));
        } else if !track.clips().is_empty() {
            let mut prepared = Vec::new();
            for clip in track.clips() {
                let Some(mref) = doc.media().get(&clip.media()) else {
                    return Err(RunErr::Invalid(format!(
                        "missing media on {}",
                        track.name()
                    )));
                };
                let start = time_map.ticks_to_samples(clip.start()).get();
                let raw_end = time_map.ticks_to_samples(clip.end()).get();
                let fade_in = time_map.ticks_to_samples(clip.fade_in()).get();
                let fade_out = time_map.ticks_to_samples(clip.fade_out()).get();
                let src_off = clip.source_offset().get().max(0) as usize;
                let Some(buf) = media.decoded(mref, EXPECTED_RATE) else {
                    return Err(RunErr::Invalid(format!(
                        "missing decoded media for {}",
                        track.name()
                    )));
                };
                let avail = (buf.channel(0).len() as i64)
                    .saturating_sub(src_off as i64)
                    .max(0);
                let len = (raw_end - start).min(avail).max(0);
                if len == 0 {
                    continue;
                }
                prepared.push(PreparedPcmClip {
                    start,
                    end: start + len,
                    source_offset: src_off,
                    gain: volume_to_linear(clip.gain_db().get()),
                    fade_in,
                    fade_out,
                    buffer: buf,
                });
            }
            pcm_clips.insert(ti as u32, Arc::from(prepared));
        }

        // Effect automation lanes (`org.rizzdaw.effect-lanes`)
        let effect_lanes = EffectLanes::read(track)
            .map_err(|e| RunErr::Unsupported(format!("effect-lanes on {}: {e}", track.name())))?;
        for slot in track.devices() {
            let DeviceKind::Builtin(kind) = slot.kind() else {
                return Err(RunErr::Unsupported("CLAP plugin unsupported".into()));
            };
            let descs = rizz_dsp::builtin_params(*kind);
            let mut curves = Vec::new();
            for lane in effect_lanes.lanes.iter().filter(|l| l.device == slot.id()) {
                match &lane.parameter {
                    EffectParam::Builtin { kind: lk, key } if lk == kind => {
                        let Some((param_idx, _)) = descs
                            .iter()
                            .enumerate()
                            .find(|(_, d)| d.key == key.as_str())
                        else {
                            return Err(RunErr::Unsupported(format!(
                                "unknown builtin param {key} on {kind:?}"
                            )));
                        };
                        let points_samples = lane
                            .points
                            .iter()
                            .map(|p| EffectPoint {
                                tick: time_map.ticks_to_samples(Ticks(p.tick)).get(),
                                ..*p
                            })
                            .collect();
                        curves.push(CompiledEffectCurve {
                            param_idx,
                            points_ticks: lane.points.clone(),
                            points_samples,
                            plan_tempo: time_map.tempo().get(),
                        });
                    }
                    _ => {
                        return Err(RunErr::Unsupported(format!(
                            "unsupported effect lane parameter on {}",
                            track.name()
                        )));
                    }
                }
            }
            let idx = next_builtin_idx;
            next_builtin_idx += 1;
            builtin_slot_index.insert(slot.id(), idx);
            builtin_entries.insert(
                idx,
                PreparedBuiltinEntry {
                    device_id: slot.id(),
                    kind: *kind,
                    enabled: slot.enabled(),
                    params: slot.params().clone(),
                    curves,
                    arrival_delay: device_arrival[&slot.id()],
                },
            );
        }

        if !patch.volume.is_empty() || !patch.pan.is_empty() {
            mix_lanes.insert(
                ti as u32,
                (
                    MixLane::from_points(&patch.volume, time_map, 0.0),
                    MixLane::from_points(&patch.pan, time_map, 0.0),
                    track_departure[&track.id()],
                ),
            );
        }
    }

    // Register all CustomNode factories in one NodeRegistry.
    let mut registry = NodeRegistry::new();
    let pcm_factory = SeedPcmSourceFactory::new(Arc::new(pcm_clips), Arc::clone(&clock));
    let pcm_spec = pcm_factory.spec_arc();
    registry
        .register(pcm_factory)
        .map_err(|e| RunErr::Invalid(format!("{e:?}")))?;

    let forge_factory = SeedForgeFactory::new(Arc::new(forge_entries), Arc::clone(&clock));
    let forge_spec = forge_factory.spec_arc();
    registry
        .register(forge_factory)
        .map_err(|e| RunErr::Invalid(format!("{e:?}")))?;

    let builtin_factory = SeedBuiltinFactory::new(Arc::new(builtin_entries), Arc::clone(&clock));
    let builtin_spec = builtin_factory.spec_arc();
    registry
        .register(builtin_factory)
        .map_err(|e| RunErr::Invalid(format!("{e:?}")))?;

    let mix_factory = SeedMixLaneFactory::new(Arc::new(mix_lanes), Arc::clone(&clock));
    let mix_spec = mix_factory.spec_arc();
    registry
        .register(mix_factory)
        .map_err(|e| RunErr::Invalid(format!("{e:?}")))?;

    let strip_factory = SeedStripFactory::new();
    let strip_spec = strip_factory.spec_arc();
    registry
        .register(strip_factory)
        .map_err(|e| RunErr::Invalid(format!("{e:?}")))?;

    let master_factory = MasterOutFactory::new();
    let master_spec = master_factory.spec_arc();
    registry
        .register(master_factory)
        .map_err(|e| RunErr::Invalid(format!("{e:?}")))?;

    let tap_factory = TapCaptureFactory::new(total_frames);
    let tap_spec = tap_factory.spec_arc();
    registry
        .register(tap_factory)
        .map_err(|e| RunErr::Invalid(format!("{e:?}")))?;

    let stem_factory = StemDelayCaptureFactory::new(total_frames);
    let stem_spec = stem_factory.spec_arc();
    registry
        .register(stem_factory)
        .map_err(|e| RunErr::Invalid(format!("{e:?}")))?;

    // Build Manifold GraphDescription.
    let mut nodes: Vec<NodeSpec> = Vec::new();
    let mut connections: Vec<Connection> = Vec::new();
    let mut forge_nodes: HashMap<DeviceId, NodeId> = HashMap::new();
    let mut post_tap_nodes: HashMap<String, NodeId> = HashMap::new();
    let mut stem_tap_nodes: HashMap<String, NodeId> = HashMap::new();
    let mut track_pre_fader: HashMap<TrackId, NodeId> = HashMap::new();
    let mut track_post_fader: HashMap<TrackId, NodeId> = HashMap::new();
    let mut device_nodes: HashMap<DeviceId, NodeId> = HashMap::new();
    let mut next_sum_id: NodeId = 0x2000_0000_0000_0001;
    let mut next_silence_id: NodeId = 0x3000_0000_0000_0001;

    let any_solo = doc.tracks().iter().any(|t| t.solo());
    let compiled_order = compiled_track_order(doc, &patches)?;

    // Collect incoming bus/send feeds in compiled topological track order
    // matching `rizz_engine::plan` (`routes` iteration order) and `render.rs:401`.
    let mut incoming_feeds: HashMap<TrackId, Vec<(TrackId, MixTap, f32)>> = HashMap::new();
    for &ti in &compiled_order {
        let track = &doc.tracks()[ti];
        let patch = &patches[ti];
        if let Some(dest) = patch.output {
            incoming_feeds
                .entry(dest)
                .or_default()
                .push((track.id(), MixTap::PostFader, 1.0));
        }
        for send in &patch.sends {
            incoming_feeds.entry(send.target).or_default().push((
                track.id(),
                send.tap,
                volume_to_linear(send.db),
            ));
        }
    }

    let mut deferred_feed_conns: Vec<(TrackId, MixTap, NodeId, usize)> = Vec::new();

    for (ti, track) in doc.tracks().iter().enumerate() {
        let patch = &patches[ti];
        let mut head = if let Some(slot) = track.native_instrument().filter(|s| s.enabled) {
            let fid = forge_node_id(slot.id);
            nodes.push(NodeSpec {
                id: fid,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&forge_spec),
                    config: CustomNodeConfig::new().with("track", ti as f64),
                },
            });
            forge_nodes.insert(slot.id, fid);
            fid
        } else if !track.clips().is_empty() {
            let sid = track_source_node_id(track.id());
            nodes.push(NodeSpec {
                id: sid,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&pcm_spec),
                    config: CustomNodeConfig::new().with("track", ti as f64),
                },
            });
            sid
        } else {
            let sil = next_silence_id;
            next_silence_id += 1;
            nodes.push(NodeSpec {
                id: sil,
                kind: NodeKind::InputRaw,
            });
            sil
        };

        // Sum incoming feeds (main output + sends targeting this bus/return).
        if let Some(feeds) = incoming_feeds.get(&track.id()) {
            let mut acc_is_silence =
                track.native_instrument().is_none() && track.clips().is_empty();
            for &(src_track, tap, gain) in feeds {
                let sum_id = next_sum_id;
                next_sum_id += 1;
                let gain_a = if acc_is_silence { 0.0 } else { 1.0 };
                nodes.push(NodeSpec {
                    id: sum_id,
                    kind: NodeKind::Sum2 {
                        gain_a,
                        gain_b: gain,
                    },
                });
                connections.push(Connection {
                    from: head,
                    output_port: 0,
                    to: sum_id,
                    input_port: 0,
                });
                deferred_feed_conns.push((src_track, tap, sum_id, 1));
                head = sum_id;
                acc_is_silence = false;
            }
        }

        // Device chain.
        for slot in track.devices() {
            let b_idx = builtin_slot_index[&slot.id()];
            let did = device_node_id(slot.id());
            nodes.push(NodeSpec {
                id: did,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&builtin_spec),
                    config: CustomNodeConfig::new().with("slot", f64::from(b_idx)),
                },
            });
            connections.push(Connection {
                from: head,
                output_port: 0,
                to: did,
                input_port: 0,
            });
            device_nodes.insert(slot.id(), did);
            head = did;
        }

        // Optional automated mix lane stage (volume/pan lanes before pre-fader tap).
        if !patch.volume.is_empty() || !patch.pan.is_empty() {
            let mid = track_mix_node_id(track.id());
            nodes.push(NodeSpec {
                id: mid,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&mix_spec),
                    config: CustomNodeConfig::new().with("track", ti as f64),
                },
            });
            connections.push(Connection {
                from: head,
                output_port: 0,
                to: mid,
                input_port: 0,
            });
            head = mid;
        }
        track_pre_fader.insert(track.id(), head);

        // Track strip (volume_db, audible, track pan vs bus balance).
        let is_bus = !matches!(patch.role, MixRole::Track);
        let audible = if any_solo {
            track.solo()
        } else {
            !track.mute()
        };
        let strip_id = track_strip_node_id(track.id());
        nodes.push(NodeSpec {
            id: strip_id,
            kind: NodeKind::Custom {
                spec: Arc::clone(&strip_spec),
                config: CustomNodeConfig::new()
                    .with("volume_db", f64::from(track.volume_db().get()))
                    .with("pan", f64::from(track.pan()))
                    .with("audible", if audible { 1.0 } else { 0.0 })
                    .with("is_bus", if is_bus { 1.0 } else { 0.0 }),
            },
        });
        connections.push(Connection {
            from: head,
            output_port: 0,
            to: strip_id,
            input_port: 0,
        });
        head = strip_id;

        // Post-fader tap capture (static mode).
        if capture_post_names.contains(track.name()) {
            let tid = post_tap_node_id(track.id());
            nodes.push(NodeSpec {
                id: tid,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&tap_spec),
                    config: CustomNodeConfig::new(),
                },
            });
            connections.push(Connection {
                from: head,
                output_port: 0,
                to: tid,
                input_port: 0,
            });
            post_tap_nodes.insert(track.name().to_owned(), tid);
            head = tid;
        }
        track_post_fader.insert(track.id(), head);

        // Aligned stem capture sink (always-active side branch with exact remaining PDC delay).
        if capture_stem_names.contains(track.name()) {
            let rem = total_latency.saturating_sub(track_departure[&track.id()]);
            let stid = stem_tap_node_id(track.id());
            nodes.push(NodeSpec {
                id: stid,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&stem_spec),
                    config: CustomNodeConfig::new().with("delay", rem as f64),
                },
            });
            connections.push(Connection {
                from: head,
                output_port: 0,
                to: stid,
                input_port: 0,
            });
            stem_tap_nodes.insert(track.name().to_owned(), stid);
        }
    }

    let resolve_tap = |src: TrackId, tap: MixTap| -> Result<NodeId, RunErr> {
        match tap {
            MixTap::PreFader => track_pre_fader
                .get(&src)
                .copied()
                .ok_or_else(|| RunErr::Invalid("missing pre-fader tap".into())),
            MixTap::PostFader => track_post_fader
                .get(&src)
                .copied()
                .ok_or_else(|| RunErr::Invalid("missing post-fader tap".into())),
        }
    };

    for (src, tap, dst, dst_port) in deferred_feed_conns {
        let from = resolve_tap(src, tap)?;
        connections.push(Connection {
            from,
            output_port: 0,
            to: dst,
            input_port: dst_port,
        });
    }

    for (ti, _track) in doc.tracks().iter().enumerate() {
        for key in &patches[ti].device_keys {
            if let Some(&dev_node) = device_nodes.get(&key.device) {
                let from = resolve_tap(key.source, key.tap)?;
                connections.push(Connection {
                    from,
                    output_port: 0,
                    to: dev_node,
                    input_port: 1,
                });
            }
        }
    }

    // Master sum over direct-to-master tracks in compiled topological order
    // matching `rizz_engine::render.rs:449-462` (`plan.tracks` iteration order).
    let direct: Vec<NodeId> = compiled_order
        .iter()
        .copied()
        .filter(|&ti| patches[ti].output.is_none())
        .map(|ti| track_post_fader[&doc.tracks()[ti].id()])
        .collect();

    let master_head = if direct.is_empty() {
        nodes.push(NodeSpec {
            id: SILENCE_INPUT_NODE_ID,
            kind: NodeKind::InputRaw,
        });
        SILENCE_INPUT_NODE_ID
    } else {
        let mut acc = direct[0];
        for &next_node in &direct[1..] {
            let sum_id = next_sum_id;
            next_sum_id += 1;
            nodes.push(NodeSpec {
                id: sum_id,
                kind: NodeKind::Sum2 {
                    gain_a: 1.0,
                    gain_b: 1.0,
                },
            });
            connections.push(Connection {
                from: acc,
                output_port: 0,
                to: sum_id,
                input_port: 0,
            });
            connections.push(Connection {
                from: next_node,
                output_port: 0,
                to: sum_id,
                input_port: 1,
            });
            acc = sum_id;
        }
        acc
    };

    nodes.push(NodeSpec {
        id: MASTER_OUT_NODE_ID,
        kind: NodeKind::Custom {
            spec: Arc::clone(&master_spec),
            config: CustomNodeConfig::new()
                .with("volume_db", f64::from(doc.master().volume_db().get())),
        },
    });
    connections.push(Connection {
        from: master_head,
        output_port: 0,
        to: MASTER_OUT_NODE_ID,
        input_port: 0,
    });
    nodes.push(NodeSpec {
        id: GRAPH_OUTPUT_NODE_ID,
        kind: NodeKind::Output,
    });
    connections.push(Connection {
        from: MASTER_OUT_NODE_ID,
        output_port: 0,
        to: GRAPH_OUTPUT_NODE_ID,
        input_port: 0,
    });

    let graph = GraphDescription { nodes, connections };
    let plan = graph
        .compile_with_limits(
            EXPECTED_RATE as f32,
            max_frames,
            false,
            None,
            &registry,
            CompileLimits::default(),
        )
        .map_err(|e| RunErr::Invalid(format!("manifold compile failed: {e:?}")))?;

    Ok(CompiledSeedGraph {
        plan,
        forge_nodes,
        post_tap_nodes,
        stem_tap_nodes,
        time_map,
    })
}

// =========================================================================
// Live structural edit helpers (cumulative on Document)
// =========================================================================

fn parse_id<T>(s: &str) -> Result<T, RunErr>
where
    T: FromStr,
    T::Err: std::fmt::Display,
{
    s.parse::<T>()
        .map_err(|e| RunErr::Invalid(format!("bad uuid {s}: {e}")))
}

struct SeedParamCodec;

impl ParamCodec for SeedParamCodec {
    fn models_number(&self, ty: &str, key: &str) -> bool {
        BuiltinKind::from_type_str(ty)
            .is_some_and(|kind| rizz_dsp::builtin_params(kind).iter().any(|p| p.key == key))
    }

    fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
        let desc = rizz_dsp::builtin_params(BuiltinKind::from_type_str(ty)?)
            .iter()
            .find(|p| p.key == key)?;
        desc.is_discrete().then_some(desc.choices)
    }

    fn accepts_forge(&self, doc: &Document, track: &Track, slot: &NativeInstrumentSlot) -> bool {
        if !rizz_engine::forge_score::live_midi(track) {
            return false;
        }
        let Ok(time_map) = ConstantTempoMap::new(doc.tempo(), EXPECTED_RATE) else {
            return false;
        };
        let mut banks = RecipeBanks::default();
        BoundSource::live_midi(doc, track, slot, &time_map, &mut banks).is_ok()
    }
}

fn parse_builtin_kind(type_str: &str) -> Result<BuiltinKind, RunErr> {
    let Some(kind) = BuiltinKind::from_type_str(type_str) else {
        return Err(RunErr::Unsupported(format!(
            "unsupported appended device type `{type_str}`"
        )));
    };
    if matches!(kind, BuiltinKind::Pump | BuiltinKind::AutoFilter) {
        return Err(RunErr::Unsupported(format!(
            "clocked builtin `{type_str}` unsupported in seeded producer"
        )));
    }
    Ok(kind)
}

fn replace_track(doc: &Document, next_track: Track) -> Document {
    let tid = next_track.id();
    let tracks = doc
        .tracks()
        .iter()
        .map(|t| {
            if t.id() == tid {
                Arc::new(next_track.clone())
            } else {
                Arc::clone(t)
            }
        })
        .collect();
    doc.clone().with_tracks(tracks)
}

fn apply_append_device(
    doc: &Document,
    track_str: &str,
    dev_val: &Value,
) -> Result<Document, RunErr> {
    let tid: TrackId = parse_id(track_str)?;
    let dev_id: DeviceId = parse_id(
        dev_val["id"]
            .as_str()
            .ok_or_else(|| RunErr::Invalid("append missing device id".into()))?,
    )?;
    let type_str = dev_val["type"]
        .as_str()
        .ok_or_else(|| RunErr::Invalid("append missing device type".into()))?;
    let kind = parse_builtin_kind(type_str)?;
    let enabled = dev_val
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let mut slot = DeviceSlot::new(dev_id, DeviceKind::Builtin(kind));
    if !enabled {
        slot = slot.with_enabled(false);
    }
    if let Some(params_val) = dev_val.get("params") {
        let params: ParamValues = serde_json::from_value(params_val.clone())
            .map_err(|e| RunErr::Invalid(format!("append bad params: {e}")))?;
        slot = slot.with_params(params);
    }
    let Some(track) = doc.track(tid) else {
        return Err(RunErr::Invalid(format!(
            "append track {track_str} not found"
        )));
    };
    let mut next_devices = track.devices().to_vec();
    next_devices.push(Arc::new(slot));
    let next_track = (**track).clone().with_devices(next_devices);
    Ok(replace_track(doc, next_track))
}

fn apply_replace_key(
    doc: &Document,
    dev_str: &str,
    src_str: &str,
    tap_str: &str,
) -> Result<Document, RunErr> {
    let dev_id: DeviceId = parse_id(dev_str)?;
    let src_id: TrackId = parse_id(src_str)?;
    let tap = match tap_str {
        "PreFader" => MixTap::PreFader,
        "PostFader" => MixTap::PostFader,
        other => return Err(RunErr::Unsupported(format!("unsupported tap `{other}`"))),
    };
    for track in doc.tracks() {
        if track.devices().iter().any(|d| d.id() == dev_id) {
            let mut patch =
                MixPatch::read(track).map_err(|e| RunErr::Invalid(format!("mix read: {e}")))?;
            if let Some(existing) = patch.device_keys.iter_mut().find(|k| k.device == dev_id) {
                existing.source = src_id;
                existing.tap = tap;
            } else {
                patch.device_keys.push(DeviceKey {
                    device: dev_id,
                    source: src_id,
                    tap,
                });
            }
            let next_track = patch
                .apply(track)
                .map_err(|e| RunErr::Invalid(format!("mix apply: {e}")))?;
            return Ok(replace_track(doc, next_track));
        }
    }
    Err(RunErr::Invalid(format!(
        "replace-key device {dev_str} not found"
    )))
}

fn apply_enabled(doc: &Document, dev_str: &str, enabled: bool) -> Result<Document, RunErr> {
    let dev_id: DeviceId = parse_id(dev_str)?;
    for track in doc.tracks() {
        if let Some(pos) = track.devices().iter().position(|d| d.id() == dev_id) {
            let mut next_devices = track.devices().to_vec();
            next_devices[pos] = Arc::new((*next_devices[pos]).clone().with_enabled(enabled));
            let next_track = (**track).clone().with_devices(next_devices);
            return Ok(replace_track(doc, next_track));
        }
    }
    Err(RunErr::Invalid(format!(
        "enabled device {dev_str} not found"
    )))
}

fn remap_tempo_position(
    old: ConstantTempoMap,
    new: ConstantTempoMap,
    old_loop: Option<(i64, i64)>,
    new_loop: Option<(i64, i64)>,
    sample: i64,
) -> i64 {
    if old.tempo() == new.tempo() {
        return sample;
    }
    let project = |s: i64| -> i64 {
        let tick = old.samples_to_ticks(Samples(s));
        if old.ticks_to_samples(tick).get() == s {
            new.ticks_to_samples(tick).get()
        } else {
            (s as f64 * old.tempo().get() / new.tempo().get()).round() as i64
        }
    };
    let same_loop = old_loop
        .zip(new_loop)
        .filter(|&((s, e), range)| (project(s), project(e)) == range);
    let mapped = project(sample);
    if let Some(((s, e), (start, end))) = same_loop
        && (s..e).contains(&sample)
    {
        return mapped.max(start).min(end - 1);
    }
    mapped
}

fn loop_sample_range(doc: &Document, map: ConstantTempoMap) -> Option<(i64, i64)> {
    if !doc.loop_enabled() {
        return None;
    }
    let (start_tick, end_tick) = doc.loop_range()?;
    let s = map.ticks_to_samples(start_tick).get();
    let e = map.ticks_to_samples(end_tick).get();
    (e > s).then_some((s, e))
}

fn load_media_cache(dir: &Path, doc: &Document) -> Result<Arc<MediaCache>, RunErr> {
    let cache = Arc::new(MediaCache::new());
    for (mid, mref) in doc.media() {
        let candidate = resolve_media_path(dir, mref);
        let decoded = decode_file(&candidate)
            .map_err(|e| RunErr::Invalid(format!("decode {} failed: {e}", candidate.display())))?;
        cache.insert_native(*mid, Arc::new(decoded.buffer));
        let _ = cache
            .get_or_resample(*mid, EXPECTED_RATE)
            .map_err(|e| RunErr::Invalid(format!("resample failed: {e}")))?;
    }
    Ok(cache)
}

fn resolve_media_path(dir: &Path, mref: &MediaRef) -> PathBuf {
    mref.path_relative()
        .map(|rel| dir.join(rel))
        .filter(|p| p.exists())
        .or_else(|| {
            let raw = mref.path_relative().unwrap_or(mref.path_absolute());
            Path::new(raw).file_name().map(|name| dir.join(name))
        })
        .unwrap_or_else(|| PathBuf::from(mref.path_absolute()))
}

fn build_spans(blocks: &[usize], total_frames: usize) -> Vec<[usize; 2]> {
    let mut spans = Vec::new();
    let mut at = 0usize;
    let mut idx = 0usize;
    while at < total_frames {
        let size = blocks[idx % blocks.len()].min(total_frames - at);
        spans.push([at, size]);
        at += size;
        idx += 1;
    }
    spans
}

fn run(args: &[String]) -> Result<(), RunErr> {
    if args.len() != 5 {
        return Err(RunErr::Invalid(
            "usage: seed_producer <static|live> <plan.json> <session.rizz.json> <dir>".into(),
        ));
    }
    let mode = args[1].as_str();
    if mode != "static" && mode != "live" {
        return Err(RunErr::Invalid(format!("unknown mode `{mode}`")));
    }
    let plan_path = Path::new(&args[2]);
    let session_path = Path::new(&args[3]);
    let out_dir = Path::new(&args[4]);

    let plan_bytes = fs::read(plan_path).map_err(|e| RunErr::Invalid(format!("read plan: {e}")))?;
    let plan_sha256 = sha256_bytes(&plan_bytes);
    let plan: Value = serde_json::from_slice(&plan_bytes)
        .map_err(|e| RunErr::Invalid(format!("parse plan: {e}")))?;

    if plan.get("schema").and_then(Value::as_str) != Some(EXPECTED_SCHEMA) {
        return Err(RunErr::Unsupported("unknown plan schema".into()));
    }
    let rate = plan.get("rate").and_then(Value::as_u64).unwrap_or(0) as u32;
    if rate != EXPECTED_RATE {
        return Err(RunErr::Unsupported(format!(
            "unsupported sample rate {rate}"
        )));
    }
    if plan.get("channels").and_then(Value::as_str) != Some("LR f32le") {
        return Err(RunErr::Unsupported("unsupported channel layout".into()));
    }
    let total_frames = plan
        .get("frames")
        .and_then(Value::as_u64)
        .ok_or_else(|| RunErr::Invalid("missing frames".into()))? as usize;
    let blocks: Vec<usize> = plan
        .get("blocks")
        .and_then(Value::as_array)
        .ok_or_else(|| RunErr::Invalid("missing blocks".into()))?
        .iter()
        .map(|v| v.as_u64().map(|n| n as usize))
        .collect::<Option<Vec<_>>>()
        .filter(|b| !b.is_empty() && b.iter().all(|&x| x > 0 && x <= MAX_CLOCK_CHUNK))
        .ok_or_else(|| RunErr::Unsupported("unsupported block pattern".into()))?;

    let loaded = open_project(session_path, &SeedParamCodec)
        .map_err(|e| RunErr::Invalid(format!("open session: {e}")))?;
    if loaded.read_only {
        return Err(RunErr::Unsupported(
            "read-only / newer-schema project unsupported".into(),
        ));
    }
    if !loaded.warnings.is_empty() {
        return Err(RunErr::Unsupported(format!(
            "project loaded with {} warning(s): {:?}",
            loaded.warnings.len(),
            loaded.warnings[0]
        )));
    }
    let mut doc: Document = (*loaded.document).clone();
    let media_cache = load_media_cache(out_dir, &doc)?;
    let provider = MediaCacheProvider::new(media_cache);

    let spans = build_spans(&blocks, total_frames);
    let max_frames = blocks.iter().copied().max().unwrap_or(512).max(64);
    let clock = Arc::new(SeedClock::new(doc.tempo().get()));

    if mode == "static" {
        let stems: Vec<String> = plan["stems"]
            .as_array()
            .ok_or_else(|| RunErr::Invalid("missing stems".into()))?
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| RunErr::Invalid("bad stems".into()))?;
        let master_inputs: Vec<String> = plan["master_inputs"]
            .as_array()
            .ok_or_else(|| RunErr::Invalid("missing master_inputs".into()))?
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| RunErr::Invalid("bad master_inputs".into()))?;
        let post_names: BTreeSet<String> =
            stems.iter().chain(master_inputs.iter()).cloned().collect();
        let stem_names: BTreeSet<String> = stems.iter().cloned().collect();

        let mut compiled = compile_seeded_graph(
            &doc,
            &provider,
            Arc::clone(&clock),
            max_frames,
            total_frames,
            false,
            &post_names,
            &stem_names,
        )?;

        let mut master_l = vec![0.0f32; total_frames];
        let mut master_r = vec![0.0f32; total_frames];
        let silence = vec![0.0f32; max_frames];
        let mut pos_buf = vec![0i64; max_frames];
        let mut cur_pos = 0i64;

        for &[start, len] in &spans {
            for (i, slot) in pos_buf.iter_mut().enumerate().take(len) {
                *slot = cur_pos + i as i64;
            }
            clock.set_chunk(&pos_buf[..len], doc.tempo().get());
            compiled.plan.process(
                [&silence[..len], &silence[..len]],
                [
                    &mut master_l[start..start + len],
                    &mut master_r[start..start + len],
                ],
            );
            clock.record_history(len);
            cur_pos += len as i64;
        }

        let mut outputs = BTreeMap::<String, String>::new();
        let master_bytes = interleaved_f32le(&master_l, &master_r);
        fs::write(out_dir.join("master.f32le"), &master_bytes)
            .map_err(|e| RunErr::Invalid(format!("write master: {e}")))?;
        outputs.insert("master".into(), sha256_bytes(&master_bytes));

        for name in &post_names {
            let nid = *compiled
                .post_tap_nodes
                .get(name)
                .ok_or_else(|| RunErr::Invalid(format!("missing post tap node for {name}")))?;
            let (l, r) = export_tap(&compiled.plan, nid, total_frames)?;
            let bytes = interleaved_f32le(&l, &r);
            let key = format!("post-{name}");
            fs::write(out_dir.join(format!("{key}.f32le")), &bytes)
                .map_err(|e| RunErr::Invalid(format!("write {key}: {e}")))?;
            outputs.insert(key, sha256_bytes(&bytes));
        }

        for name in &stem_names {
            let nid = *compiled
                .stem_tap_nodes
                .get(name)
                .ok_or_else(|| RunErr::Invalid(format!("missing stem tap node for {name}")))?;
            let (l, r) = export_tap(&compiled.plan, nid, total_frames)?;
            let bytes = interleaved_f32le(&l, &r);
            let key = format!("stem-{name}");
            fs::write(out_dir.join(format!("{key}.f32le")), &bytes)
                .map_err(|e| RunErr::Invalid(format!("write {key}: {e}")))?;
            outputs.insert(key, sha256_bytes(&bytes));
        }

        fs::write(out_dir.join("plan.sha256"), format!("{plan_sha256}\n"))
            .map_err(|e| RunErr::Invalid(format!("write plan.sha256: {e}")))?;

        let receipt = json!({
            "schema": "rizz-seed-capture/v1",
            "mode": "static",
            "plan_sha256": plan_sha256,
            "rate": rate,
            "frames": total_frames,
            "spans": spans,
            "outputs": outputs,
            "gaps": [],
            "warnings": [],
        });
        fs::write(
            out_dir.join("receipt.json"),
            serde_json::to_vec(&receipt).map_err(|e| RunErr::Invalid(e.to_string()))?,
        )
        .map_err(|e| RunErr::Invalid(format!("write receipt: {e}")))?;
        return Ok(());
    }

    // Mode == "live"
    let events = plan["events"]
        .as_array()
        .ok_or_else(|| RunErr::Invalid("missing events".into()))?;
    // Pre-validate every event operation up front so unsupported ops exit 77 cleanly.
    for row in events {
        let arr = row
            .as_array()
            .ok_or_else(|| RunErr::Invalid("event row must be array".into()))?;
        let op = arr
            .get(1)
            .and_then(Value::as_str)
            .ok_or_else(|| RunErr::Invalid("event row missing op".into()))?;
        match op {
            "on" | "off" | "cc64" | "pitch14" | "pressure" | "same-identity" | "append"
            | "replace-key" | "enabled" | "tempo" | "seek-tick" => {}
            other => {
                return Err(RunErr::Unsupported(format!(
                    "unsupported live event op `{other}`"
                )));
            }
        }
    }

    let empty_set = BTreeSet::new();
    let mut compiled = compile_seeded_graph(
        &doc,
        &provider,
        Arc::clone(&clock),
        max_frames,
        total_frames,
        true,
        &empty_set,
        &empty_set,
    )?;

    let mut master_l = vec![0.0f32; total_frames];
    let mut master_r = vec![0.0f32; total_frames];
    let silence = vec![0.0f32; max_frames];
    let mut pos_buf = vec![0i64; max_frames];
    let mut timed_events: Vec<TimedEvent> = Vec::with_capacity(64);
    let mut applied: Vec<Value> = Vec::with_capacity(events.len());

    let mut position = 0i64;
    let mut loop_samples = loop_sample_range(&doc, compiled.time_map);
    let mut ev_idx = 0usize;

    for &[span_start, span_len] in &spans {
        // 1. Apply structural & transport operations scheduled at this exact callback boundary.
        while ev_idx < events.len() {
            let row = &events[ev_idx];
            let ev_frame = row[0]
                .as_u64()
                .ok_or_else(|| RunErr::Invalid("bad event frame".into()))?
                as usize;
            let op = row[1].as_str().unwrap_or("");
            let is_midi = matches!(op, "on" | "off" | "cc64" | "pitch14" | "pressure");
            if ev_frame > span_start || (ev_frame == span_start && is_midi) {
                break;
            }
            if ev_frame < span_start {
                return Err(RunErr::Invalid(format!(
                    "structural op `{op}` at frame {ev_frame} missed callback boundary {span_start}"
                )));
            }
            ev_idx += 1;
            match op {
                "same-identity" => {
                    let mut next = compile_seeded_graph(
                        &doc,
                        &provider,
                        Arc::clone(&clock),
                        max_frames,
                        total_frames,
                        true,
                        &empty_set,
                        &empty_set,
                    )?;
                    let _ = next.plan.transfer_live_state_from(&mut compiled.plan);
                    compiled = next;
                }
                "append" => {
                    let track_str = row[2]
                        .as_str()
                        .ok_or_else(|| RunErr::Invalid("append missing track".into()))?;
                    doc = apply_append_device(&doc, track_str, &row[3])?;
                    let mut next = compile_seeded_graph(
                        &doc,
                        &provider,
                        Arc::clone(&clock),
                        max_frames,
                        total_frames,
                        true,
                        &empty_set,
                        &empty_set,
                    )?;
                    let _ = next.plan.transfer_live_state_from(&mut compiled.plan);
                    compiled = next;
                }
                "replace-key" => {
                    let dev_str = row[2]
                        .as_str()
                        .ok_or_else(|| RunErr::Invalid("replace-key missing device".into()))?;
                    let src_str = row[3]
                        .as_str()
                        .ok_or_else(|| RunErr::Invalid("replace-key missing source".into()))?;
                    let tap_str = row[4]
                        .as_str()
                        .ok_or_else(|| RunErr::Invalid("replace-key missing tap".into()))?;
                    doc = apply_replace_key(&doc, dev_str, src_str, tap_str)?;
                    let mut next = compile_seeded_graph(
                        &doc,
                        &provider,
                        Arc::clone(&clock),
                        max_frames,
                        total_frames,
                        true,
                        &empty_set,
                        &empty_set,
                    )?;
                    let _ = next.plan.transfer_live_state_from(&mut compiled.plan);
                    compiled = next;
                }
                "enabled" => {
                    let dev_str = row[2]
                        .as_str()
                        .ok_or_else(|| RunErr::Invalid("enabled missing device".into()))?;
                    let enabled = row[3]
                        .as_bool()
                        .ok_or_else(|| RunErr::Invalid("enabled missing bool".into()))?;
                    doc = apply_enabled(&doc, dev_str, enabled)?;
                    let mut next = compile_seeded_graph(
                        &doc,
                        &provider,
                        Arc::clone(&clock),
                        max_frames,
                        total_frames,
                        true,
                        &empty_set,
                        &empty_set,
                    )?;
                    let _ = next.plan.transfer_live_state_from(&mut compiled.plan);
                    compiled = next;
                }
                "tempo" => {
                    let bpm_f = row[2]
                        .as_f64()
                        .ok_or_else(|| RunErr::Invalid("tempo missing bpm".into()))?;
                    let new_tempo = TempoBpm::new(bpm_f)
                        .map_err(|e| RunErr::Invalid(format!("bad tempo {bpm_f}: {e}")))?;
                    let old_map = compiled.time_map;
                    let old_loop = loop_samples;
                    doc = doc.clone().with_tempo(new_tempo);
                    let new_map = ConstantTempoMap::new(new_tempo, EXPECTED_RATE)
                        .map_err(|e| RunErr::Invalid(format!("tempo map: {e}")))?;
                    let new_loop = loop_sample_range(&doc, new_map);
                    position = remap_tempo_position(old_map, new_map, old_loop, new_loop, position);
                    loop_samples = new_loop;
                    clock.set_chunk(&[position], new_tempo.get());
                    let mut next = compile_seeded_graph(
                        &doc,
                        &provider,
                        Arc::clone(&clock),
                        max_frames,
                        total_frames,
                        true,
                        &empty_set,
                        &empty_set,
                    )?;
                    let _ = next.plan.transfer_live_state_from(&mut compiled.plan);
                    compiled = next;
                }
                "seek-tick" => {
                    let tick = row[2]
                        .as_i64()
                        .ok_or_else(|| RunErr::Invalid("seek-tick missing tick".into()))?;
                    position = compiled.time_map.ticks_to_samples(Ticks(tick)).get().max(0);
                }
                other => {
                    return Err(RunErr::Unsupported(format!("unsupported op `{other}`")));
                }
            }
            applied.push(row.clone());
        }

        // 2. Process this callback span, splitting at loop-wrap boundaries and
        //    delivering sample-accurate live MIDI events into Manifold's ExecutionPlan.
        let mut sub_offset = 0usize;
        while sub_offset < span_len {
            let mut chunk_len = span_len - sub_offset;
            let mut wrap_to = None;
            if let Some((ls, le)) = loop_samples
                && position < le
            {
                let until_wrap = (le - position) as usize;
                if until_wrap <= chunk_len {
                    chunk_len = until_wrap;
                    wrap_to = Some(ls);
                }
            }
            if chunk_len == 0 {
                if let Some(ls) = wrap_to {
                    position = ls;
                    continue;
                }
                break;
            }
            let abs_chunk_start = span_start + sub_offset;

            // Deliver all MIDI events scheduled at exact `abs_chunk_start` with
            // `offset: 0`, and cap `chunk_len` before the next strictly later
            // event so `ExecutionPlan` never splits behind `SeedClock`'s back.
            timed_events.clear();
            while ev_idx < events.len() {
                let row = &events[ev_idx];
                let ev_frame = row[0]
                    .as_u64()
                    .ok_or_else(|| RunErr::Invalid("bad event frame".into()))?
                    as usize;
                if ev_frame > abs_chunk_start {
                    if ev_frame < abs_chunk_start + chunk_len {
                        chunk_len = ev_frame - abs_chunk_start;
                        wrap_to = None;
                    }
                    break;
                }
                let op = row[1].as_str().unwrap_or("");
                if !matches!(op, "on" | "off" | "cc64" | "pitch14" | "pressure") {
                    return Err(RunErr::Invalid(format!(
                        "non-MIDI op `{op}` at non-boundary frame {ev_frame}"
                    )));
                }
                let slot_str = row[2]
                    .as_str()
                    .ok_or_else(|| RunErr::Invalid("MIDI event missing slot UUID".into()))?;
                let slot_id: DeviceId = parse_id(slot_str)?;
                let &target_node = compiled.forge_nodes.get(&slot_id).ok_or_else(|| {
                    RunErr::Unsupported(format!("live MIDI target slot {slot_str} not found"))
                })?;
                let channel = row[3]
                    .as_u64()
                    .and_then(|v| u8::try_from(v).ok())
                    .ok_or_else(|| RunErr::Invalid("bad channel".into()))?;
                let kind = match op {
                    "on" => {
                        let key = row[4]
                            .as_u64()
                            .ok_or_else(|| RunErr::Invalid("bad key".into()))?
                            as u8;
                        let note_id = row[5]
                            .as_i64()
                            .ok_or_else(|| RunErr::Invalid("bad note_id".into()))?
                            as i32;
                        let vel = row[6]
                            .as_f64()
                            .ok_or_else(|| RunErr::Invalid("bad velocity".into()))?
                            as f32;
                        EventKind::NoteOnId {
                            channel,
                            note: key,
                            note_id,
                            velocity: vel,
                        }
                    }
                    "off" => {
                        let key = row[4]
                            .as_u64()
                            .ok_or_else(|| RunErr::Invalid("bad key".into()))?
                            as u8;
                        let note_id = row[5]
                            .as_i64()
                            .ok_or_else(|| RunErr::Invalid("bad note_id".into()))?
                            as i32;
                        EventKind::NoteOffId {
                            channel,
                            note: key,
                            note_id,
                        }
                    }
                    "cc64" => {
                        let val = row[4]
                            .as_u64()
                            .ok_or_else(|| RunErr::Invalid("bad cc64".into()))?
                            as u8;
                        EventKind::ControlChange {
                            channel,
                            controller: 64,
                            value: val,
                        }
                    }
                    "pitch14" => {
                        let val = row[4]
                            .as_u64()
                            .ok_or_else(|| RunErr::Invalid("bad pitch14".into()))?
                            as u16;
                        EventKind::PitchBend {
                            channel,
                            value: val,
                        }
                    }
                    "pressure" => {
                        let val = row[4]
                            .as_u64()
                            .ok_or_else(|| RunErr::Invalid("bad pressure".into()))?
                            as u8;
                        EventKind::ChannelPressure {
                            channel,
                            pressure: val,
                        }
                    }
                    _ => unreachable!(),
                };
                timed_events.push(TimedEvent {
                    offset: 0,
                    node: target_node,
                    kind,
                });
                applied.push(row.clone());
                ev_idx += 1;
            }
            let abs_chunk_end = abs_chunk_start + chunk_len;

            for (i, slot) in pos_buf.iter_mut().enumerate().take(chunk_len) {
                *slot = position + i as i64;
            }
            clock.set_chunk(&pos_buf[..chunk_len], doc.tempo().get());
            compiled
                .plan
                .process_with_events(
                    [&silence[..chunk_len], &silence[..chunk_len]],
                    [
                        &mut master_l[abs_chunk_start..abs_chunk_end],
                        &mut master_r[abs_chunk_start..abs_chunk_end],
                    ],
                    &timed_events,
                )
                .map_err(|e| RunErr::Invalid(format!("process_with_events failed: {e:?}")))?;
            clock.record_history(chunk_len);

            sub_offset += chunk_len;
            position = wrap_to.unwrap_or_else(|| position.saturating_add(chunk_len as i64));
        }
    }

    if ev_idx != events.len() {
        return Err(RunErr::Invalid(format!(
            "unconsumed events: processed {ev_idx} of {}",
            events.len()
        )));
    }

    let master_bytes = interleaved_f32le(&master_l, &master_r);
    fs::write(out_dir.join("master.f32le"), &master_bytes)
        .map_err(|e| RunErr::Invalid(format!("write master: {e}")))?;

    let mut outputs = BTreeMap::<String, String>::new();
    outputs.insert("master".into(), sha256_bytes(&master_bytes));

    let final_ticks = compiled
        .time_map
        .samples_to_ticks(Samples(position))
        .get()
        .max(0) as u64;
    let receipt = json!({
        "schema": "rizz-seed-capture/v1",
        "mode": "live",
        "plan_sha256": plan_sha256,
        "rate": rate,
        "frames": total_frames,
        "spans": spans,
        "outputs": outputs,
        "gaps": [],
        "warnings": [],
        "applied": applied,
        "state": {
            "position_ticks": final_ticks,
            "playing": true,
            "latency_frames": compiled.plan.latency_samples() as u64,
        },
    });
    fs::write(
        out_dir.join("receipt.json"),
        serde_json::to_vec(&receipt).map_err(|e| RunErr::Invalid(e.to_string()))?,
    )
    .map_err(|e| RunErr::Invalid(format!("write receipt: {e}")))?;
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(RunErr::Unsupported(msg)) => {
            eprintln!("unsupported: {msg}");
            ExitCode::from(77)
        }
        Err(RunErr::Invalid(msg)) => {
            eprintln!("error: {msg}");
            ExitCode::from(2)
        }
    }
}
