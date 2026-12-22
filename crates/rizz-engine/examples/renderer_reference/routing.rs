//! Resident routing fixtures. Only the source samples and declared insert delays
//! are test doubles. The compiler owns the graph, edge delays and swap links.

use super::Capture;
use rizz_core::document::Blake3Hex;
use rizz_core::engine_api::EngineCommandSink;
use rizz_core::params::ParamDesc;
use rizz_core::processor::{ParamBlock, Processor};
use rizz_core::{
    BuiltinKind, Clip, ClipId, DeviceId, DeviceKind, DeviceSlot, Document, MasterBus, MediaId,
    MediaRef, NativeInstrumentSlot, ParamValues, Passthrough, ProjectId, ProjectMeta, Rgb, Ticks,
    Track, TrackId,
};
use rizz_engine::mix::v2::{DeviceKey, Patch, Role, Send, Tap};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, OfflineRenderer,
    ProcessorFactory, RenderPlan, TrackMonitor, VecMediaBuffer, compile, recompile,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

const RATE: u32 = 48_000;
// At the document's 120 BPM, one beat covers every fixture. Pad the media,
// never the capture: impulses are absolute sample offsets, not tick edits.
const BEAT: usize = 24_000;
type Stereo = [Vec<f32>; 2];

struct Delay {
    history: Vec<[f32; 2]>,
    cursor: usize,
}

impl Processor for Delay {
    fn params(&self) -> &'static [ParamDesc] {
        &[]
    }

    fn set_sample_rate(&mut self, _: u32, _: usize) {
        self.reset();
    }

    fn reset(&mut self) {
        self.history.fill([0.; 2]);
        self.cursor = 0;
    }

    fn latency_samples(&self) -> u32 {
        self.history.len() as u32
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32], n: usize, _: &ParamBlock) {
        for (left, right) in l.iter_mut().zip(r).take(n) {
            let Some(frame) = self.history.get_mut(self.cursor) else {
                return;
            };
            std::mem::swap(left, &mut frame[0]);
            std::mem::swap(right, &mut frame[1]);
            self.cursor += 1;
            if self.cursor == self.history.len() {
                self.cursor = 0;
            }
        }
    }
}

struct Fixture<'a> {
    case: &'a Value,
    cfg: EngineConfig,
    doc: Document,
    media: BTreeMap<MediaId, Arc<VecMediaBuffer>>,
    delays: BTreeMap<DeviceId, usize>,
}

impl MediaProvider for Fixture<'_> {
    fn decoded(&self, media: &MediaRef, rate: u32) -> Option<Arc<dyn MediaBuffer>> {
        if rate != RATE {
            return None;
        }
        Some(self.media.get(&media.id())?.clone())
    }
}

impl ProcessorFactory for Fixture<'_> {
    fn create(&self, kind: BuiltinKind, slot: &DeviceSlot) -> Result<Box<dyn Processor>, String> {
        if let Some(&frames) = self.delays.get(&slot.id()) {
            return Ok(Box::new(Delay {
                history: vec![[0.; 2]; frames],
                cursor: 0,
            }));
        }
        DspProcessorFactory.create(kind, slot)
    }
}

fn track(index: u128, name: &str) -> Track {
    Track::new(TrackId::from_u128(index), name, Rgb::new(1, 2, 3))
}

