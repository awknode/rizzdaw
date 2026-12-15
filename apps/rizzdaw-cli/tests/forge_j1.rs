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
use std::{path::Path, process::Command, sync::Arc};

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

// A retained run must own its root. In particular, never save_atomic over
// an existing project when a capture path is reused by accident.
fn reserve_capture(root: &Path) -> std::io::Result<()> {
    if !root.is_absolute() {
        return Err(std::io::Error::other("RIZZ_J1_CAPTURE must be absolute"));
    }
    std::fs::create_dir(root)
}

#[test]
fn capture_requires_a_new_absolute_directory() {
    let temp = Staging::new(&std::env::temp_dir()).unwrap();
    let root = temp.path().join("capture");
    assert!(reserve_capture(Path::new(".")).is_err());
    reserve_capture(&root).unwrap();
    let project = root.join("C1-1.rizz");
    std::fs::write(&project, b"existing").unwrap();
    assert_eq!(
        reserve_capture(&root).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(std::fs::read(&project).unwrap(), b"existing");
}

#[test]
#[ignore = "eight-bar release journey, including 16-copy unison"]
fn verified_c1_wobble() {
    let capture = std::env::var_os("RIZZ_J1_CAPTURE").map(std::path::PathBuf::from);
    if let Some(root) = &capture {
        reserve_capture(root).expect("Choose a new absolute RIZZ_J1_CAPTURE folder");
    }
    let mut mismatches = Vec::new();
    for (bpm, expected) in [(140, 7.), (150, 7.5)] {
        let temp = Staging::new(&std::env::temp_dir()).unwrap();
        let parent = capture.as_deref().unwrap_or(temp.path());
        let folder = format!("J1-{bpm}");
        let starter = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .current_dir(parent)
            .args([
                "new-song",
                &folder,
                "--bars",
                "8",
                "--bpm",
                &bpm.to_string(),
            ])
            .output()
            .unwrap();
        assert!(starter.status.success(), "{starter:?}");
        let path = parent.join(folder).join("Song.rizz");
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
        // In addition to the wide saw sweep and 16-copy stress case, use
        // a dark square for the one-beat rate measurements. Its odd partials
        // are separated by 65 Hz. The low-pass sweep (49–129 Hz) keeps its
        // fifth and higher harmonics on the sloping side of the filter,
        // where log cutoff closely tracks the dB envelope. A wide sweep
        // flattens the top of the envelope for much of a single quarter.
        for (unison, pattern) in [(1, false), (16, false), (1, true)] {
            let id = DeviceId::new();
            let mut patch = json!({"version":1,"set":{
                "osc1.table":"Basic","osc1.pos":0.5,"osc1.unison":unison,"osc1.level":0.45,
                "filter1.mode":"low","filter1.cutoff":0.534,"filter1.resonance":0.35,
                "lfo1.global":true,"lfo1.origin":"transport","lfo1.shape":"sine","lfo1.sync":"1/8T","lfo1.bipolar":true},
                "route":[{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":0.32}]});
            if pattern {
                patch["set"]["osc1.pos"] = json!(1.0);
                patch["set"]["filter1.cutoff"] = json!(0.2);
                patch["set"]["lfo1.phase"] = json!(0.25);
                patch["route"][0]["depth"] = json!(0.07);
            }
            let slot = NativeInstrumentSlot {
                id,
                enabled: true,
                patch_json: patch.to_string(),
            };
            let converted = worker
                .convert(&doc, track.id(), slot.clone(), RATE)
                .unwrap();
            let saved = path.with_file_name(if pattern {
                "C1-square.rizz".into()
            } else {
                format!("C1-{unison}.rizz")
            });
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
                "J1 {bpm} BPM (pattern source: {pattern}): {:?} Hz, {:.2} dB swing, {peak_db:.2} dBFS",
                result.rate_hz, result.peak_to_trough_db
            );
            assert!((result.rate_hz.unwrap() / expected - 1.).abs() <= 0.02);
            assert!(result.peak_to_trough_db >= 12. && peak_db <= -0.3);
            if pattern {
                mismatches.extend(check_retimed_patch(
                    &host,
                    &live,
                    &saved,
                    track.id(),
                    id,
                    &full[0],
                ));
            }
            for block in [64, 256, 480, 512, 4096] {
                for (start, end) in [(0, frame(8)), (frame(2), frame(6))] {
                    if block == 512 && start == 0 {
                        continue;
                    }
                    let actual = pcm(&live, &host, id, block, start, end);
                    for (a, b) in actual.iter().zip(&full) {
                        assert_eq!(a.len(), end - start);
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
    assert!(mismatches.is_empty(), "M7: {mismatches:#?}");
    if let Some(root) = capture {
        println!("Verified J1 projects: {}", root.display());
    }
}

/// Change the clock on the saved, sustained C1 patch, then listen to the
/// reopened instrument. A stale backing or fixed-rate fallback cannot pass
/// the four independent beat measurements.
fn check_retimed_patch(
    host: &ProjectForge<'_>,
    doc: &Document,
    saved: &std::path::Path,
    owner: rizz_core::TrackId,
    id: DeviceId,
    original: &[f32],
) -> Vec<String> {
    let rates = ["1/4", "1/8", "1/8T", "1/16"];
    let steps = rates.map(|rate| json!({"length":"1/4", "rate":rate}));
    let revised = host
        .regenerate(doc, owner, |slot, _| {
            let mut patch: Value = serde_json::from_str(&slot.patch_json)?;
            // Retiming is a single edit. Preserve the sustained instrument's
            // initial phase, depth, cutoff and timbre across the round trip.
            patch["set"]["lfo1.pattern"] = json!({"steps":steps, "mode":"reset"});
            slot.patch_json = patch.to_string();
            Ok(())
        })
        .unwrap();
    let path = saved.with_file_name("Rate-pattern.rizz");
    save_atomic(
        &path,
        &revised,
        &Default::default(),
        host,
        &SaveOptions::default(),
    )
    .unwrap();
    let factory = DspProcessorFactory::new();
    let reader = ProjectForge::new(&path, &NoCodec, &factory);
    let reopened = open_project(&path, &reader).unwrap().document;
    let wrapper = |d: &Document| d.track(owner).unwrap().clips()[0].media();
    assert_ne!(wrapper(doc), wrapper(&reopened));
    assert_eq!(
        wrapper(&open_project(saved, host).unwrap().document),
        wrapper(doc)
    );
    let bpm = doc.tempo().get();
    let edge = |beat: usize| (beat as f64 * 60. * f64::from(RATE) / bpm).round() as usize;
    let end = edge(9);
    let full = pcm(&reopened, &reader, id, 480, 0, end);
    assert!(
        full[0]
            .iter()
            .zip(original)
            .any(|(&a, &b)| (a - b).abs() > 0.001)
    );
    let seek = edge(6) + 137;
    let range = pcm(&reopened, &reader, id, 4096, seek, end);
    for (a, b) in range.iter().zip(&full) {
        assert_eq!(a.len(), end - seek);
        assert_eq!(b.len(), end);
        assert!(
            a.iter()
                .zip(&b[seek..])
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
    }
    let mono: Vec<_> = full[0]
        .iter()
        .zip(&full[1])
        .map(|(&l, &r)| (f64::from(l) + f64::from(r)) * 0.5)
        .collect();
    let report = spectral::analyze(&mono, RATE, 0..end, Some(bpm)).unwrap();
    let mut mismatches = Vec::new();
    for (i, label) in rates.into_iter().enumerate() {
        let beat = edge(4 + i)..edge(5 + i);
        let envelope: Vec<_> = report
            .frames
            .iter()
            .filter(|frame| beat.contains(&(frame.at_sample as usize)))
            .map(|frame| frame.wobble_dbfs)
            .collect();
        let detected = wobble::detect(&envelope, bpm);
        let target = bpm * (i + 1) as f64 / 60.;
        println!("M7 {bpm} BPM: expected {label}, got {detected:?}");
        if detected.division != label
            || !detected
                .rate_hz
                .is_some_and(|hz| (hz / target - 1.).abs() <= 0.03)
        {
            mismatches.push(format!(
                "{bpm} BPM, expected {label} ({target} Hz): {detected:?}"
            ));
        }
    }
    mismatches
}
