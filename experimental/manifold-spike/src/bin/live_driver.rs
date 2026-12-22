//! Manifold Level 3.5 live reference driver speaking `tools/renderer_lab/live.py`
//! wire format (`<stereo f32le outputs><json meta>`), exercising all 6 live
//! scenarios directly through `manifold-core::ExecutionPlan`, `CustomNode`,
//! `EventKind::{NoteOnId, NoteOffId, Panic}`, automatic PDC `DelayAligner`,
//! `ExecutionPlan::transfer_live_state_from`, and `ParameterTransactionRing`
//! under the identical thread-local `GlobalAlloc` guard (`Audit`).

use std::alloc::{GlobalAlloc, Layout, System};
use std::any::Any;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Instant;

use manifold_core::events::{EventKind, TimedEvent};
use manifold_core::graph::{
    CompileLimits, Connection, ExecutionPlan, GraphDescription, GraphError, NodeKind, NodeSpec,
};
use manifold_native::parameter_transactions::{ParameterEdit, ParameterTransactionRing};
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, NodeCapabilities, NodeRegistry, SignalKind,
};
use rizz_core::{
    BuiltinKind, Clip, ClipId, ConstantTempoMap, DeviceId, DeviceKind, DeviceSlot, Document,
    MasterBus, MediaId, MediaRef, NativeInstrumentSlot, ParamValues, Passthrough, ProjectId,
    ProjectMeta, Rgb, TempoBpm, Ticks, Track, TrackId, document::Blake3Hex,
};
use rizz_dsp::forge::presets;
use rizz_engine::MASTER_MIX_PARAMS;
use rizz_engine::forge_live::{
    self as live, AdapterEvent, ControlState, Generation, PARAM_COUNT, ParameterBank,
};
use rizz_engine::forge_node::{ForgeNode, LiveGate};
use rizz_engine::forge_patch::RecipeBanks;
use rizz_engine::forge_print::BoundSource;
use rizz_engine::mix::v2::{
    DeviceKey, Patch as MixPatch, Role as MixRole, Send as MixSend, Tap as MixTap,
};
use rizz_manifold_spike::nodes::{
    BuiltinNodeFactory, LatencyTestNodeFactory, MasterOutFactory, SharedTimelineCursor,
    TrackStripFactory, volume_to_linear,
};
use serde_json::{Value, json};

const RATE: u32 = 48_000;
const CTRL_BEND_RAW: u8 = 1;
const CTRL_PARAM_BASE: u8 = 16; // 16..23 map to Forge control indices 0..7
const FORGE_PARAM_TEMPO_BPM: u32 = 10;
const FORGE_PARAM_ANCHOR_FRAME_HI: u32 = 11;
const FORGE_PARAM_ANCHOR_FRAME_LO: u32 = 14;
const FORGE_PARAM_ANCHOR_PPQ_HI: u32 = 12;
const FORGE_PARAM_ANCHOR_PPQ_LO: u32 = 13;
const PENDING_EVENT_CAP: usize = 128;
const CMD_CLEAR_GATES: u32 = 1;

// Resource export slots
const RES_TAP_LAST_BLOCK: u32 = 1;
const RES_TAP_FULL_L: u32 = 2;
const RES_TAP_FULL_R: u32 = 3;
const RES_FORGE_TELEMETRY: u32 = 10;
const RES_FORGE_CONTROLS: u32 = 11;

// =========================================================================
// Allocator audit guard (identical contract to renderer_reference.rs)
// =========================================================================

thread_local! {
    static TRAFFIC: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
}

fn count(alloc: u64, free: u64) {
    let _ = TRAFFIC.try_with(|t| {
        if let Some((a, f)) = t.get() {
            t.set(Some((a + alloc, f + free)));
        }
    });
}

struct Audit;
#[global_allocator]
static AUDIT: Audit = Audit;

unsafe impl GlobalAlloc for Audit {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(1, 0);
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(1, 0);
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count(0, 1);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count(1, 1);
        unsafe { System.realloc(ptr, layout, size) }
    }
}

struct Capture {
    audio: BTreeMap<String, [Vec<f32>; 2]>,
    spans: Vec<(usize, usize)>,
    state: Vec<Value>,
    gaps: Vec<String>,
    latency: usize,
    calls: Vec<(u64, u64, u64)>,
}

impl Capture {
    fn new(case: &Value) -> Self {
        let frames = case["frames"].as_u64().unwrap() as usize;
        let mut spans = Vec::new();
        let mut at = 0;
        for block in case["blocks"].as_array().unwrap().iter().cycle() {
            let n = (block.as_u64().unwrap() as usize).min(frames - at);
            spans.push((at, n));
            at += n;
            if at == frames {
                break;
            }
        }
        let audio = case["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| {
                (
                    id.as_str().unwrap().to_owned(),
                    std::array::from_fn(|_| vec![0.0; frames]),
                )
            })
            .collect();
        Self {
            audio,
            calls: Vec::with_capacity(spans.len()),
            spans,
            state: vec![],
            gaps: vec![],
            latency: 0,
        }
    }

    fn measure<R>(&mut self, f: impl FnOnce() -> R) -> R {
        TRAFFIC.set(Some((0, 0)));
        let start = Instant::now();
        let value = f();
        let elapsed = start.elapsed().as_nanos() as u64;
        let (alloc, free) = TRAFFIC.replace(None).unwrap();
        self.calls.push((elapsed, alloc, free));
        value
    }
}

// =========================================================================
// Shared preallocated nodes (ImpulseSource, TapCapture, ExactGain, Monitor)
// =========================================================================

struct ImpulseSourceNode {
    audio: Arc<[Vec<f32>; 2]>,
    cursor: Arc<SharedTimelineCursor>,
}

impl CustomNode for ImpulseSourceNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let start = self.cursor.get().max(0) as usize;
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            let src_l = &self.audio[0];
            let src_r = &self.audio[1];
            for i in 0..frames {
                let idx = start + i;
                out_l[i] = src_l.get(idx).copied().unwrap_or(0.0);
                out_r[i] = src_r.get(idx).copied().unwrap_or(0.0);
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

struct ImpulseSourceFactory {
    spec: CustomNodeSpec,
    sources: BTreeMap<u32, Arc<[Vec<f32>; 2]>>,
    cursor: Arc<SharedTimelineCursor>,
}

impl ImpulseSourceFactory {
    fn new(sources: BTreeMap<u32, Arc<[Vec<f32>; 2]>>, cursor: Arc<SharedTimelineCursor>) -> Self {
        let spec = CustomNodeSpec {
            type_id: "rizz/lab/impulse-source".into(),
            display_name: "Impulse Source".into(),
            version: "1.0.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        Self {
            spec,
            sources,
            cursor,
        }
    }
    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for ImpulseSourceFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        _sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let id = config.get("source_id").unwrap_or(0.0).round() as u32;
        let audio = self
            .sources
            .get(&id)
            .cloned()
            .ok_or(GraphError::InvalidPreparation)?;
        Ok(Box::new(ImpulseSourceNode {
            audio,
            cursor: Arc::clone(&self.cursor),
        }))
    }
}

/// Zero-alloc pass-through audio tap node recording every rendered block into
/// a preallocated planar buffer readable via `export_resource` off-measurement.
struct TapCaptureNode {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    last_start: usize,
    last_len: usize,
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
                self.last_start = self.write;
                self.last_len = n;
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
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        match slot {
            RES_TAP_LAST_BLOCK => {
                let n = self.last_len.min(data_out.len() / 2);
                for i in 0..n {
                    data_out[i * 2] = self.buf_l[self.last_start + i];
                    data_out[i * 2 + 1] = self.buf_r[self.last_start + i];
                }
                if !meta_out.is_empty() {
                    meta_out[0] = n as f32;
                }
                Some((1.min(meta_out.len()), n * 2))
            }
            RES_TAP_FULL_L => {
                let off = offset as usize;
                let avail = self.write.saturating_sub(off);
                let n = avail.min(data_out.len());
                data_out[..n].copy_from_slice(&self.buf_l[off..off + n]);
                Some((0, n))
            }
            RES_TAP_FULL_R => {
                let off = offset as usize;
                let avail = self.write.saturating_sub(off);
                let n = avail.min(data_out.len());
                data_out[..n].copy_from_slice(&self.buf_r[off..off + n]);
                Some((0, n))
            }
            _ => None,
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        if self.buf_l.len() == prev.buf_l.len() {
            std::mem::swap(&mut self.buf_l, &mut prev.buf_l);
            std::mem::swap(&mut self.buf_r, &mut prev.buf_r);
            self.write = prev.write;
            self.last_start = prev.last_start;
            self.last_len = prev.last_len;
            true
        } else {
            false
        }
    }
}

struct TapCaptureFactory {
    spec: CustomNodeSpec,
    total_frames: usize,
}

impl TapCaptureFactory {
    fn new(total_frames: usize) -> Self {
        let spec = CustomNodeSpec {
            type_id: "rizz/lab/tap-capture".into(),
            display_name: "Tap Capture".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        Self { spec, total_frames }
    }
    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for TapCaptureFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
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
            last_start: 0,
            last_len: 0,
        }))
    }
}

/// Exact constant linear gain node (zero smoothing, bit-exact `s * gain`).
struct ExactGainNode {
    gain: f32,
}

impl CustomNode for ExactGainNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let input = ctx.input_audio(0);
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            if let Some([in_l, in_r]) = input {
                for i in 0..frames {
                    out_l[i] = in_l[i] * self.gain;
                    out_r[i] = in_r[i] * self.gain;
                }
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
}

struct ExactGainFactory {
    spec: CustomNodeSpec,
}

impl ExactGainFactory {
    fn new() -> Self {
        let spec = CustomNodeSpec {
            type_id: "rizz/lab/exact-gain".into(),
            display_name: "Exact Gain".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        Self { spec }
    }
    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for ExactGainFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        _sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let gain = config.get_f32("gain").unwrap_or(1.0);
        Ok(Box::new(ExactGainNode { gain }))
    }
}

/// Monitor injection node: mixes a preloaded monitor stereo buffer at unity
/// into the track input when `enabled == true` (live pass), counting mixed frames.
struct MonitorInjectNode {
    audio: Arc<[Vec<f32>; 2]>,
    cursor: Arc<SharedTimelineCursor>,
    enabled: bool,
    mixed: Arc<AtomicU64>,
}