impl Fixture<'_> {
    fn impulses(&self, name: &str) -> Result<Stereo, String> {
        let points: Vec<(usize, f32, f32)> =
            serde_json::from_value(self.case["inputs"][name].clone())
                .map_err(|e| format!("{name} input: {e}"))?;
        let mut audio = [vec![0.; BEAT], vec![0.; BEAT]];
        for (frame, l, r) in points {
            if frame >= BEAT || !l.is_finite() || !r.is_finite() {
                return Err(format!("invalid {name} impulse at frame {frame}"));
            }
            audio[0][frame] += l;
            audio[1][frame] += r;
        }
        Ok(audio)
    }

    fn source(&mut self, index: u128, name: &str) -> Result<Track, String> {
        let audio = self.impulses(name)?;
        let mut hash = blake3::Hasher::new();
        for sample in audio.iter().flatten() {
            hash.update(&sample.to_le_bytes());
        }
        let id = MediaId::from_u128(100 + index);
        let media = MediaRef::new(
            id,
            format!("{name}.wav"),
            Blake3Hex::new(hash.finalize().to_string()).map_err(|e| e.to_string())?,
            2,
            RATE,
            BEAT as u64,
        )
        .map_err(|e| e.to_string())?;
        self.media
            .insert(id, Arc::new(VecMediaBuffer::new(audio.into())));
        self.doc = self.doc.clone().with_media(Arc::new(media));
        let clip = Clip::new(ClipId::from_u128(200 + index), id, Ticks(0), Ticks(960))
            .map_err(|e| e.to_string())?;
        Ok(track(index, name).with_clip(Arc::new(clip)))
    }

    fn delayed(&mut self, t: Track) -> Result<Track, String> {
        let frames = self.case["latency_frames"][t.name()]
            .as_u64()
            .filter(|n| (1..=BEAT as u64).contains(n))
            .ok_or_else(|| format!("missing or invalid delay on {}", t.name()))?;
        // The fixture factory reserves only these GainPan slot IDs for pure delay.
        let id = DeviceId::from_u128(300 + t.id().as_uuid().as_u128());
        self.delays.insert(id, frames as usize);
        let slot = DeviceSlot::new(id, DeviceKind::Builtin(BuiltinKind::GainPan));
        Ok(t.with_devices(vec![Arc::new(slot)]))
    }

    fn plan(&self, previous: Option<&RenderPlan>) -> Result<Arc<RenderPlan>, String> {
        let plan = match previous {
            Some(old) => recompile(&self.doc, self, self, &NoPlugins, self.cfg, old),
            None => compile(&self.doc, self, self, &NoPlugins, self.cfg),
        }
        .map_err(|e| e.to_string())?;
        if !plan.report().is_clean() {
            return Err(plan.report().to_string());
        }
        for (&id, &frames) in &self.delays {
            if plan.device_latency(id) != Some(frames as u32)
                || plan.device_available(id) != Some(true)
            {
                return Err(format!("missing or mismatched pure delay {id}"));
            }
        }
        Ok(Arc::new(plan))
    }

    fn renderer(
        &self,
        capture: &mut Capture,
    ) -> Result<(Arc<RenderPlan>, OfflineRenderer), String> {
        let plan = self.plan(None)?;
        capture.latency = plan.output_latency();
        let mut tracks = Vec::new();
        for t in self.doc.tracks() {
            tracks.push(json!({
                "name": t.name(), "track": t.id(), "mix": Patch::read(t)?,
                "volume_db": t.volume_db().get(), "pan": t.pan(), "mute": t.mute(),
                "insert_frames": plan.track_latency(t.id()),
                "main_compensation": plan.track_compensation(t.id()),
                "post_fader_delay": plan.post_fader_delay(t.id()),
            }));
        }
        capture.state.push(json!({
            "tracks": tracks, "master_insert_frames": plan.master_latency(),
            "master_volume_db": self.doc.master().volume_db().get(),
            "transport": "rolling from frame 0 without start fade; no latency trim",
            "pure_delays": self.case["latency_frames"],
        }));
        let renderer =
            OfflineRenderer::new(plan.clone(), self.cfg.max_block).map_err(|e| e.to_string())?;
        Ok((plan, renderer))
    }
}

fn store(
    c: &mut Capture,
    name: &str,
    at: usize,
    left: &[f32],
    right: &[f32],
) -> Result<(), String> {
    let [l, r] = c
        .audio
        .get_mut(name)
        .ok_or_else(|| format!("missing {name} output"))?;
    l[at..at + left.len()].copy_from_slice(left);
    r[at..at + right.len()].copy_from_slice(right);
    Ok(())
}

