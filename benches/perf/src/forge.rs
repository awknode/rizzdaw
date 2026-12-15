//! V13: measure live Forge synthesis separately from setup and print generation.
use anyhow::{Result, anyhow, ensure};
use rizz_core::{
    BuiltinKind, Clip, ClipId, DeviceId, DeviceSlot, Document, MediaId, MediaRef,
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
struct Fixture;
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
        if score.render_key.as_str() != blake3::hash(slot.patch_json.as_bytes()).to_hex().as_str()
            || score.notes.len() != 4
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

fn build() -> Result<Arc<RenderPlan>> {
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
    let id = BASE + 16;
    let slot = NativeInstrumentSlot {
        id: DeviceId::from_u128(id),
        enabled: true,
        patch_json: wobble(),
    };
    let notes: Vec<_> = [24, 31, 36, 40]
        .into_iter()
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
    let track = Track::new(TrackId::from_u128(id + 3), "Forge", Rgb::new(30, 120, 200))
        .with_clip(Arc::new(wrapper))
        .with_native_instrument(Some(slot));
    doc = doc.with_track(Arc::new(track));
    let plan = compile(&doc, &Fixture, &Fixture, &NoPlugins, CONFIG)?;
    ensure!(plan.report().is_clean(), "{:?}", plan.report());
    ensure!(
        plan.device_available(DeviceId::from_u128(id)) == Some(true),
        "missing live Forge"
    );
    Ok(Arc::new(plan))
}

pub(super) fn run() -> Result<()> {
    let mut offline = OfflineRenderer::new(build()?, BLOCK)?;
    let (mut l, mut r) = ([0.; BLOCK], [0.; BLOCK]);
    offline.render_into(&mut l, &mut r);
    ensure!(l.iter().any(|x| x.abs() > 1e-6), "silent Forge");
    Ok(())
}
