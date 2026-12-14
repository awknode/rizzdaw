//! Real CLI checks for style-pack resolution, measured findings, clean output
//! and supported repair snippets.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use rizz_core::{
    Clip, ClipId, Document, MediaId, MediaRef, ProjectId, ProjectMeta, Rgb, TempoBpm, Ticks, Track,
    TrackId,
};
use rizz_persist::{Extensions, NoCodec, encode_rizz};
use serde_json::{Value, json};

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("rizz-critique-{}", ProjectId::new()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .args(args)
        .output()
        .unwrap()
}

fn success(args: &[&str]) -> Value {
    let out = cli(args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout.iter().filter(|&&b| b == b'\n').count(), 1);
    serde_json::from_slice(&out.stdout).unwrap()
}

fn new_song(root: &Path) -> PathBuf {
    let dir = root.join("Song");
    let out = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .arg("new-song")
        .arg(&dir)
        .args(["--bars", "1", "--bpm", "120"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    dir.join("Song.rizz")
}

fn project_with_wave(
    root: &Path,
    name: &str,
    bpm: f64,
    bars: u32,
    signal: &dyn Fn(f64) -> f64,
) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    let rate = 48_000_u32;
    let beat = 60.0 / bpm;
    let frames = (f64::from(bars) * 4.0 * beat * f64::from(rate)).round() as u32;
    let wav = dir.join(format!("{name}.wav"));
    let mut writer = hound::WavWriter::create(
        &wav,
        hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..frames {
        let sample = signal(f64::from(i) / f64::from(rate)).clamp(-1.0, 1.0);
        let value = (sample * 32767.0).round() as i16;
        writer.write_sample(value).unwrap();
        writer.write_sample(value).unwrap();
    }
    writer.finalize().unwrap();
    let hash = rizz_media::to_hex(&rizz_media::hash_file(&wav).unwrap());
    let media_id = MediaId::new();
    let media = MediaRef::new(
        media_id,
        wav.to_string_lossy(),
        hash,
        2,
        rate,
        u64::from(frames),
    )
    .unwrap()
    .with_path_relative(Some(format!("{name}.wav")));
    let clip = Clip::new(
        ClipId::new(),
        media_id,
        Ticks::ZERO,
        Ticks(i64::from(bars) * 3840),
    )
    .unwrap()
    .with_name("Print");
    let track =
        Track::new(TrackId::new(), "Bass", Rgb::new(200, 120, 80)).with_clip(Arc::new(clip));
    let meta = ProjectMeta::new(
        ProjectId::new(),
        name,
        "2026-01-01T00:00:00Z",
        env!("CARGO_PKG_VERSION"),
    );
    let doc = Document::new(meta)
        .with_tempo(TempoBpm::new(bpm).unwrap())
        .with_sample_rate_hint(rate)
        .with_tracks(vec![Arc::new(track)])
        .with_media(Arc::new(media));
    let path = dir.join(format!("{name}.rizz"));
    fs::write(
        &path,
        encode_rizz(&doc, &Extensions::default(), &NoCodec).unwrap(),
    )
    .unwrap();
    path
}

fn pulse_project(root: &Path) -> PathBuf {
    project_with_wave(root, "Pulse", 120.0, 4, &|t| {
        let beat = 60.0 / 120.0;
        let age = t % beat;
        let kick = if age < 0.05 {
            0.45 * (2.0 * std::f64::consts::PI * 62.0 * age).sin()
                * (std::f64::consts::PI * age / 0.05).sin().powi(2)
        } else {
            0.0
        };
        let duck = if age < 0.15 {
            10.0_f64.powf(-12.0 / 20.0)
        } else {
            1.0
        };
        let bass = 0.18 * (2.0 * std::f64::consts::PI * 300.0 * t).sin() * duck;
        kick + bass
    })
}

fn steady_project(root: &Path) -> PathBuf {
    project_with_wave(root, "Steady", 120.0, 4, &|t| {
        0.2 * (2.0 * std::f64::consts::PI * 300.0 * t).sin()
    })
}

fn write_pack(dir: &Path, targets: Value, tags: Value) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let pack = json!({
        "version": 1,
        "meta": {
            "name": "Critique Probe",
            "description": "Synthetic critique fixture",
            "bpm": {"min": 100.0, "default": 120.0, "max": 140.0},
            "feel": "straight",
            "keys": ["C"],
            "tags": tags
        },
        "tracks": [{
            "role": "bass",
            "source": {"compose": {"style": "bass", "tone": "Hollow", "root": 38, "scale": "minor", "progression": [1]}},
            "chain": [],
            "mix": {"gain_db": -6.0, "pan": 0.0}
        }],
        "sections": [{"name": "Loop", "bars": 4, "energy": 0.8, "active": ["bass"], "variations": [0]}],
        "mix": {
            "buses": [], "sends": [], "ducks": [], "master": [],
            "targets": targets
        },
        "agent": []
    });
    fs::write(dir.join("style.json"), serde_json::to_vec(&pack).unwrap()).unwrap();
    dir.to_path_buf()
}

fn broad_targets() -> Value {
    json!({
        "integrated_lufs": [-70.0, 0.0],
        "true_peak_estimate_dbtp": 0.0,
        "sub_mono_below_hz": 100.0,
        "tilt_db_per_octave": [-24.0, 24.0],
        "sidechain_dip_db": [0.0, 24.0]
    })
}

fn finding<'a>(report: &'a Value, id: &str) -> &'a Value {
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == id)
        .unwrap_or_else(|| panic!("missing finding {id}: {report}"))
}