fn continuity(mut f: Fixture<'_>, c: &mut Capture) -> Result<(), String> {
    if f.case["routes"] != json!([["fast", "master"], ["slow", "master"]])
        || f.case["events"] != json!([[1024, "swap", "same-identity"]])
        || !c.spans.iter().any(|&(at, _)| at == 1024)
    {
        return Err(
            "expected the two-path graph and a callback boundary at swap frame 1024".into(),
        );
    }
    let fast = f.source(1, "fast")?;
    let slow = f.source(2, "slow")?;
    let slow = f.delayed(slow)?;
    let ids = [fast.id(), slow.id()];
    f.doc = f.doc.with_tracks(vec![Arc::new(fast), Arc::new(slow)]);
    let (original, mut renderer) = f.renderer(c)?;
    let replacement = f.plan(Some(&original))?;
    let max = f.cfg.max_block;
    let (mut l, mut r) = (vec![0.; max], vec![0.; max]);
    let (mut a, mut b) = (vec![[0.; 2]; max], vec![[0.; 2]; max]);
    for (at, n) in c.spans.clone() {
        if at == 1024 {
            renderer
                .handle_mut()
                .submit_plan(replacement.clone())
                .map_err(|e| format!("swap: {e:?}"))?;
        }
        let mut taps = [(ids[0], a.as_mut_slice()), (ids[1], b.as_mut_slice())];
        let (left, right) = (&mut l[..n], &mut r[..n]);
        c.measure(|| renderer.render_taps_block(left, right, &mut taps))?;
        store(c, "master", at, left, right)?;
        let expected = if at < 1024 { &original } else { &replacement };
        if !renderer
            .engine_mut()
            .active_plan()
            .is_some_and(|p| Arc::ptr_eq(p, expected))
        {
            return Err(format!("unexpected active graph at frame {at}"));
        }
        if at == 1024 {
            let retired = renderer
                .retired()
                .pop()
                .is_some_and(|p| Arc::ptr_eq(&p, &original));
            c.state.push(
                json!({"frame": at, "installed_recompile": true, "retired_original": retired}),
            );
        }
        // Witness both sides of a null mix, before the fast path's master PDC.
        for (name, tap) in [("fast", &a), ("slow", &b)] {
            for (i, pair) in tap[..n].iter().enumerate() {
                if *pair != [0.; 2] {
                    c.state
                        .push(json!({"frame": at+i, "raw_post_fader": name, "lr": pair}));
                }
            }
        }
    }
    Ok(())
}

struct Monitor {
    target: (TrackId, DeviceId),
    audio: Stereo,
    mixed: usize,
}

impl TrackMonitor for Monitor {
    fn target(&self) -> (TrackId, DeviceId) {
        self.target
    }

    fn mix(&mut self, positions: &[i64], _: i64, l: &mut [f32], r: &mut [f32]) -> bool {
        for ((left, right), &pos) in l.iter_mut().zip(r).zip(positions) {
            let i = pos as usize;
            if let (Some(a), Some(b)) = (self.audio[0].get(i), self.audio[1].get(i)) {
                *left += *a;
                *right += *b;
                self.mixed += 1;
            }
        }
        false // rolling only
    }
}