impl CustomNode for MonitorInjectNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let start = self.cursor.get().max(0) as usize;
        let input = ctx.input_audio(0);
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            if let Some([in_l, in_r]) = input {
                out_l[..frames].copy_from_slice(&in_l[..frames]);
                out_r[..frames].copy_from_slice(&in_r[..frames]);
            } else {
                out_l[..frames].fill(0.0);
                out_r[..frames].fill(0.0);
            }
            if self.enabled {
                let mut added = 0u64;
                for i in 0..frames {
                    let idx = start + i;
                    if let (Some(&a), Some(&b)) = (self.audio[0].get(idx), self.audio[1].get(idx)) {
                        out_l[i] += a;
                        out_r[i] += b;
                        added += 1;
                    }
                }
                self.mixed.fetch_add(added, Ordering::Relaxed);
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

struct MonitorInjectFactory {
    spec: CustomNodeSpec,
    audio: Arc<[Vec<f32>; 2]>,
    cursor: Arc<SharedTimelineCursor>,
    mixed: Arc<AtomicU64>,
}

impl MonitorInjectFactory {
    fn new(
        audio: Arc<[Vec<f32>; 2]>,
        cursor: Arc<SharedTimelineCursor>,
        mixed: Arc<AtomicU64>,
    ) -> Self {
        let spec = CustomNodeSpec {
            type_id: "rizz/lab/monitor-inject".into(),
            display_name: "Monitor Inject".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        Self {
            spec,
            audio,
            cursor,
            mixed,
        }
    }
    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for MonitorInjectFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        _sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let enabled = config.get("enabled").unwrap_or(0.0) >= 0.5;
        Ok(Box::new(MonitorInjectNode {
            audio: Arc::clone(&self.audio),
            cursor: Arc::clone(&self.cursor),
            enabled,
            mixed: Arc::clone(&self.mixed),
        }))
    }
}

// =========================================================================
// RizzForgeNode: !Sync CustomNode hosting Generation on ExecutionPlan
// =========================================================================

struct ForgeBlockTelemetry {
    gates: [Option<(usize, LiveGate)>; 128],
    gate_count: usize,
    dropped_events: u64,
    unsupported_events: u64,
    invalid_samples: u64,
    last_lanes: [i32; 32],
    last_keys: [u16; 32],
    last_sustain: bool,
    last_sustained: [bool; 32],
    last_tail: bool,
    last_cutoff0: f32,
    last_bend: f64,
    last_pressure: f64,
    last_controls: [f64; PARAM_COUNT],
    sub_spans: [(usize, usize, [f64; 7]); 16],
    sub_span_count: usize,
}

impl Default for ForgeBlockTelemetry {
    fn default() -> Self {
        Self {
            gates: [None; 128],
            gate_count: 0,
            dropped_events: 0,
            unsupported_events: 0,
            invalid_samples: 0,
            last_lanes: [0; 32],
            last_keys: [0; 32],
            last_sustain: false,
            last_sustained: [false; 32],
            last_tail: false,
            last_cutoff0: 0.0,
            last_bend: 0.0,
            last_pressure: 0.0,
            last_controls: [0.0; PARAM_COUNT],
            sub_spans: [(0, 0, [0.0; 7]); 16],
            sub_span_count: 0,
        }
    }
}

struct RizzForgeNode {
    active: Box<Generation>,
    frame_cursor: Arc<AtomicI64>,
    pending_gates: [Option<AdapterEvent>; PENDING_EVENT_CAP],
    pending_gate_count: usize,
    pending_points: [(usize, f64); PENDING_EVENT_CAP],
    pending_point_count: usize,
    overflow_events: u64,
    overflow_release_panic: bool,
    overflow_all_notes_off: bool,
    overflow_sustain_up: Option<f64>,
    telemetry: ForgeBlockTelemetry,
    tempo_bpm: f64,
    anchor_frame_hi: u32,
    anchor_frame_lo: u32,
    anchor_ppq_hi: u32,
    anchor_ppq_lo: u32,
    transport_dirty: bool,
}

impl CustomNode for RizzForgeNode {
    fn send_event(&mut self, event: EventKind) {
        if !event.is_valid() {
            self.overflow_events += 1;
            return;
        }
        match event {
            EventKind::NoteOnId {
                channel,
                note,
                note_id,
                velocity,
            } => {
                if self.pending_gate_count < self.pending_gates.len() {
                    self.pending_gates[self.pending_gate_count] = Some(AdapterEvent::NoteOn {
                        sample: 0,
                        channel,
                        pitch: note,
                        note_id,
                        velocity,
                    });
                    self.pending_gate_count += 1;
                } else {
                    self.overflow_events += 1;
                }
            }
            EventKind::NoteOffId {
                channel,
                note,
                note_id,
            } => {
                if self.pending_gate_count < self.pending_gates.len() {
                    self.pending_gates[self.pending_gate_count] = Some(AdapterEvent::NoteOff {
                        sample: 0,
                        channel,
                        pitch: note,
                        note_id,
                    });
                    self.pending_gate_count += 1;
                } else {
                    // Never silently leave a stuck note on a dropped release,
                    // and never corrupt `pending_points` or allow queued same-frame
                    // onsets to survive the panic.
                    self.overflow_events += 1;
                    self.overflow_release_panic = true;
                }
            }
            EventKind::ControlChange {
                controller: 64,
                value,
                ..
            } => {
                if self.pending_point_count < self.pending_points.len() {
                    self.pending_points[self.pending_point_count] =
                        (live::SUSTAIN, f64::from(value) / 127.0);
                    self.pending_point_count += 1;
                } else {
                    self.overflow_events += 1;
                    // Never drop a pedal-up release silently on a full point queue.
                    if value < 64 {
                        self.overflow_sustain_up = Some(f64::from(value) / 127.0);
                    }
                }
            }
            EventKind::ControlChange {
                controller: 1,
                value,
                ..
            } => {
                if self.pending_point_count < self.pending_points.len() {
                    self.pending_points[self.pending_point_count] =
                        (live::WHEEL, f64::from(value) / 127.0);
                    self.pending_point_count += 1;
                } else {
                    self.overflow_events += 1;
                }
            }
            EventKind::ChannelPressure { pressure, .. } => {
                if self.pending_point_count < self.pending_points.len() {
                    self.pending_points[self.pending_point_count] =
                        (live::PRESSURE, f64::from(pressure) / 127.0);
                    self.pending_point_count += 1;
                } else {
                    self.overflow_events += 1;
                }
            }
            EventKind::Control {
                index: CTRL_BEND_RAW,
                value,
            } => {
                if self.pending_point_count < self.pending_points.len() {
                    self.pending_points[self.pending_point_count] =
                        (live::BEND, f64::from(value) / 16384.0);
                    self.pending_point_count += 1;
                } else {
                    self.overflow_events += 1;
                }
            }
            EventKind::Control { index, value }
                if (CTRL_PARAM_BASE..CTRL_PARAM_BASE + 7).contains(&index) =>
            {
                if self.pending_point_count < self.pending_points.len() {
                    self.pending_points[self.pending_point_count] =
                        ((index - CTRL_PARAM_BASE) as usize, f64::from(value));
                    self.pending_point_count += 1;
                } else {
                    self.overflow_events += 1;
                }
            }
            EventKind::AllNotesOff => {
                if self.pending_point_count < self.pending_points.len() {
                    self.pending_points[self.pending_point_count] = (live::ALL_NOTES_OFF, 0.0);
                    self.pending_point_count += 1;
                } else {
                    // Never drop an explicit AllNotesOff silently on a full point queue.
                    self.overflow_events += 1;
                    self.overflow_all_notes_off = true;
                }
            }
            EventKind::Panic => {
                if self.pending_point_count < self.pending_points.len() {
                    self.pending_points[self.pending_point_count] = (live::PANIC, 0.0);
                    self.pending_point_count += 1;
                } else {
                    // Never drop an explicit Panic silently on a full point queue.
                    self.overflow_events += 1;
                    self.overflow_release_panic = true;
                }
            }
            // Per-note pressure / expression are unsupported on Forge's global
            // performance controls: count & reject explicitly, never broadcast globally.
            EventKind::NoteExpression { .. } | EventKind::PolyPressure { .. } => {
                self.telemetry.unsupported_events += 1;
            }
            _ => {
                self.telemetry.unsupported_events += 1;
            }
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        match id {
            FORGE_PARAM_TEMPO_BPM => {
                self.tempo_bpm = f64::from(value);
                self.transport_dirty = true;
                true
            }
            FORGE_PARAM_ANCHOR_FRAME_HI => {
                self.anchor_frame_hi = value.to_bits();
                self.transport_dirty = true;
                true
            }
            FORGE_PARAM_ANCHOR_FRAME_LO => {
                self.anchor_frame_lo = value.to_bits();
                self.transport_dirty = true;
                true
            }
            FORGE_PARAM_ANCHOR_PPQ_HI => {
                self.anchor_ppq_hi = value.to_bits();
                self.transport_dirty = true;
                true
            }
            FORGE_PARAM_ANCHOR_PPQ_LO => {
                self.anchor_ppq_lo = value.to_bits();
                self.transport_dirty = true;
                true
            }
            _ => false,
        }
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            FORGE_PARAM_TEMPO_BPM => Some(self.tempo_bpm as f32),
            FORGE_PARAM_ANCHOR_FRAME_HI => Some(f32::from_bits(self.anchor_frame_hi)),
            FORGE_PARAM_ANCHOR_FRAME_LO => Some(f32::from_bits(self.anchor_frame_lo)),
            FORGE_PARAM_ANCHOR_PPQ_HI => Some(f32::from_bits(self.anchor_ppq_hi)),
            FORGE_PARAM_ANCHOR_PPQ_LO => Some(f32::from_bits(self.anchor_ppq_lo)),
            _ => None,
        }
    }

    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let n = frames as i32;
        let base = self.frame_cursor.load(Ordering::Relaxed);
        let values = &self.active.params.values;
        let render = &mut self.active.render;

        if self.transport_dirty {
            self.transport_dirty = false;
            let frame_bits =
                (u64::from(self.anchor_frame_hi) << 32) | u64::from(self.anchor_frame_lo);
            let anchor_frame = frame_bits as i64;
            let ppq_bits = (u64::from(self.anchor_ppq_hi) << 32) | u64::from(self.anchor_ppq_lo);
            let ppq = f64::from_bits(ppq_bits);
            if let Some(node) = &mut render.node {
                node.set_live_transport(self.tempo_bpm, anchor_frame, ppq);
            }
        }

        render.adapter_events.clear();
        render.automation.reset(values);
        let overflow_panic = self.overflow_release_panic;
        let overflow_all_off = self.overflow_all_notes_off;
        let overflow_sustain_up = self.overflow_sustain_up.take();
        self.overflow_release_panic = false;
        self.overflow_all_notes_off = false;
        if overflow_panic {
            // Drop all queued gates on this frame so no queued onset can
            // survive the overflow-triggered Panic inside `merge_and_convert`.
            for i in 0..self.pending_gate_count {
                self.pending_gates[i] = None;
            }
            self.pending_gate_count = 0;
        } else {
            for i in 0..self.pending_gate_count {
                if let Some(ev) = self.pending_gates[i].take() {
                    live::push_adapter(render, ev);
                }
            }
            self.pending_gate_count = 0;
        }

        for i in 0..self.pending_point_count {
            let (index, val) = self.pending_points[i];
            render.automation.push(index, 0, val, n);
        }
        self.pending_point_count = 0;
        if let Some(sustain_val) = overflow_sustain_up {
            let before = render.automation.count[live::SUSTAIN];
            render.automation.push(live::SUSTAIN, 0, sustain_val, n);
            if render.automation.count[live::SUSTAIN] == before && before > 0 {
                // Destination sustain lane was itself saturated (`MAX_POINTS`);
                // replace the final sustain point at this offset so pedal-up
                // is never silently dropped.
                render.automation.points[live::SUSTAIN][before - 1] = (0, sustain_val);
            }
        }
        if overflow_all_off {
            let before = render.automation.count[live::ALL_NOTES_OFF];
            render.automation.push(live::ALL_NOTES_OFF, 0, 0.0, n);
            if render.automation.count[live::ALL_NOTES_OFF] == before && before > 0 {
                render.automation.points[live::ALL_NOTES_OFF][before - 1] = (0, 0.0);
            }
        }
        if overflow_panic {
            let before = render.automation.count[live::PANIC];
            render.automation.push(live::PANIC, 0, 0.0, n);
            if render.automation.count[live::PANIC] == before && before > 0 {
                render.automation.points[live::PANIC][before - 1] = (0, 0.0);
            }
        }

        render.sort_adapter_events();
        render.merge_and_convert(n);

        for gate in &render.live_events {
            if self.telemetry.gate_count < self.telemetry.gates.len() {
                self.telemetry.gates[self.telemetry.gate_count] =
                    Some((base as usize + gate.sample as usize, gate.gate));
                self.telemetry.gate_count += 1;
            }
        }

        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            let _ = render.render_live_block(base, &mut out_l[..frames], &mut out_r[..frames]);
        }
        render.finish_control_levels(n);
        live::flush_automation_params(values, &render.automation, n);

        self.telemetry.dropped_events = render.dropped_events + self.overflow_events;
        if let Some(node) = render.node.as_ref() {
            self.telemetry.invalid_samples = node.invalid_samples();
            self.telemetry.last_tail = node.has_pending_tail();
            self.telemetry.last_cutoff0 = node.cutoff_hz(0);
        }
        self.telemetry.last_lanes = render.lanes.lane_note_id;
        self.telemetry.last_keys = render.lanes.lane_key;
        self.telemetry.last_sustain = render.lanes.sustain;
        self.telemetry.last_sustained = render.lanes.sustained;
        self.telemetry.last_bend = render.automation.final_value(live::BEND, n);
        self.telemetry.last_pressure = render.automation.final_value(live::PRESSURE, n);
        for i in 0..PARAM_COUNT {
            self.telemetry.last_controls[i] = render.automation.final_value(i, n);
        }
        if self.telemetry.sub_span_count < self.telemetry.sub_spans.len() {
            let mut c7 = [0.0f64; 7];
            c7.copy_from_slice(&self.telemetry.last_controls[..7]);
            self.telemetry.sub_spans[self.telemetry.sub_span_count] =
                (base as usize, base as usize + frames, c7);
            self.telemetry.sub_span_count += 1;
        }

        self.frame_cursor
            .store(base + frames as i64, Ordering::Relaxed);
    }

    fn apply_command(&mut self, command: u32, _args: &[f32]) -> bool {
        if command == CMD_CLEAR_GATES {
            self.telemetry.gate_count = 0;
            self.telemetry.sub_span_count = 0;
            true
        } else {
            false
        }
    }

    fn export_resource(
        &self,
        slot: u32,
        _kind: u32,
        _offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        if slot == RES_FORGE_CONTROLS {
            let spans = self.telemetry.sub_span_count;
            let needed = PARAM_COUNT * 2 + spans * (2 + 7 * 2);
            if meta_out.is_empty() || data_out.len() < needed {
                return None;
            }
            meta_out[0] = spans as f32;
            let mut cur = 0;
            for &v in &self.telemetry.last_controls {
                let bits = v.to_bits();
                data_out[cur] = f32::from_bits((bits >> 32) as u32);
                data_out[cur + 1] = f32::from_bits(bits as u32);
                cur += 2;
            }
            for &(s, e, c7) in &self.telemetry.sub_spans[..spans] {
                data_out[cur] = s as f32;
                data_out[cur + 1] = e as f32;
                cur += 2;
                for &v in &c7 {
                    let bits = v.to_bits();
                    data_out[cur] = f32::from_bits((bits >> 32) as u32);
                    data_out[cur + 1] = f32::from_bits(bits as u32);
                    cur += 2;
                }
            }
            return Some((1, cur));
        }
        if slot != RES_FORGE_TELEMETRY || meta_out.len() < 11 {
            return None;
        }
        let bend_bits = self.telemetry.last_bend.to_bits();
        let pres_bits = self.telemetry.last_pressure.to_bits();
        meta_out[0] = self.telemetry.gate_count as f32;
        meta_out[1] = self.telemetry.dropped_events as f32;
        meta_out[2] = self.telemetry.invalid_samples as f32;
        meta_out[3] = if self.telemetry.last_sustain {
            1.0
        } else {
            0.0
        };
        meta_out[4] = if self.telemetry.last_tail { 1.0 } else { 0.0 };
        meta_out[5] = self.telemetry.last_cutoff0;
        meta_out[6] = f32::from_bits((bend_bits >> 32) as u32);
        meta_out[7] = f32::from_bits(bend_bits as u32);
        meta_out[8] = f32::from_bits((pres_bits >> 32) as u32);
        meta_out[9] = f32::from_bits(pres_bits as u32);
        meta_out[10] = self.telemetry.unsupported_events as f32;

        // data_out layout: [32 lanes (i32 bits), 32 keys, 32 sustained, gate_count * 5 floats]
        let needed = 96 + self.telemetry.gate_count * 5;
        if data_out.len() < needed {
            return None;
        }
        for i in 0..32 {
            data_out[i] = f32::from_bits(self.telemetry.last_lanes[i] as u32);
            data_out[32 + i] = f32::from(self.telemetry.last_keys[i]);
            data_out[64 + i] = if self.telemetry.last_sustained[i] {
                1.0
            } else {
                0.0
            };
        }
        let mut cursor = 96;
        for g in self.telemetry.gates[..self.telemetry.gate_count]
            .iter()
            .flatten()
        {
            let (at, gate) = *g;
            data_out[cursor] = at as f32;
            match gate {
                LiveGate::NoteOn {
                    lane,
                    key,
                    velocity,
                } => {
                    data_out[cursor + 1] = 1.0;
                    data_out[cursor + 2] = lane as f32;
                    data_out[cursor + 3] = f32::from(key);
                    data_out[cursor + 4] = velocity;
                }
                LiveGate::NoteOff { lane } => {
                    data_out[cursor + 1] = 2.0;
                    data_out[cursor + 2] = lane as f32;
                    data_out[cursor + 3] = 0.0;
                    data_out[cursor + 4] = 0.0;
                }
                LiveGate::Panic => {
                    data_out[cursor + 1] = 3.0;
                    data_out[cursor + 2] = 0.0;
                    data_out[cursor + 3] = 0.0;
                    data_out[cursor + 4] = 0.0;
                }
            }
            cursor += 5;
        }
        Some((11, needed))
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        let (Some(new_node), Some(old_node)) =
            (&mut self.active.render.node, &mut prev.active.render.node)
        else {
            return false;
        };
        if !new_node.transfer_from(old_node) {
            return false;
        }
        std::mem::swap(&mut self.active.render.lanes, &mut prev.active.render.lanes);
        std::mem::swap(
            &mut self.active.render.automation,
            &mut prev.active.render.automation,
        );
        self.active.render.all_notes_level = prev.active.render.all_notes_level;
        self.active.render.panic_level = prev.active.render.panic_level;
        self.active.render.frame = prev.active.render.frame;
        for (i, slot) in self.active.params.values.iter().enumerate() {
            if let Some(old_slot) = prev.active.params.values.get(i) {
                slot.store(old_slot.load(Ordering::Relaxed), Ordering::Relaxed);
            }
        }
        self.tempo_bpm = prev.tempo_bpm;
        self.anchor_frame_hi = prev.anchor_frame_hi;
        self.anchor_frame_lo = prev.anchor_frame_lo;
        self.anchor_ppq_hi = prev.anchor_ppq_hi;
        self.anchor_ppq_lo = prev.anchor_ppq_lo;
        true
    }
}