fn assert_supported_fixes(report: &Value) {
    const OPS: &[&str] = &[
        "mix",
        "bus",
        "route",
        "automate",
        "tempo",
        "master",
        "loop",
        "clip",
        "trim",
        "crossfade",
        "uncrossfade",
        "insert",
        "device",
        "compose",
        "notes",
        "audio",
        "rack",
        "tone",
    ];
    for item in report["findings"].as_array().unwrap() {
        for key in ["id", "severity", "measured", "target", "where", "fix"] {
            assert!(item.get(key).is_some(), "missing {key}: {item}");
        }
        let severity = item["severity"].as_str().unwrap();
        assert!(matches!(severity, "missing" | "high" | "low" | "ok"));
        if let Some(fix) = item["fix"].as_object() {
            assert_eq!(fix["version"], 1);
            let actions = fix["actions"].as_array().unwrap();
            assert!(!actions.is_empty());
            for action in actions {
                let op = action["op"].as_str().unwrap();
                assert!(OPS.contains(&op), "unsupported recipe op {op}");
            }
        }
    }
}

#[test]
fn critique_cli_accepts_slug_and_explicit_path_and_refuses_unsafe_or_unavailable() {
    let temp = Temp::new();
    let project = new_song(&temp.0);
    let project_text = project.to_str().unwrap();

    let by_slug = success(&["critique", project_text, "--style", "minimal"]);
    assert_eq!(by_slug["version"], 1);
    assert_eq!(by_slug["style"], "Glass Orchard");
    assert_supported_fixes(&by_slug);
    assert_eq!(by_slug["range"], json!({"first_bar": 1, "last_bar": 1}));

    let explicit = fs::canonicalize(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/styles/minimal"),
    )
    .unwrap();
    let by_path = success(&[
        "critique",
        project_text,
        "--style",
        explicit.to_str().unwrap(),
        "--range",
        "1:1",
    ]);
    assert_eq!(by_path["style"], "Glass Orchard");
    let direct = explicit.join("style.json");
    let by_file = success(&[
        "critique",
        project_text,
        "--style",
        direct.to_str().unwrap(),
    ]);
    assert_eq!(by_file["style"], "Glass Orchard");

    for (style, detail) in [
        ("../minimal", "unsafe"),
        ("minimal/../../minimal", "unsafe"),
        ("dubstep", "unavailable"),
        ("bad name", "unsafe"),
    ] {
        let out = cli(&["critique", project_text, "--style", style]);
        assert!(!out.status.success(), "{style}: {out:?}");
        assert!(out.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(detail), "{style}: {stderr}");
    }

    for args in [
        vec!["critique", project_text],
        vec!["critique", project_text, "--style"],
        vec![
            "critique",
            project_text,
            "--style",
            "minimal",
            "--style",
            "minimal",
        ],
        vec![
            "critique",
            project_text,
            "--style",
            "minimal",
            "--unknown",
            "x",
        ],
        vec![
            "critique",
            project_text,
            "--style",
            "minimal",
            "--range",
            "2:1",
        ],
    ] {
        let out = cli(&args);
        assert!(!out.status.success(), "{args:?}");
        assert!(out.stdout.is_empty());
    }

    // The pack loader rejects duplicate JSON members before rendering.
    let duplicate = temp.0.join("duplicate");
    fs::create_dir(&duplicate).unwrap();
    fs::write(
        duplicate.join("style.json"),
        br#"{"version":1,"version":1,"meta":{},"tracks":[],"sections":[],"mix":{},"agent":[]}"#,
    )
    .unwrap();
    let out = cli(&[
        "critique",
        project_text,
        "--style",
        duplicate.to_str().unwrap(),
    ]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("duplicate"));
}

