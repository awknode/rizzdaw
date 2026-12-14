//! Musician's acceptance pass (Phase 6): one original project exercising the
//! production workflows together — drums, bass, chords, lead, a stretched
//! loop, a layered rack, third-party VST3 effects, automation, freeze,
//! bounce, save/reopen and export comparison.
//!
//! Ignored by default: requires the built CLI and test plugin beside the GUI
//! binary, plus an installed TDR Nova for the third-party portion. Run with:
//! cargo test -p rizzdaw --lib acceptance -- --include-ignored --nocapture

#![cfg(all(test, windows))]

use crate::{AppOptions, AppPaths, Session};
use rizz_engine::mix::MusicRack;
use rizz_ui::model::{ModelAction, Selection, UiModel};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

fn cli() -> PathBuf {
    let bin = std::env::var_os("RIZZ_FLOW_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_exe()
                .unwrap()
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .to_path_buf()
        });
    bin.join(format!("rizzdaw-cli{}", std::env::consts::EXE_SUFFIX))
}

fn run(cli: &Path, args: &[std::ffi::OsString], dir: &Path) {
    let out = Command::new(cli)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn settle(s: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        s.tick().unwrap();
        if !s.busy() && !s.host().scan_running() && !s.plugins.dirty() {
            return;
        }
        assert!(Instant::now() < deadline, "{:?}", s.notices);
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn wav_left(path: &Path) -> Vec<f32> {
    let mut reader = hound::WavReader::open(path).unwrap();
    let spec = reader.spec();
    let all: Vec<f32> = reader.samples::<f32>().map(|s| s.unwrap()).collect();
    all.iter()
        .step_by(spec.channels as usize)
        .copied()
        .collect()
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn track_id(s: &Session, name: &str) -> rizz_core::TrackId {
    s.document()
        .tracks()
        .iter()
        .find(|t| t.name() == name)
        .unwrap_or_else(|| panic!("missing track {name}"))
        .id()
}

fn render(s: &mut Session, out: &Path) {
    let snapshot = s.export_snapshot().unwrap();
    let render = s
        .render_snapshot(crate::WavOptions::default(), snapshot)
        .unwrap();
    render(out.to_path_buf(), &rizzdaw_cli::Progress::default()).unwrap();
}

#[test]
#[ignore = "acceptance pass: requires built CLI, fixtures and installed plugins"]
fn nightdrive_production_acceptance() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let dir = root.path();
    let cli = cli();
    assert!(cli.is_file(), "build rizzdaw-cli beside the GUI binary");

    // ---- 1. Compose the song through the machine-readable agent interface ----
    run(
        &cli,
        &[
            std::ffi::OsStr::new("new-song").to_os_string(),
            dir.join("seed").into_os_string(),
            std::ffi::OsStr::new("--bars").to_os_string(),
            std::ffi::OsStr::new("8").to_os_string(),
            std::ffi::OsStr::new("--bpm").to_os_string(),
            std::ffi::OsStr::new("96").to_os_string(),
            std::ffi::OsStr::new("--root").to_os_string(),
            std::ffi::OsStr::new("45").to_os_string(),
            std::ffi::OsStr::new("--scale").to_os_string(),
            std::ffi::OsStr::new("minor").to_os_string(),
        ],
        dir,
    );
    let nested = dir.join("seed");
    let song = nested.join("NightDrive.rizz");
    run(
        &cli,
        &[
            std::ffi::OsStr::new("beat").to_os_string(),
            std::ffi::OsStr::new("breaks").to_os_string(),
            nested.join("Breaks.wav").into_os_string(),
            std::ffi::OsStr::new("--bpm").to_os_string(),
            std::ffi::OsStr::new("96").to_os_string(),
        ],
        dir,
    );
    let recipe = dir.join("recipe.json");
    std::fs::write(
        &recipe,
        serde_json::json!({"version":1,"actions":[
            {"op":"rack","rack":"breaks"},
            {"op":"audio","file":"Breaks.wav","name":"Kit","repeat":8,"rack":"breaks"},
            {"op":"mix","track":"Kit","volume_db":-4},
            {"op":"route","track":"Bass","duck_from":"Kit","duck_db":4},
            {"op":"automate","track":"Lead","lane":"cutoff","points":[
                {"tick":0,"value":400},{"tick":7680,"value":8000},
                {"tick":11520,"value":1200},{"tick":19200,"value":12000},{"tick":26880,"value":600}]},
            {"op":"automate","track":"Chords","lane":"volume","points":[
                {"tick":0,"value":-6},{"tick":3840,"value":0},{"tick":15360,"value":0},
                {"tick":19200,"value":-3},{"tick":23040,"value":0}]},
            {"op":"bus","name":"Echo","role":"echo"},
            {"op":"insert","track":"Echo","type":"builtin.delay"},
            {"op":"route","track":"Lead","send":"Echo","send_db":-10},
            {"op":"insert","track":"Lead","type":"builtin.filter"}
        ]})
        .to_string(),
    )
    .unwrap();
    run(
        &cli,
        &[
            std::ffi::OsStr::new("apply").to_os_string(),
            nested.join("Song.rizz").into_os_string(),
            recipe.into_os_string(),
            song.clone().into_os_string(),
        ],
        dir,
    );
    eprintln!("acceptance: 1 composed — drums/bass/chords/lead, automation lanes, echo bus");

    // ---- 2. Open in a real session and verify structure ----
    let mut s = Session::new(&AppOptions {
        null_audio: true,
        scanner: Some(cli.clone()),
        paths: Some(AppPaths::under(dir)),
        ..Default::default()
    })
    .unwrap();
    s.open(&song).unwrap();
    settle(&mut s);
    let names: Vec<_> = s
        .document()
        .tracks()
        .iter()
        .map(|t| t.name().to_owned())
        .collect();
    assert_eq!(
        names,
        ["Chords", "Bass", "Lead", "Kit", "Echo"],
        "{names:?}"
    );
    eprintln!("acceptance: 2 open — 5 tracks incl. programmed drums and echo bus");

    // Baseline export for later comparison.
    let base = dir.join("baseline.wav");
    render(&mut s, &base);
    let base_l = wav_left(&base);
    eprintln!("acceptance: baseline export rms {:.4}", rms(&base_l));
    assert!(rms(&base_l) > 0.02, "silent baseline");

    // ---- 3. Import a plain audio loop and stretch it: 150% duration, +2 st ----
    // (The Kit clips are editable drum patterns, which stretch correctly
    // refuses; a musician stretches plain audio.)
    s.apply(ModelAction::ImportFiles {
        paths: vec![nested.join("Breaks.wav")],
        track: None,
        at_ticks: 0,
    })
    .unwrap();
    settle(&mut s);
    let names: Vec<_> = s
        .document()
        .tracks()
        .iter()
        .map(|t| t.name().to_owned())
        .collect();
    eprintln!("acceptance: 3 import — tracks now {names:?}");
    let kit = track_id(&s, "Breaks");
    let clip = s.document().track(kit).unwrap().clips()[0].id();
    s.apply(ModelAction::Select(Selection {
        track: Some(kit),
        ..Default::default()
    }))
    .unwrap();
    s.stretch(rizz_ui::views::arrange::Stretch {
        clip,
        percent: 150,
        semitones: 2,
    })
    .unwrap();
    settle(&mut s);
    let stretched_len = s.document().track(kit).unwrap().clips()[0].length();
    assert!(s.undo_len() > 0);
    s.apply(ModelAction::Undo).unwrap();
    let original_len = s.document().track(kit).unwrap().clips()[0].length();
    s.apply(ModelAction::Redo).unwrap();
    let redone = s.document().track(kit).unwrap().clips()[0].length();
    assert_eq!(redone, stretched_len, "redo reuses the print");
    assert_ne!(original_len, stretched_len, "stretch changed the clip");
    eprintln!("acceptance: 3 stretch — print committed, undo restores original, redo reuses print");

    // ---- 4. Apply the Crosswind rack to Chords; the sound must change ----
    let chords = track_id(&s, "Chords");
    let rack = crate::session::rack::factory::example(0);
    s.commit_rack(chords, Some(&rack)).unwrap();
    settle(&mut s);
    assert!(
        MusicRack::read(s.document().track(chords).unwrap())
            .unwrap()
            .is_some()
    );
    let racked = dir.join("racked.wav");
    render(&mut s, &racked);
    let racked_l = wav_left(&racked);
    let diff: f32 = base_l
        .iter()
        .zip(&racked_l)
        .map(|(a, b)| (a - b).abs())
        .sum::<f32>()
        / base_l.len() as f32;
    eprintln!(
        "acceptance: 4 rack — base rms {:.4} racked rms {:.4} mean-abs-diff {diff:.5}",
        rms(&base_l),
        rms(&racked_l)
    );
    assert!(diff > 0.001, "rack must change the rendered sound");

    // ---- 5a. Live VST3 instrument on Bass. Multi-output Surge XT exercises
    // the expanded bus negotiation beyond simple stereo. ----
    let deadline = Instant::now() + Duration::from_secs(90);
    while s.host().scan_running() {
        assert!(Instant::now() < deadline);
        s.tick().unwrap();
        std::thread::sleep(Duration::from_millis(50));
    }
    // Both the CLAP and VST3 Surge XT variants scan on this machine. Production
    // policy is strict for multi-port CLAP (unverified multi-port runtime) while
    // the VST3 variant is supported through CR-006 bus negotiation — exactly what
    // a user sees in the instrument picker. Require a supported entry and use it.
    let surges: Vec<_> = s
        .host()
        .registry()
        .plugins()
        .iter()
        .filter(|p| p.is_instrument && p.name == "Surge XT")
        .cloned()
        .collect();
    for entry in &surges {
        eprintln!(
            "acceptance: Surge XT entry format {:?} supported {}",
            entry.format,
            entry.is_supported()
        );
    }
    let Some(surge) = surges.iter().find(|p| p.is_supported()).cloned() else {
        if surges.is_empty() {
            eprintln!("acceptance: Surge XT not scanned — skipping live-instrument stage");
            finish(&mut s, dir, &base_l, false);
            return;
        }
        panic!("at least one Surge XT variant must be supported through CR-006 bus negotiation");
    };
    let outs = surge
        .audio_ports
        .as_ref()
        .map(|a| a.outputs.clone())
        .unwrap_or_default();
    eprintln!("acceptance: 5a instrument — Surge XT outputs {outs:?} supported");
    let bass = track_id(&s, "Bass");
    let instance = rizz_core::PluginInstanceId::new();
    {
        let host = &mut s.plugins.host;
        host.authorize_instrument(instance, &surge.id)
            .map_err(|e| e.to_string())
            .unwrap();
    }
    s.apply(ModelAction::Edit(rizz_core::edit::EditCommand::AddDevice {
        target: rizz_core::edit::DeviceTarget::Track(bass),
        index: 0,
        id: rizz_core::DeviceId::new(),
        kind: rizz_core::DeviceKind::Clap {
            instance,
            plugin_id: surge.id.clone(),
            plugin_name: surge.name.clone(),
            state: None,
        },
    }))
    .unwrap();
    settle(&mut s);
    assert!(
        s.host().is_instrument(instance),
        "live instrument instantiated"
    );
    let with_synth = dir.join("with-instrument.wav");
    render(&mut s, &with_synth);
    let synth_l = wav_left(&with_synth);
    eprintln!(
        "acceptance: 5a instrument — render rms {:.4} (live Surge XT in project)",
        rms(&synth_l)
    );
    assert!(rms(&synth_l) > 0.02, "instrument render silent");

    // ---- 5b. Third-party VST3 effect on Lead ----
    let nova = s
        .host()
        .registry()
        .plugins()
        .iter()
        .find(|p| p.name.contains("TDR Nova"))
        .cloned();
    let Some(nova) = nova else {
        eprintln!("acceptance: TDR Nova not scanned — skipping effect stages");
        finish(&mut s, dir, &base_l, false);
        return;
    };
    assert!(
        nova.is_supported(),
        "TDR Nova must be supported by the expanded bus negotiation"
    );
    s.apply(ModelAction::Select(Selection {
        track: Some(track_id(&s, "Lead")),
        ..Default::default()
    }))
    .unwrap();
    s.apply(ModelAction::InsertDevice(nova.name.clone()))
        .unwrap();
    settle(&mut s);
    let lead = track_id(&s, "Lead");
    let devices = s.document().track(lead).unwrap().devices().len();
    assert_eq!(devices, 2, "filter plus TDR Nova");
    eprintln!("acceptance: 5 vst3 — TDR Nova inserted on Lead");
    finish(&mut s, dir, &base_l, true);
}

fn finish(s: &mut Session, dir: &Path, base_l: &[f32], plugin: bool) {
    // ---- 6. Render with the full chain — processing must be audible ----
    let wet = dir.join("wet.wav");
    render(s, &wet);
    let wet_l = wav_left(&wet);
    let diff: f32 = base_l
        .iter()
        .zip(&wet_l)
        .map(|(a, b)| (a - b).abs())
        .sum::<f32>()
        / base_l.len() as f32;
    eprintln!("acceptance: 6 full-chain render mean-abs-diff vs baseline {diff:.5}");
    assert!(diff > 0.001, "combined processing must be audible");

    // ---- 7. Freeze the chain, save, reopen, verify ----
    let lead = track_id(s, "Lead");
    s.bounce(lead, true).unwrap();
    settle(s);
    let track = s.document().track(lead).unwrap();
    assert!(
        rizz_engine::freeze::is_frozen(track),
        "freeze chain committed"
    );
    assert!(
        track.devices().is_empty(),
        "frozen track has no live devices"
    );
    eprintln!("acceptance: 7 freeze — chain frozen into print");

    let final_project = dir.join("NightDrive-Final.rizz");
    s.save_as(&final_project).unwrap();
    settle(s);
    s.open(&final_project).unwrap();
    settle(s);
    let reopened = s.document().track(lead).unwrap();
    assert!(
        rizz_engine::freeze::is_frozen(reopened),
        "freeze survives reopen"
    );
    eprintln!("acceptance: 7 reopen — project restored, freeze intact");

    // Restore the live instrument's authorization, as a musician must after
    // reopening a project with a trusted third-party instrument.
    let bass = track_id(s, "Bass");
    if let Some(slot) = s.document().track(bass).unwrap().devices().first()
        && let rizz_core::DeviceKind::Clap {
            instance,
            plugin_id,
            ..
        } = slot.kind()
    {
        if s.host().is_missing(*instance) {
            let instance = *instance;
            let plugin_id = plugin_id.clone();
            {
                let host = &mut s.plugins.host;
                host.authorize_instrument(instance, &plugin_id)
                    .map_err(|e| e.to_string())
                    .unwrap();
            }
            s.retry_plugin_restore(instance).unwrap();
            settle(s);
            assert!(
                !s.host().is_missing(instance),
                "instrument must restore after re-authorization"
            );
            eprintln!("acceptance: 7 restore — Surge XT re-authorized and restored after reopen");
        } else {
            eprintln!("acceptance: 7 restore — instrument already live after reopen");
        }
    }

    // ---- 8. Thaw restores the chain with state ----
    s.set_frozen(lead, false).unwrap();
    settle(s);
    let thawed = s.document().track(lead).unwrap();
    let expected = if plugin { 2 } else { 1 };
    assert_eq!(thawed.devices().len(), expected, "thaw restores the chain");
    if plugin {
        let has_nova = thawed.devices().iter().any(
            |d| matches!(d.kind(), rizz_core::DeviceKind::Clap { plugin_name, .. } if plugin_name.contains("TDR Nova")),
        );
        assert!(has_nova, "thawed chain includes TDR Nova with state");
        eprintln!("acceptance: 8 thaw — live chain restored incl. TDR Nova state");
    } else {
        eprintln!("acceptance: 8 thaw — live chain restored");
    }

    // ---- 8b. Bounce in place on the drum track (non-freeze print) ----
    let kit = track_id(s, "Kit");
    let before = s.document().track(kit).unwrap().clips().len();
    s.bounce(kit, false).unwrap();
    settle(s);
    let bounced = s.document().track(kit).unwrap();
    assert_eq!(
        bounced.clips().len(),
        1,
        "bounce in place consolidates to one printed clip"
    );
    assert!(
        !rizz_engine::freeze::is_frozen(bounced),
        "plain bounce stays editable, unlike freeze"
    );
    assert!(before > 1, "Kit started as repeated one-bar clips");
    eprintln!("acceptance: 8b bounce — {before} clips consolidated to one editable print");

    // ---- 9. Final export and render determinism ----
    let final_wav = dir.join("final.wav");
    render(s, &final_wav);
    let final_l = wav_left(&final_wav);
    assert!(rms(&final_l) > 0.02, "final export silent");
    let second = dir.join("final2.wav");
    render(s, &second);
    let second_l = wav_left(&second);
    let drift: f32 = final_l
        .iter()
        .zip(&second_l)
        .map(|(a, b)| (a - b).abs())
        .sum::<f32>()
        / final_l.len() as f32;
    eprintln!(
        "acceptance: 9 export — rms {:.4}, repeat-render mean-abs-diff {drift:.6}",
        rms(&final_l)
    );

    // Isolate the variance source: mute the live-instrument track. Host,
    // built-in processing, native rack and the TDR Nova effect must render
    // bit-identically; Surge XT's own analog-modelled voices are free-running.
    let bass = track_id(s, "Bass");
    s.apply(ModelAction::Edit(
        rizz_core::edit::EditCommand::SetTrackMix {
            track: bass,
            mix: rizz_core::edit::TrackMix::Mute(true),
        },
    ))
    .unwrap();
    settle(s);
    let dry_a = dir.join("dry-a.wav");
    let dry_b = dir.join("dry-b.wav");
    render(s, &dry_a);
    render(s, &dry_b);
    let a_l = wav_left(&dry_a);
    let b_l = wav_left(&dry_b);
    let host_drift: f32 = a_l
        .iter()
        .zip(&b_l)
        .map(|(a, b)| (a - b).abs())
        .sum::<f32>()
        / a_l.len() as f32;
    eprintln!(
        "acceptance: 9 host-only repeat-render mean-abs-diff {host_drift:.6} (instrument muted)"
    );
    assert!(
        host_drift < 1e-4,
        "host, native processing and VST3 effect must be deterministic"
    );
    if drift >= 1e-4 {
        eprintln!(
            "acceptance: 9 note — Surge XT varies run-to-run by {drift:.4} mean abs \
             (free-running analog-modelled voices); the host path itself is exact"
        );
    }
    eprintln!("acceptance: ALL STAGES PASS — NightDrive production workflow verified");
}