struct RizzForgeFactory {
    spec: CustomNodeSpec,
    patch: String,
    params: [f64; PARAM_COUNT],
    frame_cursor: Arc<AtomicI64>,
}

impl RizzForgeFactory {
    fn new(patch: String, params: [f64; PARAM_COUNT], frame_cursor: Arc<AtomicI64>) -> Self {
        let spec = CustomNodeSpec {
            type_id: "rizz/lab/forge".into(),
            display_name: "Rizz Forge".into(),
            version: "0.9.2".into(),
            inputs: vec![CustomPortSpec {
                name: "midi".into(),
                signal: SignalKind::Midi,
            }],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![
                CustomParamSpec::float(
                    FORGE_PARAM_TEMPO_BPM,
                    "tempo",
                    "Tempo",
                    1.0,
                    999.0,
                    120.0,
                    "bpm",
                ),
                CustomParamSpec::float(
                    FORGE_PARAM_ANCHOR_FRAME_HI,
                    "anchor_frame_hi",
                    "Anchor Frame Hi",
                    f32::MIN,
                    f32::MAX,
                    0.0,
                    "",
                ),
                CustomParamSpec::float(
                    FORGE_PARAM_ANCHOR_FRAME_LO,
                    "anchor_frame_lo",
                    "Anchor Frame Lo",
                    f32::MIN,
                    f32::MAX,
                    0.0,
                    "",
                ),
                CustomParamSpec::float(
                    FORGE_PARAM_ANCHOR_PPQ_HI,
                    "anchor_ppq_hi",
                    "PPQ Hi",
                    f32::MIN,
                    f32::MAX,
                    0.0,
                    "",
                ),
                CustomParamSpec::float(
                    FORGE_PARAM_ANCHOR_PPQ_LO,
                    "anchor_ppq_lo",
                    "PPQ Lo",
                    f32::MIN,
                    f32::MAX,
                    0.0,
                    "",
                ),
            ],
        };
        Self {
            spec,
            patch,
            params,
            frame_cursor,
        }
    }
    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for RizzForgeFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let mut control = ControlState::new(Arc::new(ParameterBank::new(self.params)));
        control.sample_rate = sr.round() as u32;
        control.maxblock = mf.max(512);
        let active = control
            .prepare_generation(&self.patch, self.params)
            .map_err(|_| GraphError::InvalidPreparation)?;
        Ok(Box::new(RizzForgeNode {
            active,
            frame_cursor: Arc::clone(&self.frame_cursor),
            pending_gates: [None; PENDING_EVENT_CAP],
            pending_gate_count: 0,
            pending_points: [(0, 0.0); PENDING_EVENT_CAP],
            pending_point_count: 0,
            overflow_events: 0,
            overflow_release_panic: false,
            overflow_all_notes_off: false,
            overflow_sustain_up: None,
            telemetry: ForgeBlockTelemetry::default(),
            tempo_bpm: 120.0,
            anchor_frame_hi: 0,
            anchor_frame_lo: 0,
            anchor_ppq_hi: 0,
            anchor_ppq_lo: 0,
            transport_dirty: false,
        }))
    }
}

// =========================================================================
// Exact LinearSmoother + DelayLine for tempo-history
// =========================================================================

struct ExactLinearSmoother {
    current: f32,
    target: f32,
    start: f32,
    remaining: u32,
    ramp_len: u32,
}

impl ExactLinearSmoother {
    fn new(value: f32, ms: f32, sample_rate: u32) -> Self {
        let n = (f64::from(ms) * 1e-3 * f64::from(sample_rate)).round();
        let ramp_len = if n.is_finite() && n > 0.0 {
            n as u32
        } else {
            0
        };
        Self {
            current: value,
            target: value,
            start: value,
            remaining: 0,
            ramp_len,
        }
    }
    fn set_target(&mut self, target: f32) {
        if target == self.target {
            return;
        }
        self.target = target;
        if self.ramp_len == 0 {
            self.current = target;
            self.remaining = 0;
        } else {
            self.remaining = self.ramp_len;
            self.start = self.current;
        }
    }
    #[inline]
    fn next_value(&mut self) -> f32 {
        if self.remaining > 0 {
            self.remaining -= 1;
            if self.remaining == 0 {
                self.current = self.target;
            } else {
                let k = f64::from(self.ramp_len - self.remaining) / f64::from(self.ramp_len);
                self.current = (f64::from(self.start)
                    + (f64::from(self.target) - f64::from(self.start)) * k)
                    as f32;
            }
        }
        self.current
    }
}

struct ExactStereoDelay {
    l: Vec<f32>,
    r: Vec<f32>,
    pos: usize,
}

impl ExactStereoDelay {
    fn new(len: usize) -> Self {
        Self {
            l: vec![0.0; len],
            r: vec![0.0; len],
            pos: 0,
        }
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = self.l.len();
        if n == 0 {
            return;
        }
        for (sl, sr) in left.iter_mut().zip(right.iter_mut()) {
            std::mem::swap(&mut self.l[self.pos], sl);
            std::mem::swap(&mut self.r[self.pos], sr);
            self.pos += 1;
            if self.pos == n {
                self.pos = 0;
            }
        }
    }
}

// =========================================================================
// Forge cases: forge-expression, tempo-history, swap-active
// =========================================================================

fn compile_forge_plan(
    factory: &RizzForgeFactory,
    add_unity_bus: bool,
) -> Result<ExecutionPlan, String> {
    let mut reg = NodeRegistry::new();
    let spec = factory.spec_arc();
    reg.register(RizzForgeFactory {
        spec: (*spec).clone(),
        patch: factory.patch.clone(),
        params: factory.params,
        frame_cursor: Arc::clone(&factory.frame_cursor),
    })
    .map_err(|e| format!("{e:?}"))?;

    let mut nodes = vec![
        NodeSpec {
            id: 1,
            kind: NodeKind::Custom {
                spec,
                config: CustomNodeConfig::new(),
            },
        },
        NodeSpec {
            id: 3,
            kind: NodeKind::Output,
        },
    ];
    let mut connections = Vec::new();
    if add_unity_bus {
        nodes.push(NodeSpec {
            id: 2,
            kind: NodeKind::FixedGain { gain: 1.0 },
        });
        connections.push(Connection {
            from: 1,
            output_port: 0,
            to: 2,
            input_port: 0,
        });
        connections.push(Connection {
            from: 2,
            output_port: 0,
            to: 3,
            input_port: 0,
        });
    } else {
        connections.push(Connection {
            from: 1,
            output_port: 0,
            to: 3,
            input_port: 0,
        });
    }
    let graph = GraphDescription { nodes, connections };
    graph
        .compile_with_registry(RATE as f32, 512, false, None, &reg)
        .map_err(|e| format!("{e:?}"))
}

fn decode_timed_event(event: &Value, base: usize) -> Result<Option<TimedEvent>, String> {
    let offset = (event[0].as_u64().ok_or("frame")? as usize - base) as u32;
    let field = |i: usize| event[i].as_i64().ok_or_else(|| "integer field".to_owned());
    let kind = match event[1].as_str().ok_or("event")? {
        "on" => EventKind::NoteOnId {
            channel: field(2)? as u8,
            note: field(3)? as u8,
            note_id: field(4)? as i32,
            velocity: event[5].as_f64().ok_or("velocity")? as f32,
        },
        "off" => EventKind::NoteOffId {
            channel: field(2)? as u8,
            note: field(3)? as u8,
            note_id: field(4)? as i32,
        },
        "cc64" => EventKind::ControlChange {
            channel: field(2)? as u8,
            controller: 64,
            value: field(3)? as u8,
        },
        "wheel" => EventKind::ControlChange {
            channel: field(2)? as u8,
            controller: 1,
            value: field(3)? as u8,
        },
        "control" => {
            let index = field(2)?;
            let value = event[3].as_f64().ok_or("value")?;
            if !(0..7).contains(&index) || !(0.0..=1.0).contains(&value) {
                return Err("control range".into());
            }
            EventKind::Control {
                index: CTRL_PARAM_BASE + index as u8,
                value: value as f32,
            }
        }
        "pressure" => EventKind::ChannelPressure {
            channel: field(2)? as u8,
            pressure: field(3)? as u8,
        },
        "pitch14" => EventKind::Control {
            index: CTRL_BEND_RAW,
            value: field(3)? as f32,
        },
        "all_notes_off" => EventKind::AllNotesOff,
        "panic" => EventKind::Panic,
        "tempo" | "fader_db" | "swap" | "program" | "reject-stale-generation" => return Ok(None),
        _ => return Err("unmapped event".into()),
    };
    Ok(Some(TimedEvent {
        offset: offset as usize,
        node: 1,
        kind,
    }))
}