#[test]
fn critique_cli_uses_listen_measurements_and_emits_plan_ready_fixes() {
    let temp = Temp::new();
    let project = pulse_project(&temp.0);
    let project_text = project.to_str().unwrap();
    let listen = success(&["listen", project_text]);
    let summary = &listen["summary"];

    let pack = write_pack(
        &temp.0.join("strict"),
        json!({
            "integrated_lufs": [-1.0, 0.0],
            "true_peak_estimate_dbtp": -24.0,
            "sub_mono_below_hz": 100.0,
            "tilt_db_per_octave": [-24.0, 24.0],
            "sidechain_dip_db": [0.0, 24.0]
        }),
        json!(["probe"]),
    );
    let report = success(&[
        "critique",
        project_text,
        "--style",
        pack.to_str().unwrap(),
        "--range",
        "1:4",
    ]);
    assert_supported_fixes(&report);
    assert_eq!(report["range"], json!({"first_bar": 1, "last_bar": 4}));

    for (id, key) in [
        ("integrated_lufs", "integrated_lufs"),
        ("true_peak_estimate_dbtp", "true_peak_estimate_dbtp"),
        ("sub_mono", "sub_correlation_ratio"),
        ("tilt_db_per_octave", "tilt_db_per_octave"),
        ("sidechain_dip_db", "sidechain_dip_db"),
        ("clipped_samples", "clipped_samples"),
    ] {
        assert_eq!(
            finding(&report, id)["measured"],
            summary[key],
            "{id} must equal listen summary.{key}"
        );
    }
    assert_eq!(finding(&report, "integrated_lufs")["severity"], "low");
    assert_ne!(finding(&report, "sidechain_dip_db")["severity"], "missing");
    assert_eq!(finding(&report, "clipped_samples")["severity"], "ok");
    assert_eq!(finding(&report, "tempo_bpm")["severity"], "ok");
    assert_eq!(finding(&report, "section_activity.1")["severity"], "ok");
    assert_eq!(
        finding(&report, "integrated_lufs")["fix"]["actions"][0]["op"],
        "insert"
    );

    // A clean project under matching targets has no missing or high findings.
    let clean_pack = write_pack(&temp.0.join("clean"), broad_targets(), json!(["probe"]));
    let clean = success(&[
        "critique",
        project_text,
        "--style",
        clean_pack.to_str().unwrap(),
    ]);
    assert_supported_fixes(&clean);
    assert!(!finding(&clean, "sidechain_dip_db")["measured"].is_null());
    for item in clean["findings"].as_array().unwrap() {
        let severity = item["severity"].as_str().unwrap();
        assert!(
            severity != "missing" && severity != "high",
            "unexpected clean finding {item}"
        );
    }

    // The returned gain snippet is a valid plan input for the real planner.
    let fix = &finding(&report, "integrated_lufs")["fix"];
    let recipe = temp.0.join("fix.json");
    fs::write(&recipe, serde_json::to_vec(fix).unwrap()).unwrap();
    let out = cli(&["plan", project_text, recipe.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "plan rejected fix {fix}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn critique_cli_notes_reserved_wobble_on_an_unmodulated_project() {
    let temp = Temp::new();
    let project = steady_project(&temp.0);
    let project_text = project.to_str().unwrap();
    let pack = write_pack(
        &temp.0.join("wobble"),
        broad_targets(),
        json!(["wobble", "probe"]),
    );
    let report = success(&[
        "critique",
        project_text,
        "--style",
        pack.to_str().unwrap(),
        "--range",
        "2:2",
    ]);
    assert_supported_fixes(&report);
    assert_eq!(report["range"], json!({"first_bar": 2, "last_bar": 2}));
    let wobble = finding(&report, "wobble");
    assert_eq!(wobble["severity"], "missing");
    assert!(wobble["fix"].is_null());
    let note = wobble["note"].as_str().unwrap();
    assert!(note.contains("reserved action 'wobble'"), "{note}");
    for item in report["findings"].as_array().unwrap() {
        if let Some(actions) = item["fix"]["actions"].as_array() {
            assert!(actions.iter().all(|action| action["op"] != "wobble"));
        }
    }
    assert_eq!(finding(&report, "section_activity.1")["severity"], "ok");
}
