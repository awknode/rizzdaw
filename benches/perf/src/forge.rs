//! V13: measure live Forge synthesis separately from setup and print generation.
use anyhow::{Result, anyhow, ensure};
use rizz_core::{
    BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, DeviceSlot, Document, MediaId, MediaRef,
    NativeInstrumentSlot, Passthrough, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
    document::Blake3Hex, processor::Processor,
};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, NoPlugins, OfflineRenderer, RenderPlan,
    adapters::{MediaBuffer, MediaProvider, ProcessorFactory},
    compile,
    forge_node::Patch,
    forge_patch::RecipeBanks,
    forge_score::{self, Prepared},
};
use serde_json::json;
use std::sync::Arc;

const RATE: u32 = 48_000;
const BLOCK: usize = 480;
const CONFIG: EngineConfig = EngineConfig::new(RATE, BLOCK);
const BASE: u128 = 0x937c81e2_4278_4db2_9521_000000000000;
const HELD: i64 = 30_720; // eight bars, 16 seconds at 120 BPM
const FRAMES: i64 = 768_000;

// Private, synthetic score only. This factory cannot play a compatibility
// print or load a project. No PCM is available even if admission fails.
#[derive(Clone, Copy)]
struct Fixture {
    name: &'static str,
    tracks: usize,
    saw_notes: usize,
    unison: u8,
    effects: bool,
}
const J1: Fixture = Fixture {
    name: "J1",
    tracks: 1,
    saw_notes: 0,
    unison: 1,
    effects: false,
};
const HEAVY: Fixture = Fixture {
    name: "heavy",
    tracks: 8,
    saw_notes: 8,
    unison: 7,
    effects: true,
};
const CASES: [Fixture; 5] = [
    J1,
    HEAVY,
    Fixture {
        name: "dry",
        effects: false,
        ..HEAVY
    },
    Fixture {
        name: "single-unison",
        unison: 1,
        ..HEAVY
    },
    Fixture {
        name: "four-per-track",
        saw_notes: 4,
        ..HEAVY
    },
];

fn identity(lane: usize) -> u128 {
    BASE + 16 * (lane as u128 + 1)
}

impl Fixture {
    fn voices(self, lane: usize) -> usize {
        if lane.is_multiple_of(2) {
            4
        } else {
            self.saw_notes
        }
    }
    fn check(self, plan: &RenderPlan) -> Result<()> {
        ensure!(plan.track_ids().count() == self.tracks, "track count");
        for lane in 0..self.tracks {
            let id = identity(lane);
            let check = |id| {
                let device = DeviceId::from_u128(id);
                plan.device_available(device) == Some(true)
                    && plan.device_nonfinite_count(device) == Some(0)
            };
            ensure!(check(id), "missing or nonfinite Forge on lane {lane}");
            if self.effects {
                ensure!(
                    check(id + 4) && check(id + 5),
                    "missing or nonfinite insert on lane {lane}"
                );
            }
        }
        Ok(())
    }
}
impl MediaProvider for Fixture {
    fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
        None
    }
}
impl ProcessorFactory for Fixture {
    fn create(&self, kind: BuiltinKind, slot: &DeviceSlot) -> Result<Box<dyn Processor>, String> {
        DspProcessorFactory::new().create(kind, slot)
    }
    fn forge_patch(
        &self,
        _: &Document,
        track: &Track,
        score: &Prepared,
    ) -> Result<Patch, &'static str> {
        let slot = track.native_instrument().ok_or("missing slot")?;
        let lane = (0..self.tracks)
            .find(|&i| slot.id == DeviceId::from_u128(identity(i)))
            .ok_or("unknown slot")?;
        if score.render_key.as_str() != blake3::hash(slot.patch_json.as_bytes()).to_hex().as_str()
            || score.notes.len() != self.voices(lane)
            || score.notes.iter().any(|n| n.start != 0 || n.off != FRAMES)
        {
            return Err("unexpected fixture score");
        }
        RecipeBanks::default()
            .bind(&slot.patch_json)
            .map_err(|_| "invalid fixture patch")
    }
}

