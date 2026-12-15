//! Release probe of the expanded J1 patch. Preset discovery, the agent and
//! human macro gestures still need their own acceptance runs.
use rizz_core::{DeviceId, Document, NativeInstrumentSlot, Passthrough};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, alloc_guard,
    analysis::{spectral, wobble},
    compile,
};
use rizz_persist::{NoCodec, SaveOptions, open_project, save_atomic};
use rizzdaw_cli::{Staging, forge::ProjectForge};
use serde_json::{Value, json};
use std::{process::Command, sync::Arc};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;
const RATE: u32 = 48000;

fn pcm(
    doc: &Document,
    host: &ProjectForge<'_>,
    id: DeviceId,
    block: usize,
    start: usize,
    end: usize,
) -> [Vec<f32>; 2] {
    // No decoded media: the verified instrument must supply the audio.
    let media = MediaCacheProvider::from(rizz_media::MediaCache::new());
    let cfg = EngineConfig {
        sample_rate: RATE,
        max_block: block,
        ..Default::default()
    };
    let plan = Arc::new(compile(doc, &media, host, &NoPlugins, cfg).unwrap());
    assert_eq!(plan.device_available(id), Some(true));
    assert!(plan.report().warnings.is_empty());
    let mut player = OfflineRenderer::new(plan.clone(), block).unwrap();
    let (mut a, mut b) = (vec![0.; start], vec![0.; start]);
    let (mut l, mut r) = (vec![0.; end - start], vec![0.; end - start]);
    alloc_guard::assert_no_alloc(|| {
        if start > 0 {
            player.render_into(&mut a, &mut b);
        }
        player.render_into(&mut l, &mut r);
    });
    assert!(!player.engine_mut().is_faulted());
    assert_eq!(plan.device_nonfinite_count(id), Some(0));
    assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    assert!(l.iter().any(|x| x.abs() > 0.001));
    [l, r]
}

#[test]
#[ignore = "eight-bar release journey, including 16-copy unison"]
fn verified_c1_wobble() {
    for (bpm, expected) in [(140, 7.), (150, 7.5)] {
        let temp = Staging::new(&std::env::temp_dir()).unwrap();
        let starter = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .current_dir(temp.path())
            .args(["new-song", "J1", "--bars", "8", "--bpm", &bpm.to_string()])
            .output()
            .unwrap();
        assert!(starter.status.success(), "{starter:?}");
        let path = temp.path().join("J1/Song.rizz");
        let original = open_project(&path, &NoCodec).unwrap().document;
        let tempo = f64::from(bpm);
        assert_eq!(original.tempo().get(), tempo);
        let frame = |bars: u32| (f64::from(bars) * 240. * f64::from(RATE) / tempo).round() as usize;
        let track = original
            .tracks()
            .iter()
            .find(|t| t.name() == "Bass")
            .unwrap();
        let clip = &track.clips()[0];
        let mut fields: Value =
            serde_json::from_str(clip.passthrough().as_json().unwrap()).unwrap();
        let midi = &mut fields["org.rizzdaw.pattern"]["midi"];
        assert_eq!(midi["bars"], 8);
        midi["notes"] = json!([{"start":0,"duration":30720,"key":24,"velocity":100}]);
        let c1 = (**clip)
            .clone()
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        let bass = (**track).clone().with_clips(vec![Arc::new(c1)]);
        let doc = (*original).clone().with_tracks(vec![Arc::new(bass)]);
        let factory = DspProcessorFactory::new();
        let worker = ProjectForge::new(&path, &NoCodec, &factory);
        for unison in [1, 16] {
            let id = DeviceId::new();
            let patch = json!({"version":1,"set":{
                "osc1.table":"Basic","osc1.pos":0.5,"osc1.unison":unison,"osc1.level":0.45,
                "filter1.mode":"low","filter1.cutoff":0.534,"filter1.resonance":0.35,
                "lfo1.global":true,"lfo1.origin":"transport","lfo1.shape":"sine","lfo1.sync":"1/8T","lfo1.bipolar":true},
                "route":[{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":0.32}]});
            let slot = NativeInstrumentSlot {
                id,
                enabled: true,
                patch_json: patch.to_string(),
            };
            let converted = worker
                .convert(&doc, track.id(), slot.clone(), RATE)
                .unwrap();
            let saved = path.with_file_name(format!("C1-{unison}.rizz"));
            save_atomic(
                &saved,
                &converted,
                &Default::default(),
                &worker,
                &SaveOptions::default(),
            )
            .unwrap();
            let host = ProjectForge::new(&saved, &NoCodec, &factory);
            let live = open_project(&saved, &host).unwrap().document;
            assert_eq!(
                live.track(track.id()).unwrap().native_instrument(),
                Some(&slot)
            );
            let full = pcm(&live, &host, id, 512, 0, frame(8));
            if unison == 16 {
                continue;
            }
            let peak = full.iter().flatten().fold(0_f32, |m, x| m.max(x.abs()));
            let mono: Vec<_> = full[0]
                .iter()
                .zip(&full[1])
                .map(|(&l, &r)| (f64::from(l) + f64::from(r)) * 0.5)
                .collect();
            let report = spectral::analyze(&mono, RATE, 0..mono.len(), Some(tempo)).unwrap();
            let envelope: Vec<_> = report.frames.iter().map(|f| f.journey_dbfs).collect();
            let result = wobble::detect(&envelope, tempo);
            let peak_db = 20. * peak.log10();
            println!(
                "J1 {bpm} BPM: {:?} Hz, {:.2} dB swing, {peak_db:.2} dBFS",
                result.rate_hz, result.peak_to_trough_db
            );
            assert!((result.rate_hz.unwrap() / expected - 1.).abs() <= 0.02);
            assert!(result.peak_to_trough_db >= 12. && peak_db <= -0.3);
            for block in [64, 256, 480, 512, 4096] {
                for (start, end) in [(0, frame(8)), (frame(2), frame(6))] {
                    if block == 512 && start == 0 {
                        continue;
                    }
                    let actual = pcm(&live, &host, id, block, start, end);
                    for (a, b) in actual.iter().zip(&full) {
                        assert_eq!(
                            a.iter()
                                .zip(&b[start..end])
                                .position(|(x, y)| x.to_bits() != y.to_bits()),
                            None,
                            "{bpm} BPM, block {block}, start {start}"
                        );
                    }
                }
            }
        }
    }
}