fn monitor(mut f: Fixture<'_>, c: &mut Capture) -> Result<(), String> {
    let slot = NativeInstrumentSlot {
        id: DeviceId::from_u128(400),
        enabled: true,
        patch_json: json!({"version": 1, "set": {}}).to_string(),
    };
    let live = track(1, "monitor");
    let mut source = Monitor {
        target: (live.id(), slot.id),
        audio: f.impulses("monitor")?,
        mixed: 0,
    };
    let live = live
        .with_native_instrument(Some(slot))
        .with_passthrough(Passthrough::from_json(r#"{"org.rizzdaw.live-midi":1}"#));
    let playback = f.delayed(track(2, "playback"))?;
    f.doc = f.doc.with_tracks(vec![Arc::new(live), Arc::new(playback)]);
    let (_, mut renderer) = f.renderer(c)?;
    let max = f.cfg.max_block;
    let (mut l, mut r) = (vec![0.; max], vec![0.; max]);
    for (at, n) in c.spans.clone() {
        let engine = renderer.engine_mut();
        let mut out = [&mut l[..n], &mut r[..n]];
        let routed = c.measure(|| engine.process_block_with_monitor(&mut out, n, &mut source));
        if !routed || source.mixed != at + n {
            return Err(format!("incomplete Forge monitor route at frame {at}"));
        }
        store(c, "live", at, &l[..n], &r[..n])?;
    }
    // An offline export has no borrowed source. Compile the identical document
    // afresh and render the entire control pass outside the live timing series.
    let mut offline = OfflineRenderer::new(f.plan(None)?, max).map_err(|e| e.to_string())?;
    for (at, n) in c.spans.clone() {
        offline.render_taps_block(&mut l[..n], &mut r[..n], &mut [])?;
        store(c, "master", at, &l[..n], &r[..n])?;
    }
    c.state.push(json!({
        "live": "timed process_block_with_monitor; unity injection before strip and PDC",
        "target": source.target, "monitor_frames": source.mixed,
        "master": "separate untimed offline pass without monitor", "offline_frames": offline.engine_mut().position_samples(),
    }));
    Ok(())
}

const COMPRESSOR: &[(&str, f32)] = &[
    ("threshold_db", -18.),
    ("ratio", 4.),
    ("knee_db", 6.),
    ("attack_ms", 0.1),
    ("release_ms", 120.),
    ("makeup_db", 0.),
    ("mix", 100.),
    ("detector", 0.),
    ("key", 1.),
    ("key_hp", 0.),
    ("key_hp_hz", 80.),
];
const LIMITER: &[(&str, f32)] = &[("drive_db", 12.), ("ceiling_db", -1.), ("release_ms", 100.)];

fn effect(index: u128, kind: BuiltinKind, snapshot: &[(&str, f32)]) -> Arc<DeviceSlot> {
    let mut params = ParamValues::new();
    for &(key, value) in snapshot {
        params = params.with(key, value);
    }
    Arc::new(
        DeviceSlot::new(DeviceId::from_u128(index), DeviceKind::Builtin(kind)).with_params(params),
    )
}

fn describe(plan: &RenderPlan, slot: &DeviceSlot) -> Result<Value, String> {
    let DeviceKind::Builtin(kind) = slot.kind() else {
        return Err("expected built-in".into());
    };
    let id = slot.id();
    let params = plan.device_params(id).ok_or("missing parameter block")?;
    let descs = plan.device_param_descs(id).ok_or("missing effect table")?;
    if descs.len() != slot.params().len() || plan.device_available(id) != Some(true) {
        return Err(format!(
            "unexpected {} descriptor count or unavailable processor",
            kind.type_str()
        ));
    }
    let mut snapshot = Vec::new();
    for (index, d) in descs.iter().enumerate() {
        let value = params.get(index);
        if slot.params().get(d.key) != Some(value) {
            return Err(format!("{} parameter mismatch: {}", kind.type_str(), d.key));
        }
        snapshot.push(json!({
            "key": d.key, "name": d.name, "unit": d.unit, "min": d.min, "max": d.max,
            "default": d.default, "scale": d.scale, "smoothing_ms": d.smoothing_ms,
            "choices": d.choices, "value": value,
        }));
    }
    Ok(json!({
        "device": id, "kind": kind.type_str(), "enabled": slot.enabled(),
        "latency": plan.device_latency(id), "parameters": snapshot,
    }))
}

fn nested(mut f: Fixture<'_>, c: &mut Capture) -> Result<(), String> {
    if f.case["routes"]
        != json!([
            ["dry", "inner"],
            ["inner", "outer"],
            ["inner", "return", "post", -6],
            ["return", "outer"],
            ["key", "outer.compressor", "sidechain"],
            ["outer", "master"]
        ])
        || f.case["effects"] != json!({"outer": ["compressor"], "master": ["limiter"]})
    {
        return Err("unsupported nested-key topology".into());
    }
    let compressor = effect(401, BuiltinKind::Compressor, COMPRESSOR);
    let limiter = effect(402, BuiltinKind::Limiter, LIMITER);
    let mut dry = f.source(1, "dry")?;
    if let Some(notes) = f.case.get("forge_notes") {
        let preset = rizz_dsp::forge::presets::find(f.case["preset"].as_str().ok_or("preset")?)
            .ok_or("unknown factory patch")?;
        // BoundSource checks the saved slot against the parsed JSON bytes.
        // Factory expansion is human-readable, not the document encoding.
        let patch: Value = serde_json::from_str(&preset.patch_json())
            .map_err(|err| format!("factory patch {}: {err}", preset.name))?;
        let fields = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
            "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":notes
        }}});
        let clip = dry.clips()[0]
            .as_ref()
            .clone()
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        dry = dry
            .with_clips(vec![Arc::new(clip)])
            .with_native_instrument(Some(NativeInstrumentSlot {
                id: DeviceId::from_u128(400),
                enabled: true,
                patch_json: patch.to_string(),
            }))
            .with_passthrough(Passthrough::from_json(
                r#"{"org.rizzdaw.live-midi":1}"#.to_owned(),
            ));
    }
    let key = f.source(2, "key")?.with_mute(true);
    let key = f.delayed(key)?;
    let inner = f.delayed(track(3, "inner"))?;
    let ret = f.delayed(track(4, "return"))?;
    let outer = track(5, "outer").with_devices(vec![compressor.clone()]);
    let dry = Patch {
        output: Some(inner.id()),
        ..Patch::default()
    }
    .apply(&dry)?;
    let inner = Patch {
        role: Role::Group,
        output: Some(outer.id()),
        sends: vec![Send {
            target: ret.id(),
            db: -6.,
            tap: Tap::PostFader,
        }],
        ..Patch::default()
    }
    .apply(&inner)?;
    let ret = Patch {
        role: Role::Return,
        output: Some(outer.id()),
        ..Patch::default()
    }
    .apply(&ret)?;
    let outer = Patch {
        role: Role::Group,
        device_keys: vec![DeviceKey {
            device: compressor.id(),
            source: key.id(),
            tap: Tap::PreFader,
        }],
        ..Patch::default()
    }
    .apply(&outer)?;
    let stems = [
        ("stem-dry", dry.id()),
        ("stem-return", ret.id()),
        ("stem-outer", outer.id()),
    ];
    let key_id = key.id();
    f.doc = f
        .doc
        .with_tracks(
            [dry, key, inner, ret, outer]
                .into_iter()
                .map(Arc::new)
                .collect(),
        )
        .with_master(Arc::new(
            MasterBus::new().with_devices(vec![limiter.clone()]),
        ));
    let (plan, mut renderer) = f.renderer(c)?;
    let swap_at = f.case["recompile_at"].as_u64().map(|v| v as usize);
    let replacement = if swap_at.is_some() {
        Some(f.plan(Some(&plan))?)
    } else {
        None
    };
    c.state.push(json!({
        "outer": describe(&plan, &compressor)?, "master": describe(&plan, &limiter)?,
        "stems": stems, "tap": "simultaneous post-fader before parent sum, delivered at raw frame + post_fader_delay",
    }));
    let max = f.cfg.max_block;
    let (mut l, mut r) = (vec![0.; max], vec![0.; max]);
    let mut buffers = stems.map(|_| vec![[0.; 2]; max]);
    let mut key_peak = 0.0_f32;
    for (at, n) in c.spans.clone() {
        if swap_at == Some(at) {
            renderer
                .handle_mut()
                .submit_plan(replacement.as_ref().ok_or("replacement")?.clone())
                .map_err(|e| format!("graph swap: {e:?}"))?;
        }
        let [a, b, d] = &mut buffers;
        let mut taps = [
            (stems[0].1, a.as_mut_slice()),
            (stems[1].1, b.as_mut_slice()),
            (stems[2].1, d.as_mut_slice()),
        ];
        let (left, right) = (&mut l[..n], &mut r[..n]);
        c.measure(|| renderer.render_taps_block(left, right, &mut taps))?;
        let current = if swap_at.is_some_and(|s| at >= s) {
            replacement.as_ref().ok_or("replacement")?
        } else {
            &plan
        };
        if !renderer
            .engine_mut()
            .active_plan()
            .is_some_and(|p| Arc::ptr_eq(p, current))
        {
            return Err(format!("wrong nested graph at {at}"));
        }
        if swap_at == Some(at) {
            let retired = renderer
                .retired()
                .pop()
                .is_some_and(|p| Arc::ptr_eq(&p, &plan));
            if !retired {
                return Err("original graph not retired".into());
            }
            c.state
                .push(json!({"installed_recompile":at,"retired_original":retired}));
        }
        store(c, "master", at, left, right)?;
        for ((name, id), buf) in stems.into_iter().zip(&buffers) {
            let start = at + current.post_fader_delay(id).ok_or("missing stem delay")?;
            let [left, right] = c.audio.get_mut(name).ok_or("missing stem")?;
            for ((l, r), pair) in left.iter_mut().zip(right).skip(start).zip(&buf[..n]) {
                (*l, *r) = (pair[0], pair[1]);
            }
        }
        let (source, peak) = current
            .device_key_peak(compressor.id())
            .ok_or("missing compressor key")?;
        if source != key_id {
            return Err("incorrect compressor key".into());
        }
        key_peak = key_peak.max(peak);
    }
    c.state.push(json!({"max_compensated_key_meter": key_peak}));
    Ok(())
}

pub(super) fn run(case: &Value) -> Result<Capture, String> {
    if case["rate"] != RATE || case["frames"].as_u64().is_none_or(|n| n > BEAT as u64) {
        return Err("routing fixtures require 48 kHz and at most one beat".into());
    }
    let mut capture = Capture::new(case);
    let max = capture
        .spans
        .iter()
        .map(|&(_, n)| n)
        .max()
        .ok_or("no spans")?;
    let fixture = Fixture {
        case,
        cfg: EngineConfig::new(RATE, max),
        doc: Document::new(ProjectMeta::new(
            ProjectId::from_u128(500),
            "Routing reference",
            "2026-12-11T00:00:00Z",
            "1",
        )),
        media: BTreeMap::new(),
        delays: BTreeMap::new(),
    };
    match case["id"].as_str() {
        Some("pdc-continuity") => continuity(fixture, &mut capture)?,
        Some("monitor-exclusion") => monitor(fixture, &mut capture)?,
        Some("nested-key" | "music-graph-base" | "music-graph-transfer" | "music-graph-no-key") => {
            nested(fixture, &mut capture)?
        }
        _ => return Err("unknown routing fixture".into()),
    }
    Ok(capture)
}