fn wobble() -> String {
    // Same wide Basic saw sweep as the J1 one-copy listening case.
    json!({"version":1,"set":{
        "osc1.table":"Basic","osc1.pos":0.5,"osc1.unison":1,"osc1.level":0.45,
        "filter1.mode":"low","filter1.cutoff":0.534,"filter1.resonance":0.35,
        "lfo1.global":true,"lfo1.origin":"transport","lfo1.shape":"sine","lfo1.sync":"1/8T","lfo1.bipolar":true},
        "route":[{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":0.32}]}).to_string()
}

fn supersaw(unison: u8) -> String {
    json!({"version":1,"set":{"osc1.table":"Basic","osc1.pos":0.5,"osc1.level":0.45,
        "osc1.unison":unison,"osc1.detune":0.18,"osc1.spread":0.9,"osc1.random":0.8,
        "filter1.cutoff":0.85}})
    .to_string()
}

fn build(case: Fixture) -> Result<Arc<RenderPlan>> {
    let mut doc = Document::new(ProjectMeta::new(
        ProjectId::from_u128(BASE),
        "V13",
        "2026-01-01T00:00:00Z",
        env!("CARGO_PKG_VERSION"),
    ))
    .with_sample_rate_hint(RATE);
    let source = MediaId::from_u128(BASE + 1);
    let print = MediaId::from_u128(BASE + 2);
    for (id, name) in [(source, "/v13/source.wav"), (print, "/v13/print.wav")] {
        doc = doc.with_media(Arc::new(MediaRef::new(
            id,
            name,
            Blake3Hex::new(blake3::hash(name.as_bytes()).to_string())?,
            2,
            RATE,
            FRAMES as u64,
        )?));
    }
    for lane in 0..case.tracks {
        let id = identity(lane);
        let slot = NativeInstrumentSlot {
            id: DeviceId::from_u128(id),
            enabled: true,
            patch_json: if lane.is_multiple_of(2) {
                wobble()
            } else {
                supersaw(case.unison)
            },
        };
        let notes: Vec<_> = [24, 31, 36, 40, 43, 48, 52, 55]
            .into_iter()
            .take(case.voices(lane))
            .map(|key| key + lane * 2)
            .map(|key| json!({"start":0,"duration":HELD,"key":key,"velocity":100}))
            .collect();
        let fields = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":8,"step":240,"root":0,"scale":"Chromatic","notes":notes}}});
        let original = Clip::new(ClipId::from_u128(id + 1), source, Ticks(0), Ticks(HELD))?
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        let digest = Blake3Hex::new(blake3::hash(slot.patch_json.as_bytes()).to_string())?;
        let wire =
            forge_score::extension(&doc, slot.id, &[original], digest).map_err(|e| anyhow!(e))?;
        let wrapper = Clip::new(ClipId::from_u128(id + 2), print, Ticks(0), Ticks(HELD))?
            .with_passthrough(Passthrough::from_json(
                json!({(forge_score::KEY):wire}).to_string(),
            ));
        let mut track = Track::new(
            TrackId::from_u128(id + 3),
            format!("Forge {lane}"),
            Rgb::new(30, 120, 200),
        )
        .with_clip(Arc::new(wrapper))
        .with_native_instrument(Some(slot));
        if case.tracks > 1 {
            track = track.with_volume_db(Db::new(-24.).ok_or_else(|| anyhow!("track trim"))?)?;
        }
        if case.effects {
            let insert = |offset: u128, kind| {
                Arc::new(DeviceSlot::new(
                    DeviceId::from_u128(id + offset),
                    DeviceKind::Builtin(kind),
                ))
            };
            track = track.with_devices(vec![
                insert(4, BuiltinKind::Shaper),
                insert(5, BuiltinKind::Squash),
            ]);
        }
        doc = doc.with_track(Arc::new(track));
    }
    let plan = compile(&doc, &case, &case, &NoPlugins, CONFIG)?;
    ensure!(plan.report().is_clean(), "{:?}", plan.report());
    case.check(&plan)?;
    Ok(Arc::new(plan))
}

pub(super) fn run() -> Result<()> {
    for case in CASES {
        let mut offline = OfflineRenderer::new(build(case)?, BLOCK)?;
        let (mut l, mut r) = ([0.; BLOCK], [0.; BLOCK]);
        for _ in 0..4 {
            offline.render_into(&mut l, &mut r);
        }
        ensure!(
            l.iter().any(|x| x.abs() > 1e-6),
            "silent Forge: {}",
            case.name
        );
    }
    Ok(())
}