fn run_forge_case(case: &Value) -> Result<Capture, String> {
    let preset_name = case["preset"].as_str().ok_or("preset")?;
    let preset = presets::find(preset_name).ok_or("unknown preset")?;
    if let Some(index) = case["factory_index"].as_u64()
        && presets::ALL.get(index as usize).map(|p| p.name) != Some(preset.name)
    {
        return Err("catalog drift".into());
    }
    let is_music = case["id"]
        .as_str()
        .is_some_and(|id| id.starts_with("music-"));
    let mut cap = Capture::new(case);
    let patch = preset.patch_json();
    let params = live::patch_parameters(&patch);
    let frame_cursor = Arc::new(AtomicI64::new(0));
    let factory = RizzForgeFactory::new(patch.clone(), params, Arc::clone(&frame_cursor));
    let mut plan = compile_forge_plan(&factory, false)?;
    let mut plan_generation: u64 = 1;
    let mut tx_ring = ParameterTransactionRing::default();
    let mut tx_scratch = Vec::with_capacity(64);
    let silence = [0.0f32; 512];

    if is_music {
        cap.state.push(json!({
            "patch_blake3": blake3::hash(patch.as_bytes()).to_hex().to_string(),
            "params": params,
            "node_latency": plan.latency_samples(),
        }));
    } else {
        cap.state.push(json!({
            "backend": "manifold-core::ExecutionPlan",
            "params": params.to_vec(),
            "node_latency": plan.latency_samples(),
        }));
    }

    let events = case["events"].as_array().ok_or("events")?;
    for event in events {
        if matches!(event[1].as_str(), Some("swap" | "program"))
            && !cap.spans.iter().any(|(s, _)| event[0] == *s)
        {
            return Err("generation change not at boundary".into());
        }
    }
    let mut tempos = Vec::new();
    let mut faders = Vec::new();
    for event in events {
        let at = event[0].as_i64().ok_or("sample")?;
        match event[1].as_str() {
            Some("tempo") => tempos.push((
                at,
                TempoBpm::new(event[2].as_f64().ok_or("bpm")?).map_err(|_| "bpm")?,
            )),
            Some("fader_db") => faders.push((
                at,
                rizz_dsp::db_to_lin(event[2].as_f64().ok_or("db")? as f32),
            )),
            _ => (),
        }
    }

    cap.latency = case["latency"].as_u64().unwrap_or(0) as usize;
    let latency = cap.latency;
    let mut delay = ExactStereoDelay::new(latency);
    let mut fader = ExactLinearSmoother::new(1.0, MASTER_MIX_PARAMS[0].smoothing_ms, RATE);
    let total_frames = case["frames"].as_u64().unwrap() as usize;
    let mut hist_pos = vec![-1_i64; latency.max(1)];
    let mut hist_bpm = vec![TempoBpm::DEFAULT; latency.max(1)];
    let mut hist_write = 0usize;
    let mut clock = vec![(-1_i64, 0_f64, 0_f32); total_frames];
    let mut bpm = TempoBpm::DEFAULT;
    let mut anchor = (0_i64, 0_f64);

    match case["id"].as_str() {
        Some("forge-expression") => {
            cap.gaps
                .push("Adapter performance controls are global, not per MIDI channel".into());
        }
        Some("tempo-history") => {
            cap.gaps.push(
                "Component chain: ExecutionPlan ForgeNode + delay/history/smoother; no document tempo plan swap"
                    .into(),
            );
        }
        Some("swap-active") => {
            // Full coverage: same-identity swap + real unity-bus topology swap + stale-gen rejection!
        }
        Some(id) if id.starts_with("music-") => {}
        _ => return Err("unknown Forge scenario".into()),
    }

    let (mut l, mut r) = ([0.0f32; 512], [0.0f32; 512]);
    let mut meta_buf = [0.0f32; 16];
    let mut data_buf = [0.0f32; 1024];
    let mut ctrl_meta = [0.0f32; 4];
    let mut ctrl_data = [0.0f32; 512];

    for (start, len) in cap.spans.clone() {
        let end = start + len;
        let swap = events.iter().find(|e| e[0] == start && e[1] == "swap");
        let program = events.iter().find(|e| e[0] == start && e[1] == "program");
        let swap_kind = swap.and_then(|e| e.get(2)).and_then(Value::as_str);
        let mut replacement = if let Some(change) = program {
            let new_patch = presets::find(change[2].as_str().ok_or("program")?)
                .ok_or("unknown program")?
                .patch_json();
            let new_params = live::patch_parameters(&new_patch);
            let prog_factory =
                RizzForgeFactory::new(new_patch, new_params, Arc::clone(&frame_cursor));
            Some((compile_forge_plan(&prog_factory, false)?, false))
        } else if let Some(kind) = swap_kind {
            Some((compile_forge_plan(&factory, kind == "add-unity-bus")?, true))
        } else {
            None
        };
        let reject_stale = events
            .iter()
            .any(|e| e[0] == start && e[1] == "reject-stale-generation");
        if reject_stale {
            tx_ring
                .submit_single(
                    plan_generation.saturating_sub(1),
                    0,
                    ParameterEdit {
                        node: 1,
                        param_id: FORGE_PARAM_TEMPO_BPM,
                        value: 60.0,
                    },
                )
                .map_err(|e| format!("stale submit: {e:?}"))?;
        }

        let mut cuts = vec![start];
        cuts.extend(
            tempos
                .iter()
                .map(|(at, _)| *at as usize)
                .filter(|&at| start < at && at < end),
        );
        cuts.push(end);

        let mut parts: Vec<(usize, usize, Vec<TimedEvent>)> = Vec::new();
        for pair in cuts.windows(2) {
            let (base, stop) = (pair[0], pair[1]);
            let mut timed = Vec::new();
            for e in events {
                if (base..stop).contains(&(e[0].as_u64().ok_or("offset")? as usize))
                    && let Some(ev) = decode_timed_event(e, base)?
                {
                    timed.push(ev);
                }
            }
            parts.push((base, stop, timed));
        }

        if !plan.apply_node_command(1, CMD_CLEAR_GATES, &[]) {
            return Err("clear_gates failed".into());
        }

        let mut stale_rejected_here = 0usize;
        let ok = cap.measure(|| {
            if let Some((mut next, do_transfer)) = replacement.take() {
                if do_transfer {
                    let transferred = next.transfer_live_state_from(&mut plan);
                    if transferred == 0 {
                        return false;
                    }
                }
                std::mem::swap(&mut plan, &mut next);
                replacement = Some((next, do_transfer));
                plan_generation += 1;
            }
            if reject_stale {
                tx_scratch.clear();
                let summary = tx_ring.drain_for_block(plan_generation, len, &mut tx_scratch);
                stale_rejected_here = summary.rejected_stale;
            }

            for (base, stop, timed) in &parts {
                let (base, stop) = (*base, *stop);
                let n = stop - base;
                if let Some(&(_, next)) = tempos.iter().find(|(at, _)| *at == base as i64) {
                    anchor.1 += (base as i64 - anchor.0) as f64 * bpm.get() / 2_880_000.0;
                    anchor.0 = base as i64;
                    bpm = next;
                    let frame_bits = anchor.0 as u64;
                    let ppq_bits = anchor.1.to_bits();
                    plan.set_parameter(1, FORGE_PARAM_TEMPO_BPM, bpm.get() as f32);
                    plan.set_parameter(
                        1,
                        FORGE_PARAM_ANCHOR_FRAME_HI,
                        f32::from_bits((frame_bits >> 32) as u32),
                    );
                    plan.set_parameter(
                        1,
                        FORGE_PARAM_ANCHOR_FRAME_LO,
                        f32::from_bits(frame_bits as u32),
                    );
                    plan.set_parameter(
                        1,
                        FORGE_PARAM_ANCHOR_PPQ_HI,
                        f32::from_bits((ppq_bits >> 32) as u32),
                    );
                    plan.set_parameter(
                        1,
                        FORGE_PARAM_ANCHOR_PPQ_LO,
                        f32::from_bits(ppq_bits as u32),
                    );
                }
                frame_cursor.store(base as i64, Ordering::Relaxed);
                let sil = &silence[..n];
                let (left, right) = (
                    &mut l[base - start..stop - start],
                    &mut r[base - start..stop - start],
                );
                if plan
                    .process_with_events([sil, sil], [left, right], timed)
                    .is_err()
                {
                    return false;
                }

                if latency != 0 {
                    delay.process(left, right);
                    for i in 0..n {
                        let cur_pos = (base + i) as i64;
                        let (del_pos, del_bpm) = (hist_pos[hist_write], hist_bpm[hist_write]);
                        hist_pos[hist_write] = cur_pos;
                        hist_bpm[hist_write] = bpm;
                        hist_write += 1;
                        if hist_write == latency {
                            hist_write = 0;
                        }
                        if let Some(&(_, target)) =
                            faders.iter().find(|(frame, _)| *frame == del_pos)
                        {
                            fader.set_target(target);
                        }
                        let gain = fader.next_value();
                        clock[base + i] = (del_pos, del_bpm.get(), gain);
                        left[i] *= gain;
                        right[i] *= gain;
                    }
                }
            }
            true
        });
        drop(replacement); // Retire old plan strictly off audio thread.

        if !ok {
            return Err(format!("render/transfer failed at {start}"));
        }
        if reject_stale && stale_rejected_here != 1 {
            return Err(format!(
                "expected stale rejection at {start}, got {stale_rejected_here}"
            ));
        }

        let [left, right] = cap.audio.get_mut("master").ok_or("master")?;
        left[start..end].copy_from_slice(&l[..len]);
        right[start..end].copy_from_slice(&r[..len]);

        let Some((_m, _d)) =
            plan.export_node_resource(1, RES_FORGE_TELEMETRY, 0, 0, &mut meta_buf, &mut data_buf)
        else {
            return Err("missing forge telemetry".into());
        };
        let gate_count = meta_buf[0] as usize;
        let dropped = meta_buf[1] as u64;
        let invalid = meta_buf[2] as u64;
        let unsupported = meta_buf[10] as u64;
        if dropped != 0 || invalid != 0 {
            return Err(format!(
                "forge dropped={dropped} invalid={invalid} at {start}"
            ));
        }
        let sustain = meta_buf[3] >= 0.5;
        let tail = meta_buf[4] >= 0.5;
        let cutoff0 = meta_buf[5];
        let bend = f64::from_bits(
            (u64::from(meta_buf[6].to_bits()) << 32) | u64::from(meta_buf[7].to_bits()),
        );
        let pressure = f64::from_bits(
            (u64::from(meta_buf[8].to_bits()) << 32) | u64::from(meta_buf[9].to_bits()),
        );
        let mut lanes = [0i32; 32];
        let mut keys = [0u16; 32];
        let mut sustained = [false; 32];
        for i in 0..32 {
            lanes[i] = data_buf[i].to_bits() as i32;
            keys[i] = data_buf[32 + i] as u16;
            sustained[i] = data_buf[64 + i] >= 0.5;
        }
        let mut emitted = Vec::with_capacity(gate_count);
        for g in 0..gate_count {
            let off = 96 + g * 5;
            let at = data_buf[off] as usize;
            match data_buf[off + 1] as u32 {
                1 => emitted.push(json!([
                    at,
                    "on",
                    data_buf[off + 2] as usize,
                    data_buf[off + 3] as u8,
                    data_buf[off + 4]
                ])),
                2 => emitted.push(json!([at, "off", data_buf[off + 2] as usize])),
                3 => emitted.push(json!([at, "panic"])),
                _ => {}
            }
        }

        let mut row = if is_music {
            if unsupported != 0 {
                return Err(format!("forge unsupported_events={unsupported} at {start}"));
            }
            json!({
                "end": end,
                "transfer": swap.is_some(),
                "gates": emitted,
                "lanes": lanes,
                "keys": keys,
                "sustain": sustain,
                "sustained": sustained,
                "tail": tail,
                "cutoff0": cutoff0,
                "bend": bend,
                "pressure": pressure,
            })
        } else {
            json!({
                "end": end,
                "transfer": swap.is_some(),
                "stale_rejected": stale_rejected_here,
                "unsupported_events": unsupported,
                "gates": emitted,
                "lanes": lanes,
                "keys": keys,
                "sustain": sustain,
                "sustained": sustained,
                "tail": tail,
                "cutoff0": cutoff0,
                "bend": bend,
                "pressure": pressure,
            })
        };
        if case.get("factory_index").is_some() {
            let Some((_, _)) = plan.export_node_resource(
                1,
                RES_FORGE_CONTROLS,
                0,
                0,
                &mut ctrl_meta,
                &mut ctrl_data,
            ) else {
                return Err("missing forge controls telemetry".into());
            };
            let span_count = ctrl_meta[0] as usize;
            let mut controls = Vec::with_capacity(PARAM_COUNT);
            let mut cur = 0;
            for _ in 0..PARAM_COUNT {
                let bits = (u64::from(ctrl_data[cur].to_bits()) << 32)
                    | u64::from(ctrl_data[cur + 1].to_bits());
                controls.push(f64::from_bits(bits));
                cur += 2;
            }
            let mut sub_spans = Vec::with_capacity(span_count);
            for _ in 0..span_count {
                let s = ctrl_data[cur] as usize;
                let e = ctrl_data[cur + 1] as usize;
                cur += 2;
                let mut c7 = [0.0f64; 7];
                for slot in &mut c7 {
                    let bits = (u64::from(ctrl_data[cur].to_bits()) << 32)
                        | u64::from(ctrl_data[cur + 1].to_bits());
                    *slot = f64::from_bits(bits);
                    cur += 2;
                }
                sub_spans.push((s, e, c7));
            }
            let value_at_frame = |frame: usize, idx: usize| -> f64 {
                for &(s, e, c7) in &sub_spans {
                    if (s..e).contains(&frame) {
                        return c7[idx];
                    }
                }
                controls[idx]
            };
            let mut edges = Vec::new();
            for event in events.iter().filter(|e| e[1] == "control") {
                let at = event[0].as_u64().ok_or("frame")? as usize;
                let index = event[2].as_u64().ok_or("index")? as usize;
                for frame in [at.saturating_sub(1), at] {
                    if (start..end).contains(&frame) && index < 7 {
                        edges.push(json!([frame, index, value_at_frame(frame, index)]));
                    }
                }
            }
            row["program"] = json!(program.map(|e| &e[2]));
            row["controls"] = json!(controls);
            row["automation_edges"] = json!(edges);
        }
        cap.state.push(row);
    }

    if latency != 0 {
        let mut changes = Vec::new();
        for (i, &(at, b, gain)) in clock.iter().enumerate() {
            let expected = if i < latency {
                -1
            } else {
                (i - latency) as i64
            };
            if at != expected || (at >= 0 && b != if at < 23999 { 120.0 } else { 90.0 }) {
                return Err(format!("wrong clock at {i}"));
            }
            if (23998..=24002).contains(&at) {
                changes.push((i, at, b, gain));
            }
        }
        cap.state.push(json!({"clock_edges": changes}));
    }

    Ok(cap)
}

