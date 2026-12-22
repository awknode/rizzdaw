//! Minimal Level 3.5 compiler: compiles a `rizz_core::Document` + `MediaProvider`
//! straight into a single `manifold_core::ExecutionPlan` with:
//! - lifted `rizz-dsp` built-ins & optional external `!Sync` `PluginProcessor`s on `CustomNode`
//! - RizzDAW clip/media sources, track strips (volume/pan/mute/solo), and master out
//! - automatic per-edge PDC via `manifold-core`'s `DelayAligner` + `CompileLimits`
//! - `ParameterTransactionRing` replacing `ParamBlock` writes with sample-offset
//!   ordered, stale-generation-checked SPSC transactions
//! - click-free live plan swap (`transfer_live_state_from`) carrying DSP state + PDC rings.

use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use manifold_core::graph::{
    CompileLimits, Connection, ExecutionPlan, GraphDescription, GraphError, NodeId, NodeKind,
    NodeSpec,
};
use manifold_native::parameter_transactions::{
    ParameterEdit, ParameterTransactionRing, ScheduledParameterEdit, SubmitError,
    TransactionOutcome,
};
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, NodeCapabilities, NodeRegistry,
};
use rizz_core::time::{ConstantTempoMap, TimeMap};
use rizz_core::{BuiltinKind, DeviceId, DeviceKind, Document, TrackId};
use rizz_engine::MediaProvider;
use rizz_engine::mix::v2::{Patch as MixPatch, Role as MixRole, Tap as MixTap};

use crate::mix_channel::{MixChannelFactory, PreparedMixChannel};
use crate::nodes::{
    BuiltinNodeFactory, ClipSourceFactory, ClipSourceKind, LatencyTestNodeFactory,
    MasterOutFactory, PreparedClip, SharedTimelineCursor, SynthClipBudget, TrackStripFactory,
    volume_to_linear,
};

fn stable_node_id(tag: u64, key: &impl Hash) -> NodeId {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    tag.hash(&mut h);
    key.hash(&mut h);
    // Keep non-zero, tag in upper bits so domains never collide.
    let raw = h.finish() & 0x00FF_FFFF_FFFF_FFFF;
    (tag << 56) | raw.max(1)
}

pub fn track_source_node_id(id: TrackId) -> NodeId {
    stable_node_id(1, &id)
}

pub fn track_strip_node_id(id: TrackId) -> NodeId {
    stable_node_id(2, &id)
}

pub fn device_node_id(id: DeviceId) -> NodeId {
    stable_node_id(3, &id)
}

pub fn track_mix_node_id(id: TrackId) -> NodeId {
    stable_node_id(4, &id)
}

pub fn track_tap_node_id(id: TrackId) -> NodeId {
    stable_node_id(5, &id)
}

const TAP_EXPORT_KIND: u32 = 0x525A_5450;

struct TapRecorderNode {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    written: usize,
}

impl CustomNode for TapRecorderNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        if let Some([in_l, in_r]) = ctx.input_audio(0) {
            let cap = self.buf_l.len().saturating_sub(self.written);
            let n = frames.min(cap);
            if n > 0 {
                self.buf_l[self.written..self.written + n].copy_from_slice(&in_l[..n]);
                self.buf_r[self.written..self.written + n].copy_from_slice(&in_r[..n]);
                self.written += n;
            }
            if let Some([out_l, out_r]) = ctx.output_audio(0) {
                out_l[..frames].copy_from_slice(&in_l[..frames]);
                out_r[..frames].copy_from_slice(&in_r[..frames]);
            }
        }
    }
    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }
    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }
    fn reset(&mut self) {
        self.written = 0;
    }
    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        _meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        if kind != TAP_EXPORT_KIND {
            return None;
        }
        let src = match slot {
            0 => &self.buf_l,
            1 => &self.buf_r,
            _ => return None,
        };
        let off = offset as usize;
        let avail = self.written.saturating_sub(off);
        let n = avail.min(data_out.len());
        data_out[..n].copy_from_slice(&src[off..off + n]);
        Some((0, n))
    }
}

struct TapRecorderFactory {
    spec: Arc<CustomNodeSpec>,
    capacity_frames: usize,
}

impl TapRecorderFactory {
    fn new(capacity_frames: usize) -> Self {
        Self {
            spec: Arc::new(CustomNodeSpec {
                type_id: "rizz/spike-tap-recorder".into(),
                display_name: "Spike Tap Recorder".into(),
                version: "0.1.0".into(),
                inputs: vec![CustomPortSpec::audio("in")],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: vec![],
            }),
            capacity_frames,
        }
    }
}

