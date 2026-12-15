//! V13: measure live Forge synthesis separately from setup and print generation.
pub(super) mod profile;
mod tail;

use anyhow::{Result, anyhow, ensure};
use rizz_core::engine_api::{EngineCommandSink, MeterTarget};
use rizz_core::{
    BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, DeviceSlot, Document, MediaId, MediaRef,
    NativeInstrumentSlot, Passthrough, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
    document::Blake3Hex, processor::Processor,
};
use rizz_engine::{
    DspProcessorFactory, Engine, EngineConfig, NoPlugins, OfflineRenderer, RenderPlan,
    adapters::{MediaBuffer, MediaProvider, ProcessorFactory},
    compile,
    forge_node::Patch,
    forge_patch::RecipeBanks,
    forge_score::{self, Prepared},
};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
const BLOCK: usize = 480;
const RELEASE_WINDOW: (usize, usize) = (32, 600);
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

fn document(case: Fixture) -> Result<Document> {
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
    Ok(doc)
}

fn build(case: Fixture) -> Result<Arc<RenderPlan>> {
    let doc = document(case)?;
    let plan = compile(&doc, &case, &case, &NoPlugins, CONFIG)?;
    ensure!(plan.report().is_clean(), "{:?}", plan.report());
    case.check(&plan)?;
    Ok(Arc::new(plan))
}

struct Cost {
    offline_x: f64,
    mean_ms: f64,
    max_ms: f64,
    core_pct: f64,
}

fn cost(offline: Duration, times: &[Duration]) -> Cost {
    let period = BLOCK as f64 / f64::from(RATE);
    let calls = times.len() as f64;
    let mean = times.iter().sum::<Duration>().as_secs_f64() / calls;
    Cost {
        offline_x: period * calls / offline.as_secs_f64(),
        mean_ms: mean * 1000.,
        max_ms: times.iter().max().unwrap().as_secs_f64() * 1000.,
        core_pct: 100. * mean / period,
    }
}

fn active(left: &[f32], right: &[f32]) -> bool {
    [left, right].iter().all(|ch| {
        ch.chunks(BLOCK).all(|block| {
            block.iter().all(|x| x.is_finite()) && block.iter().any(|x| x.abs() > 1e-7)
        })
    })
}

fn measure(case: Fixture, warm: usize, calls: usize) -> Result<Cost> {
    Ok(window(case, warm, calls)?.0)
}

fn window(case: Fixture, warm: usize, calls: usize) -> Result<(Cost, Vec<Duration>)> {
    measure_with(case, warm, calls, || build(case), |plan| case.check(plan))
}

fn measure_with(
    case: Fixture,
    warm: usize,
    calls: usize,
    fresh: impl Fn() -> Result<Arc<RenderPlan>>,
    check: impl Fn(&RenderPlan) -> Result<()>,
) -> Result<(Cost, Vec<Duration>)> {
    let frames = calls * BLOCK;
    let end = ((warm + calls) * BLOCK) as i64;
    ensure!(calls > 0 && end < FRAMES, "outside held notes");
    let (mut l, mut r) = (vec![0.; frames], vec![0.; frames]);
    let mut offline = OfflineRenderer::new(fresh()?, BLOCK)?;
    for _ in 0..warm {
        offline.render_into(&mut l[..BLOCK], &mut r[..BLOCK]);
    }
    let start = Instant::now();
    offline.render_into(&mut l, &mut r);
    let elapsed = start.elapsed();
    ensure!(
        active(&l, &r) && !offline.engine_mut().is_faulted(),
        "inactive offline output"
    );
    ensure!(
        offline.engine_mut().position_samples() == end,
        "offline clock"
    );
    check(
        offline
            .engine_mut()
            .active_plan()
            .ok_or_else(|| anyhow!("offline plan"))?,
    )?;

    // Fresh node state, same sample window. Keep all output for exact
    // comparison; the timer covers only the actual callback entry point.
    let mut parts = Engine::create(CONFIG)?;
    parts.handle.submit_plan(fresh()?)?;
    parts.engine.start_without_fade();
    let (mut a, mut b) = (vec![0.; frames], vec![0.; frames]);
    for _ in 0..warm {
        parts
            .engine
            .process_block(&mut [&mut a[..BLOCK], &mut b[..BLOCK]], BLOCK);
    }
    while parts.handle.pop_meter().is_some() {}
    let mut times = vec![Duration::ZERO; calls];
    for (index, ((left, right), time)) in a
        .as_chunks_mut::<BLOCK>()
        .0
        .iter_mut()
        .zip(b.as_chunks_mut::<BLOCK>().0)
        .zip(&mut times)
        .enumerate()
    {
        // Require fresh track peaks even if the queue filled earlier.
        if index == calls.saturating_sub(8) {
            while parts.handle.pop_meter().is_some() {}
        }
        let mut output: [&mut [f32]; 2] = [left, right];
        let start = Instant::now();
        parts.engine.process_block(&mut output, BLOCK);
        *time = start.elapsed();
    }
    ensure!(
        !parts.engine.is_faulted() && parts.engine.position_samples() == end,
        "callback clock or fault"
    );
    check(
        parts
            .engine
            .active_plan()
            .ok_or_else(|| anyhow!("callback plan"))?,
    )?;
    ensure!(a == l && b == r, "offline and callback disagree");
    let mut heard = vec![false; case.tracks];
    while let Some(m) = parts.handle.pop_meter() {
        if let MeterTarget::Track(id) = m.target {
            for (i, signal) in heard.iter_mut().enumerate() {
                if id == TrackId::from_u128(identity(i) + 3) && m.peak_l.max(m.peak_r) > 1e-7 {
                    *signal = true;
                }
            }
        }
    }
    ensure!(heard.iter().all(|v| *v), "inactive lane: {heard:?}");
    Ok((cost(elapsed, &times), times))
}