// =========================================================================
// Routing cases: pdc-continuity, monitor-exclusion, nested-key
// =========================================================================

fn load_impulses(case: &Value, name: &str, frames: usize) -> Result<Arc<[Vec<f32>; 2]>, String> {
    let points: Vec<(usize, f32, f32)> = serde_json::from_value(case["inputs"][name].clone())
        .map_err(|e| format!("{name} input: {e}"))?;
    let mut audio = [vec![0.0f32; frames], vec![0.0f32; frames]];
    for (frame, l, r) in points {
        if frame >= frames || !l.is_finite() || !r.is_finite() {
            return Err(format!("invalid {name} impulse at frame {frame}"));
        }
        audio[0][frame] += l;
        audio[1][frame] += r;
    }
    Ok(Arc::new(audio))
}

fn run_pdc_continuity(case: &Value) -> Result<Capture, String> {
    let mut cap = Capture::new(case);
    let frames = case["frames"].as_u64().unwrap() as usize;
    let slow_delay = case["latency_frames"]["slow"]
        .as_u64()
        .ok_or("slow delay")? as usize;
    let fast_audio = load_impulses(case, "fast", frames)?;
    let slow_audio = load_impulses(case, "slow", frames)?;
    let cursor = Arc::new(SharedTimelineCursor::new(0));

    let compile_pair = || -> Result<ExecutionPlan, String> {
        let mut reg = NodeRegistry::new();
        let mut sources = BTreeMap::new();
        sources.insert(1, Arc::clone(&fast_audio));
        sources.insert(2, Arc::clone(&slow_audio));
        let src_f = ImpulseSourceFactory::new(sources, Arc::clone(&cursor));
        let src_spec = src_f.spec_arc();
        reg.register(src_f).map_err(|e| format!("{e:?}"))?;

        let strip_f = TrackStripFactory::new();
        let strip_spec = strip_f.spec_arc();
        reg.register(strip_f).map_err(|e| format!("{e:?}"))?;

        let lat_f = LatencyTestNodeFactory::new();
        let lat_spec = lat_f.spec_arc();
        reg.register(lat_f).map_err(|e| format!("{e:?}"))?;

        let tap_f = TapCaptureFactory::new(frames);
        let tap_spec = tap_f.spec_arc();
        reg.register(tap_f).map_err(|e| format!("{e:?}"))?;

        let master_f = MasterOutFactory::new();
        let master_spec = master_f.spec_arc();
        reg.register(master_f).map_err(|e| format!("{e:?}"))?;

        let strip_cfg = CustomNodeConfig::new()
            .with("volume_db", 0.0)
            .with("pan", 0.0)
            .with("audible", 1.0)
            .with("is_bus", 0.0)
            .with("use_engine_pan", 1.0);

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::Custom {
                        spec: Arc::clone(&src_spec),
                        config: CustomNodeConfig::new().with("source_id", 1.0),
                    },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: Arc::clone(&strip_spec),
                        config: strip_cfg.clone(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: Arc::clone(&tap_spec),
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Custom {
                        spec: src_spec,
                        config: CustomNodeConfig::new().with("source_id", 2.0),
                    },
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::Custom {
                        spec: lat_spec,
                        config: CustomNodeConfig::new()
                            .with("latency", slow_delay as f64)
                            .with("enabled", 1.0),
                    },
                },
                NodeSpec {
                    id: 6,
                    kind: NodeKind::Custom {
                        spec: strip_spec,
                        config: strip_cfg,
                    },
                },
                NodeSpec {
                    id: 7,
                    kind: NodeKind::Custom {
                        spec: tap_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 8,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                },
                NodeSpec {
                    id: 9,
                    kind: NodeKind::Custom {
                        spec: master_spec,
                        config: CustomNodeConfig::new().with("volume_db", 0.0),
                    },
                },
                NodeSpec {
                    id: 10,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 8,
                    input_port: 0,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
                Connection {
                    from: 5,
                    output_port: 0,
                    to: 6,
                    input_port: 0,
                },
                Connection {
                    from: 6,
                    output_port: 0,
                    to: 7,
                    input_port: 0,
                },
                Connection {
                    from: 7,
                    output_port: 0,
                    to: 8,
                    input_port: 1,
                },
                Connection {
                    from: 8,
                    output_port: 0,
                    to: 9,
                    input_port: 0,
                },
                Connection {
                    from: 9,
                    output_port: 0,
                    to: 10,
                    input_port: 0,
                },
            ],
        };
        graph
            .compile_with_limits(
                RATE as f32,
                512,
                false,
                None,
                &reg,
                CompileLimits::default(),
            )
            .map_err(|e| format!("{e:?}"))
    };

    let mut plan = compile_pair()?;
    let mut replacement = Some(compile_pair()?);
    cap.latency = plan.latency_samples();
    cap.state.push(json!({
        "backend": "manifold-core::ExecutionPlan",
        "latency": cap.latency,
        "pdc_bytes": plan.pdc_buffer_bytes(),
    }));

    let silence = [0.0f32; 512];
    let (mut l, mut r) = ([0.0f32; 512], [0.0f32; 512]);
    let mut meta_buf = [0.0f32; 4];
    let mut tap_buf = [0.0f32; 1024];

    for (at, n) in cap.spans.clone() {
        let mut retired_holder: Option<ExecutionPlan> = None;
        let swapped = cap.measure(|| {
            let mut did_swap = false;
            if at == 1024
                && let Some(mut next) = replacement.take()
            {
                let moved = next.transfer_live_state_from(&mut plan);
                debug_assert!(moved > 0);
                std::mem::swap(&mut plan, &mut next);
                retired_holder = Some(next);
                did_swap = true;
            }
            cursor.set(at as i64);
            let sil = &silence[..n];
            plan.process([sil, sil], [&mut l[..n], &mut r[..n]]);
            did_swap
        });
        let retired_ok = retired_holder.is_some();
        drop(retired_holder); // Drop retired plan strictly off audio thread.

        if at == 1024 {
            cap.state.push(json!({
                "frame": at,
                "installed_recompile": swapped,
                "retired_original": retired_ok,
            }));
        }
        let [ml, mr] = cap.audio.get_mut("master").ok_or("master")?;
        ml[at..at + n].copy_from_slice(&l[..n]);
        mr[at..at + n].copy_from_slice(&r[..n]);

        for (name, tap_id) in [("fast", 3u64), ("slow", 7u64)] {
            if let Some((_, count)) = plan.export_node_resource(
                tap_id,
                RES_TAP_LAST_BLOCK,
                0,
                0,
                &mut meta_buf,
                &mut tap_buf,
            ) {
                for i in 0..(count / 2) {
                    let sl = tap_buf[i * 2];
                    let sr = tap_buf[i * 2 + 1];
                    if sl != 0.0 || sr != 0.0 {
                        cap.state.push(json!({
                            "frame": at + i,
                            "raw_post_fader": name,
                            "lr": [sl, sr],
                        }));
                    }
                }
            }
        }
    }
    Ok(cap)
}

fn run_monitor_exclusion(case: &Value) -> Result<Capture, String> {
    let mut cap = Capture::new(case);
    let frames = case["frames"].as_u64().unwrap() as usize;
    let playback_delay = case["latency_frames"]["playback"]
        .as_u64()
        .ok_or("playback delay")? as usize;
    let mon_audio = load_impulses(case, "monitor", frames)?;
    let silent_audio = Arc::new([vec![0.0f32; frames], vec![0.0f32; frames]]);
    let cursor = Arc::new(SharedTimelineCursor::new(0));
    let mixed = Arc::new(AtomicU64::new(0));

    let compile_mon = |with_monitor: bool| -> Result<ExecutionPlan, String> {
        let mut reg = NodeRegistry::new();
        let mut sources = BTreeMap::new();
        sources.insert(1, Arc::clone(&silent_audio));
        let src_f = ImpulseSourceFactory::new(sources, Arc::clone(&cursor));
        let src_spec = src_f.spec_arc();
        reg.register(src_f).map_err(|e| format!("{e:?}"))?;

        let mon_f = MonitorInjectFactory::new(
            Arc::clone(&mon_audio),
            Arc::clone(&cursor),
            Arc::clone(&mixed),
        );
        let mon_spec = mon_f.spec_arc();
        reg.register(mon_f).map_err(|e| format!("{e:?}"))?;

        let strip_f = TrackStripFactory::new();
        let strip_spec = strip_f.spec_arc();
        reg.register(strip_f).map_err(|e| format!("{e:?}"))?;

        let lat_f = LatencyTestNodeFactory::new();
        let lat_spec = lat_f.spec_arc();
        reg.register(lat_f).map_err(|e| format!("{e:?}"))?;

        let master_f = MasterOutFactory::new();
        let master_spec = master_f.spec_arc();
        reg.register(master_f).map_err(|e| format!("{e:?}"))?;

        let strip_cfg = CustomNodeConfig::new()
            .with("volume_db", 0.0)
            .with("pan", 0.0)
            .with("audible", 1.0)
            .with("is_bus", 0.0)
            .with("use_engine_pan", 1.0);

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::Custom {
                        spec: Arc::clone(&src_spec),
                        config: CustomNodeConfig::new().with("source_id", 1.0),
                    },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: mon_spec,
                        config: CustomNodeConfig::new()
                            .with("enabled", if with_monitor { 1.0 } else { 0.0 }),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: Arc::clone(&strip_spec),
                        config: strip_cfg.clone(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Custom {
                        spec: src_spec,
                        config: CustomNodeConfig::new().with("source_id", 1.0),
                    },
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::Custom {
                        spec: lat_spec,
                        config: CustomNodeConfig::new()
                            .with("latency", playback_delay as f64)
                            .with("enabled", 1.0),
                    },
                },
                NodeSpec {
                    id: 6,
                    kind: NodeKind::Custom {
                        spec: strip_spec,
                        config: strip_cfg,
                    },
                },
                NodeSpec {
                    id: 7,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                },
                NodeSpec {
                    id: 8,
                    kind: NodeKind::Custom {
                        spec: master_spec,
                        config: CustomNodeConfig::new().with("volume_db", 0.0),
                    },
                },
                NodeSpec {
                    id: 9,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 7,
                    input_port: 0,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
                Connection {
                    from: 5,
                    output_port: 0,
                    to: 6,
                    input_port: 0,
                },
                Connection {
                    from: 6,
                    output_port: 0,
                    to: 7,
                    input_port: 1,
                },
                Connection {
                    from: 7,
                    output_port: 0,
                    to: 8,
                    input_port: 0,
                },
                Connection {
                    from: 8,
                    output_port: 0,
                    to: 9,
                    input_port: 0,
                },
            ],
        };
        graph
            .compile_with_limits(
                RATE as f32,
                512,
                false,
                None,
                &reg,
                CompileLimits::default(),
            )
            .map_err(|e| format!("{e:?}"))
    };

    let mut live_plan = compile_mon(true)?;
    cap.latency = live_plan.latency_samples();
    let silence = [0.0f32; 512];
    let (mut l, mut r) = ([0.0f32; 512], [0.0f32; 512]);
    for (at, n) in cap.spans.clone() {
        cap.measure(|| {
            cursor.set(at as i64);
            let sil = &silence[..n];
            live_plan.process([sil, sil], [&mut l[..n], &mut r[..n]]);
        });
        let [ll, lr] = cap.audio.get_mut("live").ok_or("live")?;
        ll[at..at + n].copy_from_slice(&l[..n]);
        lr[at..at + n].copy_from_slice(&r[..n]);
    }

    let mut offline_plan = compile_mon(false)?;
    for (at, n) in cap.spans.clone() {
        cursor.set(at as i64);
        let sil = &silence[..n];
        offline_plan.process([sil, sil], [&mut l[..n], &mut r[..n]]);
        let [ml, mr] = cap.audio.get_mut("master").ok_or("master")?;
        ml[at..at + n].copy_from_slice(&l[..n]);
        mr[at..at + n].copy_from_slice(&r[..n]);
    }

    cap.state.push(json!({
        "backend": "manifold-core::ExecutionPlan",
        "monitor_frames": mixed.load(Ordering::Relaxed),
        "offline_frames": frames,
    }));
    Ok(cap)
}