impl CustomNodeFactory for TapRecorderFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities::NONE
    }
    fn always_active(&self) -> bool {
        true
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(TapRecorderNode {
            buf_l: vec![0.0; self.capacity_frames],
            buf_r: vec![0.0; self.capacity_frames],
            written: 0,
        }))
    }
}

/// Computes `rizz_engine::mix::Graph::build` compiled Kahn topological track order
/// with `BTreeSet<usize>` document-index tie-breaking over `output`, `sends`,
/// `duck_from`, and `device_keys`. Explicitly refuses duplicate track IDs, invalid
/// target roles, dangling route IDs, and cycles before building edges.
pub fn compiled_track_order(
    doc: &Document,
    patches: &[MixPatch],
) -> Result<Vec<usize>, GraphError> {
    let tracks = doc.tracks();
    let n = tracks.len();
    if patches.len() != n {
        return Err(GraphError::InvalidPreparation);
    }
    let ids: HashMap<TrackId, usize> = tracks
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id(), i))
        .collect();
    if ids.len() != n {
        return Err(GraphError::InvalidPreparation);
    }
    let roles: Vec<MixRole> = patches.iter().map(|p| p.role).collect();
    let mut outgoing = vec![Vec::new(); n];
    let mut degree = vec![0usize; n];
    for (i, p) in patches.iter().enumerate() {
        p.validate_targets(|id| ids.get(&id).map(|&j| roles[j]))
            .map_err(|_| GraphError::InvalidPreparation)?;
        if let Some(dest) = p.output {
            let Some(&j) = ids.get(&dest) else {
                return Err(GraphError::InvalidPreparation);
            };
            outgoing[i].push(j);
            degree[j] += 1;
        }
        for send in &p.sends {
            let Some(&j) = ids.get(&send.target) else {
                return Err(GraphError::InvalidPreparation);
            };
            outgoing[i].push(j);
            degree[j] += 1;
        }
        if let Some(src) = p.duck_from {
            let Some(&j) = ids.get(&src) else {
                return Err(GraphError::InvalidPreparation);
            };
            outgoing[j].push(i);
            degree[i] += 1;
        }
        for key in &p.device_keys {
            let Some(&j) = ids.get(&key.source) else {
                return Err(GraphError::InvalidPreparation);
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
        return Err(GraphError::Cycle);
    }
    Ok(order)
}

pub const MASTER_OUT_NODE_ID: NodeId = 0x1000_0000_0000_0001;
pub const GRAPH_OUTPUT_NODE_ID: NodeId = 0x1000_0000_0000_0002;
pub const SILENCE_INPUT_NODE_ID: NodeId = 0x1000_0000_0000_0003;

/// Optional overrides & numerical-parity toggles for test fixtures and
/// attribution experiments.
pub struct SpikeOverrides {
    /// Device slots overridden with a `rizz_dsp::LatencyTestDevice(samples)`.
    pub latency_devices: HashMap<DeviceId, usize>,
    /// Device slots overridden with an arbitrary registered `CustomNode` spec + config.
    pub custom_nodes: HashMap<DeviceId, (Arc<CustomNodeSpec>, CustomNodeConfig)>,
    /// Use `rizz_engine::pan_gains` (`f64` trig -> `f32`, default `true`) vs
    /// `rizz_dsp::pan_gains` (`f32` trig) for track-strip constant-power panning.
    pub use_engine_pan: bool,
    /// Sum tracks in strict sequential left-fold order matching `rizz-engine`
    /// (`((t0 + t1) + t2) + ...`, default `true`) vs balanced binary `Sum2` tree.
    pub ordered_sum: bool,
}

impl Default for SpikeOverrides {
    fn default() -> Self {
        Self {
            latency_devices: HashMap::new(),
            custom_nodes: HashMap::new(),
            use_engine_pan: true,
            ordered_sum: true,
        }
    }
}

pub struct CompiledManifoldSession {
    pub plan: ExecutionPlan,
    pub plan_generation: u64,
    pub sample_rate: f32,
    pub max_frames: usize,
    pub cursor: Arc<SharedTimelineCursor>,
    pub loop_samples: Option<(i64, i64)>,
    pub track_strip_nodes: HashMap<TrackId, NodeId>,
    pub track_tap_nodes: HashMap<TrackId, NodeId>,
    pub device_nodes: HashMap<DeviceId, NodeId>,
    pub compiled_order: Vec<usize>,
}

pub struct ManifoldDawBackend {
    pub session: CompiledManifoldSession,
    pub transactions: ParameterTransactionRing,
    tx_scratch: Vec<ScheduledParameterEdit>,
    tx_edits_scratch: Vec<ParameterEdit>,
    tx_rollback_scratch: Vec<(NodeId, u32, f32)>,
    silence: Vec<f32>,
}

impl ManifoldDawBackend {
    #[allow(clippy::too_many_arguments)]
    pub fn compile(
        doc: &Document,
        media: &dyn MediaProvider,
        sample_rate: u32,
        max_frames: usize,
        plan_generation: u64,
        limits: CompileLimits,
        overrides: &SpikeOverrides,
        extra_factories: Vec<Arc<dyn CustomNodeFactory>>,
    ) -> Result<Self, GraphError> {
        let session = compile_document_inner(
            doc,
            media,
            sample_rate,
            max_frames,
            plan_generation,
            limits,
            overrides,
            extra_factories,
            None,
        )?;
        Ok(Self {
            session,
            transactions: ParameterTransactionRing::default(),
            tx_scratch: Vec::with_capacity(512),
            tx_edits_scratch: Vec::with_capacity(512),
            tx_rollback_scratch: Vec::with_capacity(512),
            silence: vec![0.0; max_frames],
        })
    }

    /// Compile with zero-latency post-fader tap recorders attached to every track
    /// (`capacity_frames` preallocated off-thread) for exact tap verification.
    #[allow(clippy::too_many_arguments)]
    pub fn compile_with_taps(
        doc: &Document,
        media: &dyn MediaProvider,
        sample_rate: u32,
        max_frames: usize,
        plan_generation: u64,
        limits: CompileLimits,
        overrides: &SpikeOverrides,
        extra_factories: Vec<Arc<dyn CustomNodeFactory>>,
        tap_capacity_frames: usize,
    ) -> Result<Self, GraphError> {
        let session = compile_document_inner(
            doc,
            media,
            sample_rate,
            max_frames,
            plan_generation,
            limits,
            overrides,
            extra_factories,
            Some(tap_capacity_frames),
        )?;
        Ok(Self {
            session,
            transactions: ParameterTransactionRing::default(),
            tx_scratch: Vec::with_capacity(512),
            tx_edits_scratch: Vec::with_capacity(512),
            tx_rollback_scratch: Vec::with_capacity(512),
            silence: vec![0.0; max_frames],
        })
    }

    pub fn export_track_tap(&self, track: TrackId, frames: usize) -> Option<(Vec<f32>, Vec<f32>)> {
        let nid = *self.session.track_tap_nodes.get(&track)?;
        let mut meta = [0.0f32; 4];
        let mut l = vec![0.0f32; frames];
        let mut r = vec![0.0f32; frames];
        let (_, nl) = self.session.plan.export_node_resource(
            nid,
            0,
            TAP_EXPORT_KIND,
            0,
            &mut meta,
            &mut l,
        )?;
        let (_, nr) = self.session.plan.export_node_resource(
            nid,
            1,
            TAP_EXPORT_KIND,
            0,
            &mut meta,
            &mut r,
        )?;
        if nl != frames || nr != frames {
            return None;
        }
        Some((l, r))
    }

    pub fn recompile_and_swap(
        &mut self,
        doc: &Document,
        media: &dyn MediaProvider,
        new_generation: u64,
        limits: CompileLimits,
        overrides: &SpikeOverrides,
        extra_factories: Vec<Arc<dyn CustomNodeFactory>>,
    ) -> Result<usize, GraphError> {
        let mut next = compile_document(
            doc,
            media,
            self.session.sample_rate.round() as u32,
            self.session.max_frames,
            new_generation,
            limits,
            overrides,
            extra_factories,
        )?;
        next.cursor.set(self.session.cursor.get());
        let transferred = next.plan.transfer_live_state_from(&mut self.session.plan);
        self.session = next;
        Ok(transferred)
    }

    /// Submit a live parameter edit (control thread).
    pub fn submit_param(
        &mut self,
        node: NodeId,
        param_id: u32,
        value: f32,
        sample_offset: u32,
    ) -> Result<u64, SubmitError> {
        self.transactions.submit_single(
            self.session.plan_generation,
            sample_offset,
            ParameterEdit {
                node,
                param_id,
                value,
            },
        )
    }

    pub fn set_position_samples(&self, pos: i64) {
        self.session.cursor.set(pos);
    }

    pub fn latency_samples(&self) -> usize {
        self.session.plan.latency_samples()
    }

    pub fn pdc_buffer_bytes(&self) -> usize {
        self.session.plan.pdc_buffer_bytes()
    }

    /// Strictly zero-allocation real-time block render with sample-offset
    /// parameter transaction splitting.
    pub fn process_block(&mut self, out_l: &mut [f32], out_r: &mut [f32]) {
        let frames = out_l.len();
        debug_assert_eq!(frames, out_r.len());
        debug_assert!(frames <= self.session.max_frames);
        if frames == 0 {
            return;
        }

        self.tx_scratch.clear();
        let _summary = self.transactions.drain_for_block(
            self.session.plan_generation,
            frames,
            &mut self.tx_scratch,
        );
        ParameterTransactionRing::sort_scheduled(&mut self.tx_scratch);

        let mut cur_timeline = self.session.cursor.get();
        let loop_samples = self.session.loop_samples;
        let mut pos = 0usize;
        let mut tx_idx = 0usize;

        while pos < frames {
            while tx_idx < self.tx_scratch.len()
                && self.tx_scratch[tx_idx].sample_offset as usize == pos
            {
                let seq = self.tx_scratch[tx_idx].sequence;
                self.tx_edits_scratch.clear();
                let mut overflowed = false;
                while tx_idx < self.tx_scratch.len()
                    && self.tx_scratch[tx_idx].sample_offset as usize == pos
                    && self.tx_scratch[tx_idx].sequence == seq
                {
                    if self.tx_edits_scratch.len() < self.tx_edits_scratch.capacity() {
                        self.tx_edits_scratch.push(self.tx_scratch[tx_idx].edit);
                    } else {
                        overflowed = true;
                    }
                    tx_idx += 1;
                }
                if overflowed {
                    self.transactions
                        .record_commit_outcome(seq, TransactionOutcome::Capacity);
                } else {
                    self.transactions.apply_atomic_batch_with_receipt(
                        &mut self.session.plan,
                        seq,
                        &self.tx_edits_scratch,
                        &mut self.tx_rollback_scratch,
                    );
                }
            }
            let tx_stop = self
                .tx_scratch
                .get(tx_idx)
                .map_or(frames, |e| (e.sample_offset as usize).min(frames));
            let mut next_pos = tx_stop;
            let mut wrap_to = None;
            if let Some((ls, le)) = loop_samples
                && cur_timeline < le
            {
                let until_wrap = usize::try_from(le - cur_timeline).unwrap_or(usize::MAX);
                if until_wrap <= next_pos - pos {
                    next_pos = pos + until_wrap;
                    wrap_to = Some(ls);
                }
            }
            let span = next_pos - pos;
            if span > 0 {
                self.session.cursor.set(cur_timeline);
                let sil = &self.silence[..span];
                self.session.plan.process(
                    [sil, sil],
                    [&mut out_l[pos..next_pos], &mut out_r[pos..next_pos]],
                );
                pos = next_pos;
                cur_timeline = wrap_to.unwrap_or_else(|| cur_timeline.saturating_add(span as i64));
            } else if let Some(ls) = wrap_to {
                cur_timeline = ls;
            }
        }
        self.session.cursor.set(cur_timeline);
    }

    /// Convenience offline render helper matching `rizz_engine::OfflineRenderer`.
    pub fn render(&mut self, total_frames: usize, block_size: usize) -> (Vec<f32>, Vec<f32>) {
        let mut l = vec![0.0f32; total_frames];
        let mut r = vec![0.0f32; total_frames];
        let mut done = 0;
        while done < total_frames {
            let n = (total_frames - done).min(block_size);
            self.process_block(&mut l[done..done + n], &mut r[done..done + n]);
            done += n;
        }
        (l, r)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn compile_document(
    doc: &Document,
    media: &dyn MediaProvider,
    sample_rate: u32,
    max_frames: usize,
    plan_generation: u64,
    limits: CompileLimits,
    overrides: &SpikeOverrides,
    extra_factories: Vec<Arc<dyn CustomNodeFactory>>,
) -> Result<CompiledManifoldSession, GraphError> {
    compile_document_inner(
        doc,
        media,
        sample_rate,
        max_frames,
        plan_generation,
        limits,
        overrides,
        extra_factories,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn compile_document_inner(
    doc: &Document,
    media: &dyn MediaProvider,
    sample_rate: u32,
    max_frames: usize,
    plan_generation: u64,
    limits: CompileLimits,
    overrides: &SpikeOverrides,
    extra_factories: Vec<Arc<dyn CustomNodeFactory>>,
    tap_capacity_frames: Option<usize>,
) -> Result<CompiledManifoldSession, GraphError> {
    let time_map = ConstantTempoMap::new(doc.tempo(), sample_rate)
        .map_err(|_| GraphError::InvalidPreparation)?;
    let cursor = Arc::new(SharedTimelineCursor::new(0));

    // Prepare clip tables per track index (native pattern synth or decoded PCM media).
    let mut track_clips: HashMap<u32, Arc<[PreparedClip]>> = HashMap::new();
    let mut synth_budget = SynthClipBudget::default();
    for (ti, track) in doc.tracks().iter().enumerate() {
        let mut prepared = Vec::new();
        for clip in track.clips() {
            let Some(mref) = doc.media().get(&clip.media()) else {
                return Err(GraphError::InvalidPreparation);
            };
            let start = time_map.ticks_to_samples(clip.start()).get();
            let raw_end = time_map.ticks_to_samples(clip.end()).get();
            let fade_in = time_map.ticks_to_samples(clip.fade_in()).get();
            let fade_out = time_map.ticks_to_samples(clip.fade_out()).get();
            let src_off = if mref.native_rate() == sample_rate || mref.native_rate() == 0 {
                clip.source_offset().get().max(0) as usize
            } else {
                ((clip.source_offset().get().max(0) as i128 * i128::from(sample_rate))
                    / i128::from(mref.native_rate())) as usize
            };
            let gain = volume_to_linear(clip.gain_db().get());
            let (source, max_len) =
                if let Some(synth) = synth_budget.compile(clip, &time_map, src_off as i64) {
                    let avail = synth.frames.saturating_sub(src_off as i64).max(0);
                    (ClipSourceKind::Synth(synth), avail)
                } else {
                    let Some(buf) = media.decoded(mref, sample_rate) else {
                        return Err(GraphError::InvalidPreparation);
                    };
                    let avail = (buf.channel(0).len() as i64)
                        .saturating_sub(src_off as i64)
                        .max(0);
                    (ClipSourceKind::Media(buf), avail)
                };
            let len = (raw_end - start).min(max_len).max(0);
            if len == 0 {
                continue;
            }
            prepared.push(PreparedClip {
                start,
                end: start + len,
                source_offset: src_off,
                gain,
                fade_in,
                fade_out,
                fade_in_shape: clip.fade_shape(),
                fade_out_shape: clip.fade_shape(),
                source,
            });
        }
        track_clips.insert(ti as u32, Arc::from(prepared));
    }

    // Build NodeRegistry with lifted rizz-dsp built-ins + clip/strip/master/test factories.
    let mut registry = NodeRegistry::new();
    let clip_factory = ClipSourceFactory::new(Arc::new(track_clips), Arc::clone(&cursor));
    let clip_spec = clip_factory.spec_arc();
    registry.register(clip_factory)?;

    let strip_factory = TrackStripFactory::new();
    let strip_spec = strip_factory.spec_arc();
    registry.register(strip_factory)?;

    let master_factory = MasterOutFactory::new();
    let master_spec = master_factory.spec_arc();
    registry.register(master_factory)?;

    let latency_factory = LatencyTestNodeFactory::new();
    let latency_spec = latency_factory.spec_arc();
    registry.register(latency_factory)?;

    // Parse v1/v2 mix patches for every track and prepare mix-channel nodes.
    let mut track_patches: Vec<MixPatch> = Vec::with_capacity(doc.tracks().len());
    let mut mix_channels: HashMap<u32, PreparedMixChannel> = HashMap::new();
    for (ti, track) in doc.tracks().iter().enumerate() {
        let patch = MixPatch::read(track).map_err(|_| GraphError::InvalidPreparation)?;
        let needs_mix = matches!(patch.role, MixRole::Echo | MixRole::Room)
            || patch.duck_from.is_some()
            || !patch.volume.is_empty()
            || !patch.pan.is_empty()
            || !patch.cutoff.is_empty();
        if needs_mix {
            mix_channels.insert(
                ti as u32,
                PreparedMixChannel {
                    patch: patch.clone(),
                    time_map,
                },
            );
        }
        track_patches.push(patch);
    }
    let mix_factory = MixChannelFactory::new(Arc::new(mix_channels), Arc::clone(&cursor));
    let mix_spec = mix_factory.spec_arc();
    registry.register(mix_factory)?;

    let mut builtin_specs: HashMap<BuiltinKind, Arc<CustomNodeSpec>> = HashMap::new();
    for kind in rizz_dsp::available_builtins() {
        // Pump & AutoFilter need clocked transport; skip unclocked registration here.
        if matches!(kind, BuiltinKind::Pump | BuiltinKind::AutoFilter) {
            continue;
        }
        let factory = BuiltinNodeFactory::new(kind);
        let spec = factory.spec_arc();
        registry.register(factory)?;
        builtin_specs.insert(kind, spec);
    }

    // Register caller-provided extra factories (e.g. manifold-pack-fx or !Sync plugin adapters).
    for factory in extra_factories {
        registry.register_arc(factory)?;
    }
    let tap_spec = if let Some(cap) = tap_capacity_frames {
        let tap_factory = TapRecorderFactory::new(cap);
        let spec = Arc::clone(&tap_factory.spec);
        registry.register(tap_factory)?;
        Some(spec)
    } else {
        None
    };

    // Build GraphDescription from Document (two-pass for arbitrary group/send/duck ordering).
    let mut nodes: Vec<NodeSpec> = Vec::new();
    let mut connections: Vec<Connection> = Vec::new();
    let mut track_strip_nodes: HashMap<TrackId, NodeId> = HashMap::new();
    let mut track_tap_nodes: HashMap<TrackId, NodeId> = HashMap::new();
    let mut device_nodes: HashMap<DeviceId, NodeId> = HashMap::new();
    let mut track_pre_fader: HashMap<TrackId, NodeId> = HashMap::new();
    let mut track_post_fader: HashMap<TrackId, NodeId> = HashMap::new();
    let mut track_input_node: Vec<NodeId> = Vec::with_capacity(doc.tracks().len());
    let mut track_mix_node: HashMap<TrackId, NodeId> = HashMap::new();

    let any_solo = doc.tracks().iter().any(|t| t.solo());
    let mut next_sum_id: NodeId = 0x2000_0000_0000_0001;
    let compiled_order = compiled_track_order(doc, &track_patches)?;

    // Collect incoming bus/send feeds per destination TrackId in compiled Kahn topological
    // order matching `rizz_engine::plan` (`routes` iteration) and `render.rs:401`.
    let mut incoming_feeds: HashMap<TrackId, Vec<(TrackId, MixTap, f32)>> = HashMap::new();
    for &ti in &compiled_order {
        let track = &doc.tracks()[ti];
        let patch = &track_patches[ti];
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

    // Pass 1: allocate each track's internal chain (clip source -> incoming feeds sum
    // placeholder -> devices -> optional mix channel -> track strip).
    let mut deferred_feed_conns: Vec<(TrackId, MixTap, NodeId, usize)> = Vec::new();
    for (ti, track) in doc.tracks().iter().enumerate() {
        let patch = &track_patches[ti];
        let src_id = track_source_node_id(track.id());
        let src_cfg = CustomNodeConfig::new().with("track_index", ti as f64);
        nodes.push(NodeSpec {
            id: src_id,
            kind: NodeKind::Custom {
                spec: Arc::clone(&clip_spec),
                config: src_cfg,
            },
        });

        let mut head = src_id;
        if let Some(feeds) = incoming_feeds.get(&track.id()) {
            for &(src_track, tap, gain) in feeds {
                let sum_id = next_sum_id;
                next_sum_id += 1;
                nodes.push(NodeSpec {
                    id: sum_id,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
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
            }
        }
        track_input_node.push(head);

        for slot in track.devices() {
            if let Some(dev_node) = append_device_slot(
                slot,
                head,
                overrides,
                &builtin_specs,
                &latency_spec,
                &mut nodes,
                &mut connections,
            )? {
                device_nodes.insert(slot.id(), dev_node);
                head = dev_node;
            }
        }

        let needs_mix = matches!(patch.role, MixRole::Echo | MixRole::Room)
            || patch.duck_from.is_some()
            || !patch.volume.is_empty()
            || !patch.pan.is_empty()
            || !patch.cutoff.is_empty();
        if needs_mix {
            let mix_id = track_mix_node_id(track.id());
            nodes.push(NodeSpec {
                id: mix_id,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&mix_spec),
                    config: CustomNodeConfig::new().with("track_index", ti as f64),
                },
            });
            connections.push(Connection {
                from: head,
                output_port: 0,
                to: mix_id,
                input_port: 0,
            });
            track_mix_node.insert(track.id(), mix_id);
            head = mix_id;
        }

        track_pre_fader.insert(track.id(), head);

        let is_bus = patch.role != MixRole::Track;
        let audible = !track.mute() && (!any_solo || track.solo());
        let strip_id = track_strip_node_id(track.id());
        let strip_cfg = CustomNodeConfig::new()
            .with("volume_db", f64::from(track.volume_db().get()))
            .with("pan", f64::from(track.pan()))
            .with("audible", if audible { 1.0 } else { 0.0 })
            .with("is_bus", if is_bus { 1.0 } else { 0.0 })
            .with(
                "use_engine_pan",
                if overrides.use_engine_pan { 1.0 } else { 0.0 },
            );
        nodes.push(NodeSpec {
            id: strip_id,
            kind: NodeKind::Custom {
                spec: Arc::clone(&strip_spec),
                config: strip_cfg,
            },
        });
        connections.push(Connection {
            from: head,
            output_port: 0,
            to: strip_id,
            input_port: 0,
        });
        track_strip_nodes.insert(track.id(), strip_id);
        track_post_fader.insert(track.id(), strip_id);
        if let Some(ref tap_spec) = tap_spec {
            let tap_id = track_tap_node_id(track.id());
            nodes.push(NodeSpec {
                id: tap_id,
                kind: NodeKind::Custom {
                    spec: Arc::clone(tap_spec),
                    config: CustomNodeConfig::new(),
                },
            });
            connections.push(Connection {
                from: strip_id,
                output_port: 0,
                to: tap_id,
                input_port: 0,
            });
            track_tap_nodes.insert(track.id(), tap_id);
        }
    }
    let _ = track_input_node;

    // Pass 2: connect cross-track feeds (groups, sends), ducking keys, and device keys.
    let resolve_tap = |src: TrackId, tap: MixTap| -> Result<NodeId, GraphError> {
        match tap {
            MixTap::PreFader => track_pre_fader
                .get(&src)
                .copied()
                .ok_or(GraphError::InvalidPreparation),
            MixTap::PostFader => track_post_fader
                .get(&src)
                .copied()
                .ok_or(GraphError::InvalidPreparation),
        }
    };
    for (src_track, tap, dst_node, dst_port) in deferred_feed_conns {
        let from = resolve_tap(src_track, tap)?;
        connections.push(Connection {
            from,
            output_port: 0,
            to: dst_node,
            input_port: dst_port,
        });
    }
    for (ti, track) in doc.tracks().iter().enumerate() {
        let patch = &track_patches[ti];
        if let Some(src_track) = patch.duck_from
            && let Some(&mix_id) = track_mix_node.get(&track.id())
        {
            let from = resolve_tap(src_track, patch.duck.key_tap)?;
            connections.push(Connection {
                from,
                output_port: 0,
                to: mix_id,
                input_port: 1,
            });
        }
        for key in &patch.device_keys {
            if let Some(&dev_id) = device_nodes.get(&key.device) {
                let from = resolve_tap(key.source, key.tap)?;
                connections.push(Connection {
                    from,
                    output_port: 0,
                    to: dev_id,
                    input_port: 1,
                });
            }
        }
    }

    // Only tracks with `output.is_none()` sum directly into the master bus,
    // ordered by compiled Kahn topological track order (`render.rs:449-462`).
    let mut track_outputs: Vec<NodeId> = Vec::new();
    for &ti in &compiled_order {
        if track_patches[ti].output.is_none() {
            track_outputs.push(track_post_fader[&doc.tracks()[ti].id()]);
        }
    }

    // Sum all master-bound track outputs with exact unity NodeKind::Sum2.
    // Default (`ordered_sum = true`) uses a sequential left-fold matching
    // `rizz-engine`'s `acc += track[i]` order so `f32` summation is bit-exact.
    let mut master_head = if track_outputs.is_empty() {
        nodes.push(NodeSpec {
            id: SILENCE_INPUT_NODE_ID,
            kind: NodeKind::InputRaw,
        });
        SILENCE_INPUT_NODE_ID
    } else if overrides.ordered_sum {
        let mut acc = track_outputs[0];
        for &next_track in &track_outputs[1..] {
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
                from: next_track,
                output_port: 0,
                to: sum_id,
                input_port: 1,
            });
            acc = sum_id;
        }
        acc
    } else {
        let mut layer = track_outputs;
        while layer.len() > 1 {
            let mut next_layer = Vec::with_capacity(layer.len().div_ceil(2));
            let mut i = 0;
            while i < layer.len() {
                if i + 1 < layer.len() {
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
                        from: layer[i],
                        output_port: 0,
                        to: sum_id,
                        input_port: 0,
                    });
                    connections.push(Connection {
                        from: layer[i + 1],
                        output_port: 0,
                        to: sum_id,
                        input_port: 1,
                    });
                    next_layer.push(sum_id);
                } else {
                    next_layer.push(layer[i]);
                }
                i += 2;
            }
            layer = next_layer;
        }
        layer[0]
    };

    // Master device chain after the sum.
    for slot in doc.master().devices() {
        if let Some(dev_node) = append_device_slot(
            slot,
            master_head,
            overrides,
            &builtin_specs,
            &latency_spec,
            &mut nodes,
            &mut connections,
        )? {
            device_nodes.insert(slot.id(), dev_node);
            master_head = dev_node;
        }
    }

    // Master fader + final [-1, 1] hard clip.
    let master_cfg =
        CustomNodeConfig::new().with("volume_db", f64::from(doc.master().volume_db().get()));
    nodes.push(NodeSpec {
        id: MASTER_OUT_NODE_ID,
        kind: NodeKind::Custom {
            spec: Arc::clone(&master_spec),
            config: master_cfg,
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
    let plan = graph.compile_with_limits(
        sample_rate as f32,
        max_frames,
        false,
        None,
        &registry,
        limits,
    )?;

    let loop_samples = doc.loop_range().and_then(|(s, e)| {
        if !doc.loop_enabled() {
            return None;
        }
        let ls = time_map.ticks_to_samples(s).get();
        let le = time_map.ticks_to_samples(e).get();
        (ls >= 0 && ls < le).then_some((ls, le))
    });

    Ok(CompiledManifoldSession {
        plan,
        plan_generation,
        sample_rate: sample_rate as f32,
        max_frames,
        cursor,
        loop_samples,
        track_strip_nodes,
        track_tap_nodes,
        device_nodes,
        compiled_order,
    })
}

fn append_device_slot(
    slot: &rizz_core::DeviceSlot,
    upstream: NodeId,
    overrides: &SpikeOverrides,
    builtin_specs: &HashMap<BuiltinKind, Arc<CustomNodeSpec>>,
    latency_spec: &Arc<CustomNodeSpec>,
    nodes: &mut Vec<NodeSpec>,
    connections: &mut Vec<Connection>,
) -> Result<Option<NodeId>, GraphError> {
    let dev_id = device_node_id(slot.id());
    if let Some((spec, config)) = overrides.custom_nodes.get(&slot.id()) {
        nodes.push(NodeSpec {
            id: dev_id,
            kind: NodeKind::Custom {
                spec: Arc::clone(spec),
                config: config.clone(),
            },
        });
        connections.push(Connection {
            from: upstream,
            output_port: 0,
            to: dev_id,
            input_port: 0,
        });
        return Ok(Some(dev_id));
    }
    if let Some(&latency) = overrides.latency_devices.get(&slot.id()) {
        let cfg = CustomNodeConfig::new()
            .with("latency", latency as f64)
            .with("enabled", if slot.enabled() { 1.0 } else { 0.0 });
        nodes.push(NodeSpec {
            id: dev_id,
            kind: NodeKind::Custom {
                spec: Arc::clone(latency_spec),
                config: cfg,
            },
        });
        connections.push(Connection {
            from: upstream,
            output_port: 0,
            to: dev_id,
            input_port: 0,
        });
        return Ok(Some(dev_id));
    }
    if let DeviceKind::Builtin(kind) = *slot.kind()
        && let Some(spec) = builtin_specs.get(&kind)
    {
        let mut cfg =
            CustomNodeConfig::new().with("enabled", if slot.enabled() { 1.0 } else { 0.0 });
        for (k, v) in slot.params().iter() {
            cfg = cfg.with(k, f64::from(v));
        }
        nodes.push(NodeSpec {
            id: dev_id,
            kind: NodeKind::Custom {
                spec: Arc::clone(spec),
                config: cfg,
            },
        });
        connections.push(Connection {
            from: upstream,
            output_port: 0,
            to: dev_id,
            input_port: 0,
        });
        return Ok(Some(dev_id));
    }
    if slot.enabled() {
        return Err(GraphError::InvalidPreparation);
    }
    Ok(None)
}
