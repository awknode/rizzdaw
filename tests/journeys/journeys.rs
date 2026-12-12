//! SPEC §1.2: headless journeys through public APIs and the real CLI.

mod driver;
mod fixture;
#[cfg(feature = "gui")]
mod gui;
mod playback;
mod plugin;
mod recovery;

#[global_allocator]
static ALLOC: rizz_engine::alloc_guard::CountingAllocator =
    rizz_engine::alloc_guard::CountingAllocator;

use std::sync::Arc;
use std::time::{Duration, Instant};

use rizz_core::engine_api::{EngineCommandSink, MeterTarget, TransportCmd};
use rizz_engine::{DspProcessorFactory, Engine, EngineConfig, NoPlugins, NullAudioIo, compile};
use rizz_persist::{SaveJob, SaveOptions, ThreadWorker, open_project, save_in_background};

use driver::Case;
use fixture::{BAR, Codec, Take, save, source};

#[test]
fn j1_arrange_and_play() {
    let case = Case::new("J-1");
    let take = Take::arrange(&case.dir);
    save(&case.song(), &take.doc, &take.ext);
    let info = case.info(&case.song());
    assert_eq!(info["media_count"], 2);
    assert_eq!(info["track_count"], 2);
    assert_eq!(info["clip_count"], 2);
    let tracks = &info["tracks"];
    let low = &tracks[0]["clips"][0];
    let high = &tracks[1]["clips"][0];
    assert_eq!(low["start_ticks"], 960);
    assert_eq!(low["length_ticks"], 1440);
    assert_eq!(high["start_ticks"], 2160);
    assert_eq!(high["length_ticks"], 1680);
    assert_eq!(high["source_offset_frames"], 6000);

    // 25 frames/tick, centre pan. Check both channels *through* the
    // overlap, including the first and last frames of each clip.
    let wav = case.render(&case.song(), "arrangement.wav", 512, BAR);
    let low = source(220.);
    let high = source(660.);
    let mut expected = vec![0.; BAR];
    expected[24_000..60_000].copy_from_slice(&low[..36_000]);
    for (out, sample) in expected[54_000..].iter_mut().zip(&high[6000..]) {
        *out += sample;
    }
    for (i, &sample) in wav.iter().enumerate() {
        let want = expected[i / 2] * std::f32::consts::FRAC_1_SQRT_2;
        assert!(
            (sample - want).abs() <= 1e-6,
            "sample {i}: {sample} vs {want}"
        );
    }

    let cfg = EngineConfig::new(48_000, 512);
    let plan = compile(
        &take.doc,
        &take.media,
        &DspProcessorFactory,
        &NoPlugins,
        cfg,
    )
    .unwrap();
    assert!(plan.report().is_clean(), "{}", plan.report());
    let mut parts = Engine::create(cfg).unwrap();
    let handle = &mut parts.handle;
    handle.submit_plan(Arc::new(plan)).unwrap();
    handle.transport(TransportCmd::Play).unwrap();
    let null = NullAudioIo::start(parts.engine, 512).unwrap();
    let mut audible = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut previous = 0;
    loop {
        let status = handle.status().snapshot();
        assert!(Instant::now() < deadline, "stalled: {status:?}");
        assert!(status.position_samples >= previous);
        previous = status.position_samples;
        while let Some(m) = handle.pop_meter() {
            if m.peak_l > 0.01 && m.peak_r > 0.01 {
                audible.push(m.target);
            }
        }
        if status.playing && previous >= 60_000 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(audible.contains(&MeterTarget::Master));
    for track in take.doc.tracks() {
        assert!(audible.contains(&MeterTarget::Track(track.id())));
    }
    handle.transport(TransportCmd::Stop).unwrap();
    while handle.status().snapshot().playing {
        assert!(Instant::now() < deadline, "transport didn't stop");
        std::thread::sleep(Duration::from_millis(5));
    }
    null.stop().unwrap();
    assert_eq!(handle.status().snapshot().position_samples, 0);
}

#[test]
fn j3_save_quit_reopen() {
    let case = Case::new("J-3");
    let expected = {
        let take = Take::mixed(&case.dir);
        let job = SaveJob {
            path: case.song(),
            document: take.doc.clone(),
            extensions: Arc::new(take.ext.clone()),
            codec: Arc::new(Codec),
            options: SaveOptions::default(),
        };
        save_in_background(&ThreadWorker, job).wait().unwrap();
        // No running job, engine, or media cache survives this scope.
        (take.doc, take.ext)
    };
    let info = case.info(&case.song());
    assert_eq!(info["project_id"], expected.0.meta().id.to_string());
    assert_eq!(info["title"], "MySong");
    assert_eq!(info["device_count"], 2);
    let devices = &info["tracks"][0]["devices"];
    assert_eq!(devices[0]["type"], "builtin.filter");
    assert_eq!(devices[0]["params"]["freq_hz"], 1_500.);
    assert_eq!(devices[1]["type"], "builtin.compressor");
    assert_eq!(devices[1]["params"]["threshold_db"], -24.);

    let reopened = open_project(&case.song(), &Codec).unwrap();
    assert!(!reopened.read_only && reopened.warnings.is_empty());
    assert_eq!(reopened.document, expected.0);
    assert_eq!(reopened.extensions, expected.1);
    let copy = case.dir.join("Copy.rizz");
    save(&copy, &reopened.document, &reopened.extensions);
    let round_trip = open_project(&copy, &Codec).unwrap();
    assert_eq!(round_trip.document, expected.0);
    assert_eq!(round_trip.extensions, expected.1);
    assert_eq!(case.info(&copy), info);
    case.render(&copy, "reopened.wav", 512, BAR);
}