const COMPRESSOR_PARAMS: &[(&str, f32)] = &[
    ("threshold_db", -18.0),
    ("ratio", 4.0),
    ("knee_db", 6.0),
    ("attack_ms", 0.1),
    ("release_ms", 120.0),
    ("makeup_db", 0.0),
    ("mix", 100.0),
    ("detector", 0.0),
    ("key", 1.0),
    ("key_hp", 0.0),
    ("key_hp_hz", 80.0),
];
const LIMITER_PARAMS: &[(&str, f32)] = &[
    ("drive_db", 12.0),
    ("ceiling_db", -1.0),
    ("release_ms", 100.0),
];

struct RizzScoredForgeNode {
    node: ForgeNode,
    cursor: Arc<SharedTimelineCursor>,
    positions: Vec<i64>,
}

impl CustomNode for RizzScoredForgeNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.positions.len());
        let start = self.cursor.get();
        for (i, slot) in self.positions[..frames].iter_mut().enumerate() {
            *slot = start + i as i64;
        }
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.node.render(
                &self.positions[..frames],
                &mut out_l[..frames],
                &mut out_r[..frames],
            );
        }
    }

    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }

    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }

    fn latency_samples(&self) -> usize {
        self.node.latency_frames() as usize
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        self.node.transfer_from(&mut prev.node)
    }
}

struct RizzScoredForgeFactory {
    spec: CustomNodeSpec,
    doc: Document,
    track_id: TrackId,
    slot: NativeInstrumentSlot,
    time_map: ConstantTempoMap,
    cursor: Arc<SharedTimelineCursor>,
}

impl RizzScoredForgeFactory {
    fn new(
        doc: Document,
        track_id: TrackId,
        slot: NativeInstrumentSlot,
        time_map: ConstantTempoMap,
        cursor: Arc<SharedTimelineCursor>,
    ) -> Self {
        let spec = CustomNodeSpec {
            type_id: "rizz/lab/scored-forge".into(),
            display_name: "Rizz Scored Forge".into(),
            version: "0.9.2".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        Self {
            spec,
            doc,
            track_id,
            slot,
            time_map,
            cursor,
        }
    }

    fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for RizzScoredForgeFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let track = self
            .doc
            .track(self.track_id)
            .ok_or(GraphError::InvalidPreparation)?;
        let mut banks = RecipeBanks::default();
        let (patch, notes) =
            BoundSource::live_midi(&self.doc, track, &self.slot, &self.time_map, &mut banks)
                .map_err(|_| GraphError::InvalidPreparation)?;
        let node = ForgeNode::prepare(self.time_map, patch, &notes)
            .map_err(|_| GraphError::InvalidPreparation)?;
        Ok(Box::new(RizzScoredForgeNode {
            node,
            cursor: Arc::clone(&self.cursor),
            positions: vec![0; mf.max(512)],
        }))
    }
}

fn describe_builtin_slot(slot: &DeviceSlot, kind: BuiltinKind, latency: u32) -> Value {
    let proc = rizz_dsp::create_builtin(kind).expect("builtin processor");
    let descs = proc.params();
    let mut snapshot = Vec::with_capacity(descs.len());
    for d in descs {
        let value = slot.params().get(d.key).unwrap_or(d.default);
        snapshot.push(json!({
            "key": d.key,
            "name": d.name,
            "unit": d.unit,
            "min": d.min,
            "max": d.max,
            "default": d.default,
            "scale": d.scale,
            "smoothing_ms": d.smoothing_ms,
            "choices": d.choices,
            "value": value,
        }));
    }
    json!({
        "device": slot.id(),
        "kind": kind.type_str(),
        "enabled": slot.enabled(),
        "latency": latency,
        "parameters": snapshot,
    })
}

