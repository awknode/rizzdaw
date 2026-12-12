//! SPEC §1.2: headless journeys through public APIs and the real CLI.

mod driver;
mod fixture;

use std::sync::Arc;
use std::time::{Duration, Instant};

use rizz_core::engine_api::{EngineCommandSink, MeterTarget, TransportCmd};
use rizz_engine::{DspProcessorFactory, Engine, EngineConfig, NoPlugins, NullAudioIo, compile};

use driver::Case;
use fixture::{BAR, Take, save, source};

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
