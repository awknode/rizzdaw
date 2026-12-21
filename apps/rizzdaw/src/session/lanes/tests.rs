use super::*;
use crate::{AppOptions, AppPaths};
use rizz_ui::model::{ModelAction, Selection, UiModel};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
mod loop_journey;

#[test]
fn punch_preserves_the_envelope_outside_the_write_and_coalesces_holds() {
    let mut lane = Lane {
        device: DeviceId::new(),
        parameter: Parameter::Builtin {
            kind: rizz_core::BuiltinKind::GainPan,
            key: "gain_db".into(),
        },
        points: vec![],
    };
    for (tick, value) in [(0, -12.), (480, -6.), (960, 0.)] {
        lane.put(Point {
            tick,
            value,
            shape: Shape::Linear,
        })
        .unwrap();
    }
    let mut take = Take::new(&lane);
    for tick in 240..=720 {
        take.sample(tick, -18.).unwrap();
    }
    assert_eq!(take.written.points.len(), 2);
    let merged = take.merge().unwrap();
    for tick in 0..=960 {
        let expected = if (240..=720).contains(&tick) {
            -18.
        } else {
            -12. + tick as f64 / 80.
        };
        assert!((merged.at(tick).unwrap() - expected).abs() < 1e-10);
    }
}

fn settle(session: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        session.tick().unwrap();
        if !session.busy() && !session.host().scan_running() && !session.plugins.dirty() {
            return;
        }
        assert!(Instant::now() < deadline, "{:?}", session.notices);
        std::thread::sleep(Duration::from_millis(4));
    }
}

#[test]
#[ignore = "set RIZZ_FLOW_BIN to the directory containing rizzdaw-cli and rizz-test-plugin"]
fn automated_clap_freeze_prints_exact_step_and_thaws_after_container_reopen() {
    use std::{
        env::consts::{DLL_PREFIX, DLL_SUFFIX, EXE_SUFFIX},
        fs,
        path::PathBuf,
    };
    let bin = PathBuf::from(std::env::var_os("RIZZ_FLOW_BIN").unwrap());
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let dir = root.path();
    fs::copy(
        bin.join(format!("{DLL_PREFIX}rizz_test_plugin{DLL_SUFFIX}")),
        dir.join("gain.clap"),
    )
    .unwrap();
    fs::write(
        dir.join("settings.json"),
        serde_json::json!({"plugin_folders":[dir]}).to_string(),
    )
    .unwrap();
    let mut s = Session::new(&AppOptions {
        null_audio: true,
        scanner: Some(bin.join(format!("rizzdaw-cli{EXE_SUFFIX}"))),
        isolated_clap_files: Some(vec![dir.join("gain.clap")]),
        paths: Some(AppPaths::under(dir)),
        ..Default::default()
    })
    .unwrap();
    let path = dir.join("dry.wav");
    let mut wav = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..48000 {
        wav.write_sample(8192i16).unwrap();
    }
    wav.finalize().unwrap();
    s.apply(ModelAction::ImportFiles {
        paths: vec![path],
        track: None,
        at_ticks: 0,
    })
    .unwrap();
    settle(&mut s);
    let id = s.document().tracks()[0].id();
    s.apply(ModelAction::Select(Selection {
        track: Some(id),
        ..Default::default()
    }))
    .unwrap();
    s.apply(ModelAction::InsertDevice("RizzDAW Test Plugin".into()))
        .unwrap();
    settle(&mut s);
    let target = s
        .lane_targets()
        .into_iter()
        .find(|t| t.owner == Some(id) && t.id == 1)
        .unwrap();
    let lane = Lane {
        device: target.device,
        parameter: target.parameter.clone(),
        points: vec![
            Point {
                tick: 0,
                value: 0.5,
                shape: Shape::Step,
            },
            Point {
                tick: 961,
                value: 1.5,
                shape: Shape::Step,
            },
        ],
    };
    s.commit_lane(&target, lane.clone()).unwrap();
    settle(&mut s);
    let count = s.undo_len();
    s.bounce(id, true).unwrap();
    settle(&mut s);
    let track = s.document().track(id).unwrap();
    assert!(rizz_engine::freeze::is_frozen(track), "{:?}", s.notices);
    assert_eq!(s.undo_len(), count + 1);
    assert!(track.devices().is_empty());
    let audio = s.audio.cache.native(track.clips()[0].media()).unwrap();
    assert_eq!(audio.sample_rate(), 48000);
    assert_eq!(audio.frames(), 48000);
    for channel in audio.channels() {
        for (i, x) in channel.iter().enumerate() {
            let expected = if i < 24025 { 0.125 } else { 0.375 };
            assert!((*x - expected).abs() <= 1e-6, "frame {i}: {x}");
        }
    }
    let file = dir.join("print.rizz");
    s.save_as(&file).unwrap();
    settle(&mut s);
    s.open(&file).unwrap();
    settle(&mut s);
    s.set_frozen(id, false).unwrap();
    settle(&mut s);
    let track = s.document().track(id).unwrap();
    assert_eq!(track.devices()[0].id(), target.device);
    assert_eq!(Lanes::read(track).unwrap().lanes, [lane]);
    assert!(
        s.lane_targets()
            .iter()
            .any(|t| t.device == target.device && t.id == 1)
    );
}