fn run_nested_key(case: &Value) -> Result<Capture, String> {
    let mut cap = Capture::new(case);
    let frames = case["frames"].as_u64().unwrap() as usize;
    let inner_delay = case["latency_frames"]["inner"].as_u64().ok_or("inner")? as usize;
    let ret_delay = case["latency_frames"]["return"].as_u64().ok_or("return")? as usize;
    let key_delay = case["latency_frames"]["key"].as_u64().ok_or("key")? as usize;
    let is_music_graph = case["id"]
        .as_str()
        .is_some_and(|id| id.starts_with("music-graph-"));

    let dry_audio = load_impulses(case, "dry", frames)?;
    let key_audio = load_impulses(case, "key", frames)?;
    let cursor = Arc::new(SharedTimelineCursor::new(0));

    // When `forge_notes` is provided (`music-graph-*`), build the exact Document
    // track + Forge slot so `RizzScoredForgeFactory` compiles the identical Forge
    // score via `BoundSource::live_midi` and state metadata matches `routing.rs`.
    let time_map = ConstantTempoMap::new(TempoBpm::DEFAULT, RATE).map_err(|_| "time map")?;
    let mut forge_doc_bundle: Option<(Document, TrackId, NativeInstrumentSlot)> = None;
    let mut music_graph_doc: Option<(Document, Arc<DeviceSlot>, Arc<DeviceSlot>)> = None;

    if is_music_graph || case.get("forge_notes").is_some() {
        let make_slot = |index: u128, kind: BuiltinKind, params_slice: &[(&str, f32)]| {
            let mut params = ParamValues::new();
            for &(k, v) in params_slice {
                params = params.with(k, v);
            }
            Arc::new(
                DeviceSlot::new(DeviceId::from_u128(index), DeviceKind::Builtin(kind))
                    .with_params(params),
            )
        };
        let compressor = make_slot(401, BuiltinKind::Compressor, COMPRESSOR_PARAMS);
        let limiter = make_slot(402, BuiltinKind::Limiter, LIMITER_PARAMS);
        let make_media = |doc: Document,
                          index: u128,
                          name: &str,
                          audio: &[Vec<f32>; 2]|
         -> Result<(Document, Track), String> {
            let mut hash = blake3::Hasher::new();
            for sample in audio.iter().flatten() {
                hash.update(&sample.to_le_bytes());
            }
            let mid = MediaId::from_u128(100 + index);
            let mref = MediaRef::new(
                mid,
                format!("{name}.wav"),
                Blake3Hex::new(hash.finalize().to_string()).map_err(|e| e.to_string())?,
                2,
                RATE,
                24_000,
            )
            .map_err(|e| e.to_string())?;
            let clip = Clip::new(ClipId::from_u128(200 + index), mid, Ticks(0), Ticks(960))
                .map_err(|e| e.to_string())?;
            let t = Track::new(TrackId::from_u128(index), name, Rgb::new(1, 2, 3))
                .with_clip(Arc::new(clip));
            Ok((doc.with_media(Arc::new(mref)), t))
        };
        let doc0 = Document::new(ProjectMeta::new(
            ProjectId::from_u128(500),
            "Routing reference",
            "2026-12-11T00:00:00Z",
            "1",
        ));
        let (doc0, mut dry) = make_media(doc0, 1, "dry", &dry_audio)?;
        let (doc0, key) = make_media(doc0, 2, "key", &key_audio)?;
        let mut forge_slot_opt = None;
        if let Some(notes) = case.get("forge_notes") {
            let preset = presets::find(case["preset"].as_str().ok_or("preset")?)
                .ok_or("unknown factory patch")?;
            let fields = json!({"org.rizzdaw.pattern": {
                "version": 1,
                "instrument": "synth",
                "midi": {
                    "version": 1,
                    "tone": "Silk",
                    "bars": 1,
                    "step": 240,
                    "root": 0,
                    "scale": "Chromatic",
                    "notes": notes
                }
            }});
            let clip = dry.clips()[0]
                .as_ref()
                .clone()
                .with_passthrough(Passthrough::from_json(fields.to_string()));
            let canonical_patch = serde_json::to_string(
                &serde_json::from_str::<Value>(&preset.patch_json()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            let slot = NativeInstrumentSlot {
                id: DeviceId::from_u128(400),
                enabled: true,
                patch_json: canonical_patch,
            };
            forge_slot_opt = Some(slot.clone());
            dry = dry
                .with_clips(vec![Arc::new(clip)])
                .with_native_instrument(Some(slot))
                .with_passthrough(Passthrough::from_json(
                    r#"{"org.rizzdaw.live-midi":1}"#.to_owned(),
                ));
        }
        let add_delay_slot = |t: Track| {
            let id = DeviceId::from_u128(300 + t.id().as_uuid().as_u128());
            t.with_devices(vec![Arc::new(DeviceSlot::new(
                id,
                DeviceKind::Builtin(BuiltinKind::GainPan),
            ))])
        };
        let key = add_delay_slot(key.with_mute(true));
        let inner = add_delay_slot(Track::new(
            TrackId::from_u128(3),
            "inner",
            Rgb::new(1, 2, 3),
        ));
        let ret = add_delay_slot(Track::new(
            TrackId::from_u128(4),
            "return",
            Rgb::new(1, 2, 3),
        ));
        let outer = Track::new(TrackId::from_u128(5), "outer", Rgb::new(1, 2, 3))
            .with_devices(vec![Arc::clone(&compressor)]);
        let dry = MixPatch {
            output: Some(inner.id()),
            ..MixPatch::default()
        }
        .apply(&dry)?;
        let inner = MixPatch {
            role: MixRole::Group,
            output: Some(outer.id()),
            sends: vec![MixSend {
                target: ret.id(),
                db: -6.0,
                tap: MixTap::PostFader,
            }],
            ..MixPatch::default()
        }
        .apply(&inner)?;
        let ret = MixPatch {
            role: MixRole::Return,
            output: Some(outer.id()),
            ..MixPatch::default()
        }
        .apply(&ret)?;
        let outer = MixPatch {
            role: MixRole::Group,
            device_keys: vec![DeviceKey {
                device: compressor.id(),
                source: key.id(),
                tap: MixTap::PreFader,
            }],
            ..MixPatch::default()
        }
        .apply(&outer)?;
        let dry_id = dry.id();
        let doc = doc0
            .with_tracks(
                [dry, key, inner, ret, outer]
                    .into_iter()
                    .map(Arc::new)
                    .collect(),
            )
            .with_master(Arc::new(
                MasterBus::new().with_devices(vec![Arc::clone(&limiter)]),
            ));
        if let Some(slot) = forge_slot_opt {
            forge_doc_bundle = Some((doc.clone(), dry_id, slot));
        }
        music_graph_doc = Some((doc, compressor, limiter));
    }

    let compile_nested = || -> Result<ExecutionPlan, String> {
        let mut reg = NodeRegistry::new();
        let mut sources = BTreeMap::new();
        sources.insert(1, Arc::clone(&dry_audio));
        sources.insert(2, Arc::clone(&key_audio));
        let src_f = ImpulseSourceFactory::new(sources, Arc::clone(&cursor));
        let src_spec = src_f.spec_arc();
        reg.register(src_f).map_err(|e| format!("{e:?}"))?;

        let dry_node_spec = if let Some((doc, tid, slot)) = &forge_doc_bundle {
            let ff = RizzScoredForgeFactory::new(
                doc.clone(),
                *tid,
                slot.clone(),
                time_map,
                Arc::clone(&cursor),
            );
            let spec = ff.spec_arc();
            reg.register(ff).map_err(|e| format!("{e:?}"))?;
            NodeSpec {
                id: 1,
                kind: NodeKind::Custom {
                    spec,
                    config: CustomNodeConfig::new(),
                },
            }
        } else {
            NodeSpec {
                id: 1,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&src_spec),
                    config: CustomNodeConfig::new().with("source_id", 1.0),
                },
            }
        };

        let strip_f = TrackStripFactory::new();
        let strip_spec = strip_f.spec_arc();
        reg.register(strip_f).map_err(|e| format!("{e:?}"))?;

        let lat_f = LatencyTestNodeFactory::new();
        let lat_spec = lat_f.spec_arc();
        reg.register(lat_f).map_err(|e| format!("{e:?}"))?;

        let tap_f = TapCaptureFactory::new(frames);
        let tap_spec = tap_f.spec_arc();
        reg.register(tap_f).map_err(|e| format!("{e:?}"))?;

        let gain_f = ExactGainFactory::new();
        let gain_spec = gain_f.spec_arc();
        reg.register(gain_f).map_err(|e| format!("{e:?}"))?;

        let comp_f = BuiltinNodeFactory::new(BuiltinKind::Compressor);
        let comp_spec = comp_f.spec_arc();
        reg.register(comp_f).map_err(|e| format!("{e:?}"))?;

        let lim_f = BuiltinNodeFactory::new(BuiltinKind::Limiter);
        let lim_spec = lim_f.spec_arc();
        reg.register(lim_f).map_err(|e| format!("{e:?}"))?;

        let master_f = MasterOutFactory::new();
        let master_spec = master_f.spec_arc();
        reg.register(master_f).map_err(|e| format!("{e:?}"))?;

        let track_strip_cfg = CustomNodeConfig::new()
            .with("volume_db", 0.0)
            .with("pan", 0.0)
            .with("audible", 1.0)
            .with("is_bus", 0.0)
            .with("use_engine_pan", 1.0);
        let bus_strip_cfg = CustomNodeConfig::new()
            .with("volume_db", 0.0)
            .with("pan", 0.0)
            .with("audible", 1.0)
            .with("is_bus", 1.0)
            .with("use_engine_pan", 1.0);

        let mut comp_cfg = CustomNodeConfig::new().with("enabled", 1.0);
        for &(k, v) in COMPRESSOR_PARAMS {
            comp_cfg = comp_cfg.with(k, f64::from(v));
        }
        let mut lim_cfg = CustomNodeConfig::new().with("enabled", 1.0);
        for &(k, v) in LIMITER_PARAMS {
            lim_cfg = lim_cfg.with(k, f64::from(v));
        }

        let graph = GraphDescription {
            nodes: vec![
                dry_node_spec,
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: Arc::clone(&strip_spec),
                        config: track_strip_cfg,
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: Arc::clone(&tap_spec),
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Custom {
                        spec: Arc::clone(&lat_spec),
                        config: CustomNodeConfig::new()
                            .with("latency", inner_delay as f64)
                            .with("enabled", 1.0),
                    },
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::Custom {
                        spec: Arc::clone(&strip_spec),
                        config: bus_strip_cfg.clone(),
                    },
                },
                NodeSpec {
                    id: 6,
                    kind: NodeKind::Custom {
                        spec: gain_spec,
                        config: CustomNodeConfig::new()
                            .with("gain", f64::from(volume_to_linear(-6.0))),
                    },
                },
                NodeSpec {
                    id: 7,
                    kind: NodeKind::Custom {
                        spec: Arc::clone(&lat_spec),
                        config: CustomNodeConfig::new()
                            .with("latency", ret_delay as f64)
                            .with("enabled", 1.0),
                    },
                },
                NodeSpec {
                    id: 8,
                    kind: NodeKind::Custom {
                        spec: Arc::clone(&strip_spec),
                        config: bus_strip_cfg.clone(),
                    },
                },
                NodeSpec {
                    id: 9,
                    kind: NodeKind::Custom {
                        spec: Arc::clone(&tap_spec),
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 10,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                },
                NodeSpec {
                    id: 11,
                    kind: NodeKind::Custom {
                        spec: src_spec,
                        config: CustomNodeConfig::new().with("source_id", 2.0),
                    },
                },
                NodeSpec {
                    id: 12,
                    kind: NodeKind::Custom {
                        spec: lat_spec,
                        config: CustomNodeConfig::new()
                            .with("latency", key_delay as f64)
                            .with("enabled", 1.0),
                    },
                },
                NodeSpec {
                    id: 13,
                    kind: NodeKind::Custom {
                        spec: comp_spec,
                        config: comp_cfg,
                    },
                },
                NodeSpec {
                    id: 14,
                    kind: NodeKind::Custom {
                        spec: strip_spec,
                        config: bus_strip_cfg,
                    },
                },
                NodeSpec {
                    id: 15,
                    kind: NodeKind::Custom {
                        spec: tap_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 16,
                    kind: NodeKind::Custom {
                        spec: lim_spec,
                        config: lim_cfg,
                    },
                },
                NodeSpec {
                    id: 17,
                    kind: NodeKind::Custom {
                        spec: master_spec,
                        config: CustomNodeConfig::new().with("volume_db", 0.0),
                    },
                },
                NodeSpec {
                    id: 18,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
                Connection {
                    from: 5,
                    output_port: 0,
                    to: 6,
                    input_port: 0,
                },
                Connection {
                    from: 6,
                    output_port: 0,
                    to: 7,
                    input_port: 0,
                },
                Connection {
                    from: 7,
                    output_port: 0,
                    to: 8,
                    input_port: 0,
                },
                Connection {
                    from: 8,
                    output_port: 0,
                    to: 9,
                    input_port: 0,
                },
                Connection {
                    from: 5,
                    output_port: 0,
                    to: 10,
                    input_port: 0,
                },
                Connection {
                    from: 9,
                    output_port: 0,
                    to: 10,
                    input_port: 1,
                },
                Connection {
                    from: 11,
                    output_port: 0,
                    to: 12,
                    input_port: 0,
                },
                Connection {
                    from: 10,
                    output_port: 0,
                    to: 13,
                    input_port: 0,
                },
                Connection {
                    from: 12,
                    output_port: 0,
                    to: 13,
                    input_port: 1,
                },
                Connection {
                    from: 13,
                    output_port: 0,
                    to: 14,
                    input_port: 0,
                },
                Connection {
                    from: 14,
                    output_port: 0,
                    to: 15,
                    input_port: 0,
                },
                Connection {
                    from: 15,
                    output_port: 0,
                    to: 16,
                    input_port: 0,
                },
                Connection {
                    from: 16,
                    output_port: 0,
                    to: 17,
                    input_port: 0,
                },
                Connection {
                    from: 17,
                    output_port: 0,
                    to: 18,
                    input_port: 0,
                },
            ],
        };

        graph
            .compile_with_limits(
                RATE as f32,
                512,
                false,
                None,
                &reg,
                CompileLimits::default(),
            )
            .map_err(|e| format!("{e:?}"))
    };

    let mut plan = compile_nested()?;
    let swap_at = case["recompile_at"].as_u64().map(|v| v as usize);
    let mut replacement = if swap_at.is_some() {
        Some(compile_nested()?)
    } else {
        None
    };

    let master_insert_frames = 128usize;
    cap.latency = plan.latency_samples();
    let stems_meta = [
        ("stem-dry", TrackId::from_u128(1), 3u64, cap.latency),
        (
            "stem-return",
            TrackId::from_u128(4),
            9u64,
            master_insert_frames,
        ),
        (
            "stem-outer",
            TrackId::from_u128(5),
            15u64,
            master_insert_frames,
        ),
    ];

    if is_music_graph {
        let (doc, compressor, limiter) =
            music_graph_doc.as_ref().ok_or("missing music-graph doc")?;
        let outer_dep = inner_delay + ret_delay;
        let track_insert = |name: &str| -> u32 {
            match name {
                "key" => key_delay as u32,
                "inner" => inner_delay as u32,
                "return" => ret_delay as u32,
                _ => 0,
            }
        };
        let track_post = |name: &str| -> usize {
            match name {
                "dry" => cap.latency,
                "key" => outer_dep + master_insert_frames - key_delay,
                "inner" => ret_delay + master_insert_frames,
                "return" => master_insert_frames,
                "outer" => master_insert_frames,
                _ => 0,
            }
        };
        let mut tracks_json = Vec::new();
        for t in doc.tracks() {
            let main_comp = match t.name() {
                "key" => outer_dep.saturating_sub(key_delay),
                "inner" => ret_delay,
                _ => 0,
            };
            tracks_json.push(json!({
                "name": t.name(),
                "track": t.id(),
                "mix": MixPatch::read(t)?,
                "volume_db": t.volume_db().get(),
                "pan": t.pan(),
                "mute": t.mute(),
                "insert_frames": track_insert(t.name()),
                "main_compensation": main_comp,
                "post_fader_delay": track_post(t.name()),
            }));
        }
        cap.state.push(json!({
            "tracks": tracks_json,
            "master_insert_frames": master_insert_frames,
            "master_volume_db": doc.master().volume_db().get(),
            "transport": "rolling from frame 0 without start fade; no latency trim",
            "pure_delays": case["latency_frames"],
        }));
        cap.state.push(json!({
            "outer": describe_builtin_slot(compressor, BuiltinKind::Compressor, 0),
            "master": describe_builtin_slot(limiter, BuiltinKind::Limiter, master_insert_frames as u32),
            "stems": stems_meta.iter().map(|(name, id, _, _)| json!([name, id])).collect::<Vec<_>>(),
            "tap": "simultaneous post-fader before parent sum, delivered at raw frame + post_fader_delay",
        }));
    } else {
        let comp_params_json: Vec<Value> = COMPRESSOR_PARAMS
            .iter()
            .map(|&(k, v)| json!({"key": k, "value": v}))
            .collect();
        let lim_params_json: Vec<Value> = LIMITER_PARAMS
            .iter()
            .map(|&(k, v)| json!({"key": k, "value": v}))
            .collect();
        cap.state.push(json!({
            "backend": "manifold-core::ExecutionPlan",
            "master_insert_frames": master_insert_frames,
            "pdc_bytes": plan.pdc_buffer_bytes(),
        }));
        cap.state.push(json!({
            "outer": {"parameters": comp_params_json},
            "master": {"parameters": lim_params_json},
            "stems": stems_meta.iter().map(|(name, id, _, _)| json!([name, id])).collect::<Vec<_>>(),
        }));
    }

    let silence = [0.0f32; 512];
    let (mut l, mut r) = ([0.0f32; 512], [0.0f32; 512]);
    let mut key_peak = 0.0f32;
    for (at, n) in cap.spans.clone() {
        let mut retired_holder: Option<ExecutionPlan> = None;
        cap.measure(|| {
            if swap_at == Some(at)
                && let Some(mut next) = replacement.take()
            {
                let moved = next.transfer_live_state_from(&mut plan);
                debug_assert!(moved > 0);
                std::mem::swap(&mut plan, &mut next);
                retired_holder = Some(next);
            }
            cursor.set(at as i64);
            let sil = &silence[..n];
            plan.process([sil, sil], [&mut l[..n], &mut r[..n]]);
        });
        let retired_ok = retired_holder.is_some();
        drop(retired_holder); // Retire original plan strictly off audio thread.
        if swap_at == Some(at) {
            if !retired_ok {
                return Err("original graph not retired".into());
            }
            cap.state.push(json!({
                "installed_recompile": at,
                "retired_original": retired_ok,
            }));
        }
        let [ml, mr] = cap.audio.get_mut("master").ok_or("master")?;
        ml[at..at + n].copy_from_slice(&l[..n]);
        mr[at..at + n].copy_from_slice(&r[..n]);
        if let Some(pk) = plan.node_meter(13, 0) {
            key_peak = key_peak.max(pk);
        }
    }

    let mut meta_buf = [0.0f32; 4];
    let mut buf_l = vec![0.0f32; frames];
    let mut buf_r = vec![0.0f32; frames];
    for (name, _, tap_id, post_fader_delay) in stems_meta {
        let (_, nl) = plan
            .export_node_resource(tap_id, RES_TAP_FULL_L, 0, 0, &mut meta_buf, &mut buf_l)
            .ok_or("missing stem l")?;
        let (_, nr) = plan
            .export_node_resource(tap_id, RES_TAP_FULL_R, 0, 0, &mut meta_buf, &mut buf_r)
            .ok_or("missing stem r")?;
        let n = nl.min(nr);
        let [dst_l, dst_r] = cap.audio.get_mut(name).ok_or("missing stem")?;
        for i in 0..n {
            let target = i + post_fader_delay;
            if target < frames {
                dst_l[target] = buf_l[i];
                dst_r[target] = buf_r[i];
            }
        }
    }

    cap.state
        .push(json!({"max_compensated_key_meter": key_peak}));
    Ok(cap)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let case: Value = serde_json::from_str(&std::env::args().nth(1).ok_or("missing lab case")?)?;
    // Positive control: prove allocator guard observes real alloc + free.
    TRAFFIC.set(Some((0, 0)));
    drop(std::hint::black_box(Box::new(73_u64)));
    if !matches!(TRAFFIC.replace(None), Some((1.., 1..))) {
        return Err("guard inactive".into());
    }
    let cap = match case["id"].as_str() {
        Some("forge-expression" | "swap-active" | "tempo-history") => run_forge_case(&case)?,
        Some("pdc-continuity") => run_pdc_continuity(&case)?,
        Some("monitor-exclusion") => run_monitor_exclusion(&case)?,
        Some("nested-key") => run_nested_key(&case)?,
        Some(id) if id.starts_with("music-graph-") => run_nested_key(&case)?,
        Some(id) if id.starts_with("music-") => run_forge_case(&case)?,
        _ => return Err("unknown live fixture".into()),
    };
    if cap.calls.len() != cap.spans.len() {
        return Err("callback count mismatch".into());
    }
    let mut stream = io::BufWriter::new(io::stdout().lock());
    for output in case["outputs"].as_array().unwrap() {
        let [l, r] = &cap.audio[output.as_str().unwrap()];
        for (left, right) in l.iter().zip(r) {
            stream.write_all(&left.to_le_bytes())?;
            stream.write_all(&right.to_le_bytes())?;
        }
    }
    serde_json::to_writer(
        &mut stream,
        &json!({
            "case": case,
            "state": cap.state,
            "gaps": cap.gaps,
            "latency": cap.latency,
            "spans": cap.spans,
            "calls": cap.calls,
        }),
    )?;
    stream.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_position_anchor_frame_exact_past_f32_mantissa_and_overflow_explicit() {
        let patch = live::factory_patch();
        let params = live::patch_parameters(&patch);
        let cursor = Arc::new(AtomicI64::new(0));
        let factory = RizzForgeFactory::new(patch, params, Arc::clone(&cursor));
        let mut plan = compile_forge_plan(&factory, false).unwrap();

        // 16_777_217 exceeds exact f32 mantissa (2^24); hi/lo preserves exact i64 bits.
        let long_frame: i64 = 16_777_217;
        let bits = long_frame as u64;
        assert!(plan.set_parameter(
            1,
            FORGE_PARAM_ANCHOR_FRAME_HI,
            f32::from_bits((bits >> 32) as u32)
        ));
        assert!(plan.set_parameter(1, FORGE_PARAM_ANCHOR_FRAME_LO, f32::from_bits(bits as u32)));
        let hi = plan
            .parameter_target(1, FORGE_PARAM_ANCHOR_FRAME_HI)
            .unwrap()
            .to_bits();
        let lo = plan
            .parameter_target(1, FORGE_PARAM_ANCHOR_FRAME_LO)
            .unwrap()
            .to_bits();
        assert_eq!(((u64::from(hi) << 32) | u64::from(lo)) as i64, 16_777_217);

        // Exercise release overflow with BOTH zero queued points AND full point queue:
        // verify zero phantom controls, zero stuck lanes, and explicit unsupported_events export.
        for fill_points in [false, true] {
            let mut plan = compile_forge_plan(&factory, false).unwrap();
            let sil = [0.0f32; 64];
            let mut l = [0.0f32; 64];
            let mut r = [0.0f32; 64];

            // Pre-hold a voice so we prove overflow release clears previously held lanes too.
            let hold = [TimedEvent {
                offset: 0,
                node: 1,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 48,
                    note_id: 999,
                    velocity: 0.75,
                },
            }];
            plan.process_with_events([&sil, &sil], [&mut l, &mut r], &hold)
                .unwrap();

            let mut events = Vec::new();
            for i in 0..PENDING_EVENT_CAP as i32 {
                events.push(TimedEvent {
                    offset: 0,
                    node: 1,
                    kind: EventKind::NoteOnId {
                        channel: 0,
                        note: 60,
                        note_id: i,
                        velocity: 0.5,
                    },
                });
            }
            if fill_points {
                for _ in 0..PENDING_EVENT_CAP {
                    events.push(TimedEvent {
                        offset: 0,
                        node: 1,
                        kind: EventKind::Control {
                            index: CTRL_PARAM_BASE,
                            value: 0.375,
                        },
                    });
                }
            }
            // This NoteOffId overflows `pending_gates` and must trigger Panic cleanly.
            events.push(TimedEvent {
                offset: 0,
                node: 1,
                kind: EventKind::NoteOffId {
                    channel: 0,
                    note: 48,
                    note_id: 999,
                },
            });
            // Unsupported per-note expression must be counted and exported explicitly.
            events.push(TimedEvent {
                offset: 0,
                node: 1,
                kind: EventKind::PolyPressure {
                    channel: 0,
                    note: 60,
                    pressure: 64,
                },
            });
            plan.apply_node_command(1, CMD_CLEAR_GATES, &[]);
            plan.process_with_events([&sil, &sil], [&mut l, &mut r], &events)
                .unwrap();

            let mut meta = [0.0f32; 16];
            let mut data = [0.0f32; 1024];
            plan.export_node_resource(1, RES_FORGE_TELEMETRY, 0, 0, &mut meta, &mut data)
                .unwrap();
            let dropped = meta[1] as u64;
            let unsupported = meta[10] as u64;
            assert!(
                dropped >= 1,
                "expected explicit overflow counter (fill_points={fill_points}), got {dropped}"
            );
            assert_eq!(
                unsupported, 1,
                "expected exported unsupported_events == 1 (fill_points={fill_points})"
            );
            // Zero stuck lanes: neither held note 999 nor any of the 128 queued onsets survived.
            for i in 0..32 {
                let lane_id = data[i].to_bits() as i32;
                let key = data[32 + i] as u16;
                assert_eq!(lane_id, -1, "stuck lane {i} (fill_points={fill_points})");
                assert_eq!(key, 65535, "stuck key {i} (fill_points={fill_points})");
            }
            // Zero phantom controls: check RES_FORGE_CONTROLS against expected values.
            let mut cmeta = [0.0f32; 4];
            let mut cdata = [0.0f32; 512];
            plan.export_node_resource(1, RES_FORGE_CONTROLS, 0, 0, &mut cmeta, &mut cdata)
                .unwrap();
            let mut controls = [0.0f64; PARAM_COUNT];
            for (i, slot) in controls.iter_mut().enumerate() {
                let bits = (u64::from(cdata[i * 2].to_bits()) << 32)
                    | u64::from(cdata[i * 2 + 1].to_bits());
                *slot = f64::from_bits(bits);
            }
            if fill_points {
                assert!((controls[0] - 0.375).abs() < 1e-6);
            } else {
                // With empty point queue, control 0 must NOT be overwritten by default 0.0!
                assert!(
                    (controls[0] - params[0]).abs() < 1e-6,
                    "phantom control 0 edit: got {}, expected {}",
                    controls[0],
                    params[0]
                );
            }
            for i in 1..7 {
                assert!(
                    (controls[i] - params[i]).abs() < 1e-6,
                    "phantom control {i} edit: got {}, expected {}",
                    controls[i],
                    params[i]
                );
            }
        }

        // Full point queue (128 pressure points) + explicit Panic / AllNotesOff / CC64-up
        // independently (with NO overflowing NoteOffId): require safe release + overflow evidence.
        for kind in ["panic", "all_notes_off", "cc64_up"] {
            let mut plan = compile_forge_plan(&factory, false).unwrap();
            let sil = [0.0f32; 64];
            let mut l = [0.0f32; 64];
            let mut r = [0.0f32; 64];

            // Hold voice 101, depress sustain pedal, and release voice 101 so it is
            // pedalled; also hold voice 102 directly.
            let setup = [
                TimedEvent {
                    offset: 0,
                    node: 1,
                    kind: EventKind::NoteOnId {
                        channel: 0,
                        note: 48,
                        note_id: 101,
                        velocity: 0.75,
                    },
                },
                TimedEvent {
                    offset: 0,
                    node: 1,
                    kind: EventKind::ControlChange {
                        channel: 0,
                        controller: 64,
                        value: 127,
                    },
                },
                TimedEvent {
                    offset: 1,
                    node: 1,
                    kind: EventKind::NoteOffId {
                        channel: 0,
                        note: 48,
                        note_id: 101,
                    },
                },
                TimedEvent {
                    offset: 1,
                    node: 1,
                    kind: EventKind::NoteOnId {
                        channel: 0,
                        note: 55,
                        note_id: 102,
                        velocity: 0.75,
                    },
                },
            ];
            plan.process_with_events([&sil, &sil], [&mut l, &mut r], &setup)
                .unwrap();

            // Fill all 128 point slots with ChannelPressure, then send the release control.
            let mut events = Vec::with_capacity(PENDING_EVENT_CAP + 1);
            for _ in 0..PENDING_EVENT_CAP {
                events.push(TimedEvent {
                    offset: 0,
                    node: 1,
                    kind: EventKind::ChannelPressure {
                        channel: 0,
                        pressure: 80,
                    },
                });
            }
            events.push(TimedEvent {
                offset: 0,
                node: 1,
                kind: match kind {
                    "panic" => EventKind::Panic,
                    "all_notes_off" => EventKind::AllNotesOff,
                    "cc64_up" => EventKind::ControlChange {
                        channel: 0,
                        controller: 64,
                        value: 0,
                    },
                    _ => unreachable!(),
                },
            });
            plan.apply_node_command(1, CMD_CLEAR_GATES, &[]);
            plan.process_with_events([&sil, &sil], [&mut l, &mut r], &events)
                .unwrap();

            let mut meta = [0.0f32; 16];
            let mut data = [0.0f32; 1024];
            plan.export_node_resource(1, RES_FORGE_TELEMETRY, 0, 0, &mut meta, &mut data)
                .unwrap();
            let dropped = meta[1] as u64;
            let sustain = meta[3] >= 0.5;
            assert!(
                dropped >= 1,
                "expected overflow evidence for {kind}, got {dropped}"
            );
            let mut active_ids = Vec::new();
            for &raw in data.iter().take(32) {
                let id = raw.to_bits() as i32;
                if id != -1 {
                    active_ids.push(id);
                }
            }
            match kind {
                "panic" => {
                    assert!(
                        active_ids.is_empty(),
                        "{kind} left stuck lanes: {active_ids:?}"
                    );
                }
                "all_notes_off" => {
                    // Under sustain pedal, MIDI AllNotesOff releases directly held voice 102
                    // into sustain (`sustained == true` for both lanes), so lifting CC64=0 on
                    // the next block must release both voices cleanly.
                    for i in 0..32 {
                        let id = data[i].to_bits() as i32;
                        if id != -1 {
                            assert!(
                                data[64 + i] >= 0.5,
                                "all_notes_off left non-sustained lane {i} (id={id}) stuck"
                            );
                        }
                    }
                    let lift = [TimedEvent {
                        offset: 0,
                        node: 1,
                        kind: EventKind::ControlChange {
                            channel: 0,
                            controller: 64,
                            value: 0,
                        },
                    }];
                    plan.process_with_events([&sil, &sil], [&mut l, &mut r], &lift)
                        .unwrap();
                    plan.export_node_resource(1, RES_FORGE_TELEMETRY, 0, 0, &mut meta, &mut data)
                        .unwrap();
                    for &raw in data.iter().take(32) {
                        assert_eq!(
                            raw.to_bits() as i32,
                            -1,
                            "all_notes_off + pedal-up left stuck lane"
                        );
                    }
                }
                "cc64_up" => {
                    assert!(!sustain, "cc64_up failed to clear sustain pedal");
                    assert!(
                        !active_ids.contains(&101),
                        "cc64_up left pedalled voice 101 stuck: {active_ids:?}"
                    );
                    assert_eq!(
                        active_ids,
                        vec![102],
                        "cc64_up should keep directly held voice 102"
                    );
                }
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn sustain_lane_full_cc64_up_releases_pedalled_keeps_held_and_persists_low() {
        let patch = live::factory_patch();
        let params = live::patch_parameters(&patch);
        let cursor = Arc::new(AtomicI64::new(0));
        let factory = RizzForgeFactory::new(patch, params, Arc::clone(&cursor));
        let mut plan = compile_forge_plan(&factory, false).unwrap();

        let sil = [0.0f32; 64];
        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];

        // Start with voice 101 pedalled (note on + sustain down + note off)
        // and voice 102 directly held.
        let setup = [
            TimedEvent {
                offset: 0,
                node: 1,
                kind: EventKind::ControlChange {
                    channel: 0,
                    controller: 64,
                    value: 127,
                },
            },
            TimedEvent {
                offset: 0,
                node: 1,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 48,
                    note_id: 101,
                    velocity: 0.8,
                },
            },
            TimedEvent {
                offset: 1,
                node: 1,
                kind: EventKind::NoteOffId {
                    channel: 0,
                    note: 48,
                    note_id: 101,
                },
            },
            TimedEvent {
                offset: 1,
                node: 1,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 55,
                    note_id: 102,
                    velocity: 0.75,
                },
            },
        ];
        plan.process_with_events([&sil, &sil], [&mut l, &mut r], &setup)
            .unwrap();

        // Fill all 128 point slots AND the destination SUSTAIN automation lane
        // itself with CC64=127 at offset 0, then send CC64=0.
        let mut events = Vec::with_capacity(PENDING_EVENT_CAP + 1);
        for _ in 0..PENDING_EVENT_CAP {
            events.push(TimedEvent {
                offset: 0,
                node: 1,
                kind: EventKind::ControlChange {
                    channel: 0,
                    controller: 64,
                    value: 127,
                },
            });
        }
        events.push(TimedEvent {
            offset: 0,
            node: 1,
            kind: EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 0,
            },
        });
        plan.apply_node_command(1, CMD_CLEAR_GATES, &[]);
        plan.process_with_events([&sil, &sil], [&mut l, &mut r], &events)
            .unwrap();

        let mut meta = [0.0f32; 16];
        let mut data = [0.0f32; 1024];
        plan.export_node_resource(1, RES_FORGE_TELEMETRY, 0, 0, &mut meta, &mut data)
            .unwrap();
        let dropped = meta[1] as u64;
        let sustain = meta[3] >= 0.5;
        assert!(dropped >= 1, "expected overflow count >= 1, got {dropped}");
        assert!(!sustain, "sustain must be low on the pedal-up block");
        let active_ids: Vec<i32> = data
            .iter()
            .take(32)
            .map(|raw| raw.to_bits() as i32)
            .filter(|&id| id != -1)
            .collect();
        assert_eq!(
            active_ids,
            vec![102],
            "pedalled voice 101 must release while held voice 102 stays active"
        );

        // Next block with no events: final sustain must stay low (`false`) and
        // held voice 102 stays active.
        plan.process_with_events([&sil, &sil], [&mut l, &mut r], &[])
            .unwrap();
        plan.export_node_resource(1, RES_FORGE_TELEMETRY, 0, 0, &mut meta, &mut data)
            .unwrap();
        assert!(
            meta[3] < 0.5,
            "sustain must remain low through the next block"
        );
        let next_ids: Vec<i32> = data
            .iter()
            .take(32)
            .map(|raw| raw.to_bits() as i32)
            .filter(|&id| id != -1)
            .collect();
        assert_eq!(next_ids, vec![102]);
    }
}