pub(super) fn run() -> Result<()> {
    let (warm, calls) = if cfg!(debug_assertions) {
        (8, 12)
    } else {
        RELEASE_WINDOW
    };
    println!(
        "forge rate={RATE} block={BLOCK} warm={warm} calls={calls} J1 targets: offline>=40x mean<=5% core"
    );
    let repeats = if cfg!(debug_assertions) { 1 } else { 3 };
    for pass in 1..=repeats {
        println!("forge pass {pass}/{repeats}");
        for case in CASES {
            let (c, mut times) = window(case, warm, calls)?;
            let tail = tail::summarize(&mut times, warm, calls, pass);
            let voices: usize = (0..case.tracks).map(|lane| case.voices(lane)).sum();
            println!(
                "forge {} tracks={} voices={voices} saw_unison={} fx={} offline={:.3}x mean={:.6}ms max={:.6}ms core={:.3}% {tail}",
                case.name,
                case.tracks,
                case.unison,
                case.effects,
                c.offline_x,
                c.mean_ms,
                c.max_ms,
                c.core_pct
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_engine::alloc_guard::{assert_no_alloc, is_installed};

    #[test]
    fn ten_ms_deadline_and_offline_units() {
        let c = cost(
            Duration::from_micros(500),
            &[Duration::from_micros(250), Duration::from_micros(750)],
        );
        assert_eq!(c.offline_x, 40.);
        assert_eq!(c.mean_ms, 0.5);
        assert_eq!(c.max_ms, 0.75);
        assert_eq!(c.core_pct, 5.);
    }

    #[test]
    fn live_heavy_tracks_agree_with_offline_and_reject_silence() -> Result<()> {
        assert!(!active(&[0.; BLOCK], &[0.5; BLOCK]));
        assert!(!active(&[1., f32::NAN], &[0.5; 2]));
        measure(HEAVY, 8, 8)?;
        Ok(())
    }

    #[test]
    fn j1_partition_independent_and_guarded() -> Result<()> {
        assert!(is_installed());
        let render = |block| -> Result<_> {
            let mut offline = OfflineRenderer::new(build(J1)?, block)?;
            let (mut l, mut r) = (vec![0.; 8641], vec![0.; 8641]);
            assert_no_alloc(|| offline.render_into(&mut l, &mut r));
            ensure!(active(&l[BLOCK..], &r[BLOCK..]));
            Ok((l, r))
        };
        assert!(render(127)? == render(480)?);
        Ok(())
    }

    #[test]
    fn heavy_install_and_sustained_callbacks_are_guarded() -> Result<()> {
        assert!(is_installed());
        let mut parts = Engine::create(CONFIG)?;
        parts.handle.submit_plan(build(HEAVY)?)?;
        parts.engine.start_without_fade();
        let (mut l, mut r) = ([0.; BLOCK], [0.; BLOCK]);
        for _ in 0..8 {
            assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], BLOCK));
        }
        assert!(active(&l, &r));
        assert!(!parts.engine.is_faulted());
        Ok(())
    }
}
