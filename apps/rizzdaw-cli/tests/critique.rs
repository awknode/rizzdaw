//! Real CLI checks for style-pack resolution, measured findings, clean output,
//! complete golden output and plan-validated repair snippets.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use rizz_core::{
    Clip, ClipId, ConstantTempoMap, Db, Document, MediaId, MediaRef, ProjectId, ProjectMeta, Rgb,
    TempoBpm, Ticks, TimeMap, Track, TrackId, time::TICKS_PER_BAR,
};
use rizz_persist::{Extensions, NoCodec, encode_rizz};
use serde_json::{Value, json};

const BASS_ID: &str = "00000000-0000-4000-8000-000000000002";
const KICK_ID: &str = "00000000-0000-4000-8000-000000000004";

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

struct TrackSpec(&'static str, &'static str, f32);

fn project_with_wave(
    root: &Path,
    name: &str,
    bpm: f64,
    bars: u32,
    signal: &dyn Fn(f64) -> (f64, f64),
    tracks: &[TrackSpec],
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
        let (left, right) = signal(f64::from(i) / f64::from(rate));
        writer
            .write_sample((left.clamp(-1.0, 1.0) * 32767.0).round() as i16)
            .unwrap();
        writer
            .write_sample((right.clamp(-1.0, 1.0) * 32767.0).round() as i16)
            .unwrap();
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
    let mut built_tracks = Vec::new();
    for TrackSpec(track_name, track_id, volume_db) in tracks {
        let clip = Clip::new(
            ClipId::new(),
            media_id,
            Ticks::ZERO,
            Ticks(i64::from(bars) * 3840),
        )
        .unwrap()
        .with_name("Print");
        let track = Track::new(
            track_id.parse::<TrackId>().unwrap(),
            *track_name,
            Rgb::new(200, 120, 80),
        )
        .with_volume_db(Db::new(*volume_db).unwrap())
        .unwrap()
        .with_clip(Arc::new(clip));
        built_tracks.push(Arc::new(track));
    }
    let meta = ProjectMeta::new(
        ProjectId::new(),
        name,
        "2026-01-01T00:00:00Z",
        env!("CARGO_PKG_VERSION"),
    );
    let doc = Document::new(meta)
        .with_tempo(TempoBpm::new(bpm).unwrap())
        .with_sample_rate_hint(rate)
        .with_tracks(built_tracks)
        .with_media(Arc::new(media));
    let path = dir.join(format!("{name}.rizz"));
    fs::write(
        &path,
        encode_rizz(&doc, &Extensions::default(), &NoCodec).unwrap(),
    )
    .unwrap();
    path
}

fn pulse_base(t: f64) -> f64 {
    let beat = 60.0 / 120.0;
    let age = t % beat;
    let kick = if age < 0.05 {
        0.35 * (2.0 * std::f64::consts::PI * 62.0 * age).sin()
            * (std::f64::consts::PI * age / 0.05).sin().powi(2)
    } else {
        0.0
    };
    let duck = if age < 0.15 {
        10.0_f64.powf(-12.0 / 20.0)
    } else {
        1.0
    };
    let bass = 0.14 * (2.0 * std::f64::consts::PI * 300.0 * t).sin() * duck;
    kick + bass
}

fn pulse_project(root: &Path) -> PathBuf {
    project_with_wave(
        root,
        "Pulse",
        120.0,
        4,
        &|t| {
            let value = pulse_base(t);
            (value, value)
        },
        &[TrackSpec("Bass", BASS_ID, 0.0)],
    )
}

fn golden_project(root: &Path) -> PathBuf {
    project_with_wave(
        root,
        "Golden",
        120.0,
        4,
        &|t| {
            let base = pulse_base(t);
            let side = 0.25 * (2.0 * std::f64::consts::PI * 70.0 * t).sin();
            (base + side, base - side)
        },
        &[
            TrackSpec("Bass", BASS_ID, 0.0),
            TrackSpec("Kick", KICK_ID, -12.0),
        ],
    )
}

fn steady_project(root: &Path) -> PathBuf {
    project_with_wave(
        root,
        "Steady",
        120.0,
        4,
        &|t| {
            let value = 0.2 * (2.0 * std::f64::consts::PI * 300.0 * t).sin();
            (value, value)
        },
        &[TrackSpec("Bass", BASS_ID, 0.0)],
    )
}

#[allow(clippy::too_many_arguments)]
fn write_pack_custom(
    dir: &Path,
    roles: &[&str],
    targets: Value,
    tags: Value,
    feel: &str,
    ducks: Value,
    sections: Value,
    agent: Value,
) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let tracks: Vec<Value> = roles
        .iter()
        .map(|role| {
            json!({
                "role": role,
                "source": {"compose": {"style": "bass", "tone": "Hollow", "root": 38, "scale": "minor", "progression": [1]}},
                "chain": [],
                "mix": {"gain_db": -6.0, "pan": 0.0}
            })
        })
        .collect();
    let pack = json!({
        "version": 1,
        "meta": {
            "name": "Critique Probe",
            "description": "Synthetic critique fixture",
            "bpm": {"min": 100.0, "default": 120.0, "max": 140.0},
            "feel": feel,
            "keys": ["C"],
            "tags": tags
        },
        "tracks": tracks,
        "sections": sections,
        "mix": {
            "buses": [], "sends": [], "ducks": ducks, "master": [],
            "targets": targets
        },
        "agent": agent
    });
    fs::write(dir.join("style.json"), serde_json::to_vec(&pack).unwrap()).unwrap();
    dir.to_path_buf()
}

fn write_pack(dir: &Path, targets: Value, tags: Value) -> PathBuf {
    write_pack_custom(
        dir,
        &["bass"],
        targets,
        tags,
        "straight",
        json!([]),
        json!([{"name": "Loop", "bars": 4, "energy": 0.8, "active": ["bass"], "variations": [0]}]),
        json!([]),
    )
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

fn assert_fixes_plan(project: &Path, report: &Value, temp: &Temp) {
    let mut count = 0;
    for item in report["findings"].as_array().unwrap() {
        for key in ["id", "severity", "measured", "target", "where", "fix"] {
            assert!(item.get(key).is_some(), "missing {key}: {item}");
        }
        let severity = item["severity"].as_str().unwrap();
        assert!(matches!(severity, "missing" | "high" | "low" | "ok"));
        let fix = &item["fix"];
        if fix.is_null() {
            continue;
        }
        assert_eq!(fix["version"], 1);
        assert!(
            fix["actions"]
                .as_array()
                .is_some_and(|actions| !actions.is_empty())
        );
        let path = temp
            .0
            .join(format!("fix-{}-{count}.json", item["id"].as_str().unwrap()));
        fs::write(&path, serde_json::to_vec(fix).unwrap()).unwrap();
        let out = cli(&["plan", project.to_str().unwrap(), path.to_str().unwrap()]);
        assert!(
            out.status.success(),
            "plan rejected fix for {}: {}\n{fix}",
            item["id"],
            String::from_utf8_lossy(&out.stderr)
        );
        count += 1;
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
    assert_eq!(by_slug["range"], json!({"first_bar": 1, "last_bar": 1}));
    assert_fixes_plan(&project, &by_slug, &temp);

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
    let pressure = success(&["critique", project_text, "--style", "dubstep"]);
    assert_eq!(pressure["style"], "Pressure Lock");

    for (style, detail) in [
        ("../minimal", "unsafe"),
        ("minimal/../../minimal", "unsafe"),
        ("missing-fixture", "unavailable"),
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

#[cfg(unix)]
#[test]
fn critique_cli_refuses_symlink_components_in_style_paths() {
    let temp = Temp::new();
    let project = new_song(&temp.0);
    let project_text = project.to_str().unwrap();
    let real = write_pack(&temp.0.join("real"), broad_targets(), json!(["probe"]));
    let linked = temp.0.join("linked-pack");
    std::os::unix::fs::symlink(&real, &linked).unwrap();
    let out = cli(&[
        "critique",
        project_text,
        "--style",
        linked.to_str().unwrap(),
    ]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("symlink"), "{stderr}");

    let file_link = temp.0.join("file-link");
    fs::create_dir(&file_link).unwrap();
    std::os::unix::fs::symlink(real.join("style.json"), file_link.join("style.json")).unwrap();
    let out = cli(&[
        "critique",
        project_text,
        "--style",
        file_link.to_str().unwrap(),
    ]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("symlink"));
}

#[test]
fn critique_cli_uses_listen_measurements_and_resolves_section_roles() {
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
    assert_fixes_plan(&project, &report, &temp);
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
    let section = finding(&report, "section_activity.1");
    assert_eq!(section["severity"], "ok");
    assert_eq!(section["measured"]["roles"]["bass"]["track"], "Bass");
    assert_eq!(section["target"]["energy"], 0.8);
    assert_eq!(
        finding(&report, "integrated_lufs")["fix"]["actions"][0]["op"],
        "insert"
    );

    let clean_pack = write_pack(&temp.0.join("clean"), broad_targets(), json!(["probe"]));
    let clean = success(&[
        "critique",
        project_text,
        "--style",
        clean_pack.to_str().unwrap(),
    ]);
    assert_fixes_plan(&project, &clean, &temp);
    assert!(!finding(&clean, "sidechain_dip_db")["measured"].is_null());
    for item in clean["findings"].as_array().unwrap() {
        let severity = item["severity"].as_str().unwrap();
        assert!(
            severity != "missing" && severity != "high",
            "unexpected clean finding {item}"
        );
    }

    // The minimal pack's first section activates "lead", which this project lacks.
    let minimal = success(&["critique", project_text, "--style", "minimal"]);
    let call = finding(&minimal, "section_activity.1");
    assert_eq!(call["severity"], "missing");
    assert!(call["measured"]["roles"]["lead"]["track"].is_null());
    assert!(
        call["note"]
            .as_str()
            .unwrap()
            .contains("no project track matches style role \"lead\"")
    );
    assert_fixes_plan(&project, &minimal, &temp);
}

fn round2(value: f64) -> f64 {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded == 0.0 { 0.0 } else { rounded }
}

fn bar_peak_dbfs(report: &Value, bars: &[i64]) -> Option<f64> {
    let rate = report["sample_rate_hz"].as_u64()? as u32;
    let bpm = report["grid_bpm"].as_f64()?;
    let grid = ConstantTempoMap::new(TempoBpm::new(bpm).ok()?, rate).ok()?;
    let first = *bars.iter().min()?;
    let last = *bars.iter().max()?;
    let start = grid
        .ticks_to_samples(Ticks((first - 1) * TICKS_PER_BAR))
        .get()
        .max(0) as u64;
    let end = grid
        .ticks_to_samples(Ticks(last * TICKS_PER_BAR))
        .get()
        .max(0) as u64;
    let mut peak: Option<f64> = None;
    for frame in report["frames"].as_array()? {
        let at = frame["at_sample"].as_u64()?;
        if at >= start && at < end {
            for key in [
                "sub_dbfs",
                "low_mid_dbfs",
                "mid_dbfs",
                "presence_dbfs",
                "air_dbfs",
                "wobble_dbfs",
                "journey_dbfs",
            ] {
                if let Some(value) = frame.get(key).and_then(Value::as_f64) {
                    peak = Some(peak.map_or(value, |p| p.max(value)));
                }
            }
        }
    }
    peak.map(round2)
}

#[test]
fn critique_cli_real_fixture_matches_complete_golden_and_plans_all_fixes() {
    let temp = Temp::new();
    let project = golden_project(&temp.0);
    let revision = blake3::hash(&fs::read(&project).unwrap()).to_string();
    let project_text = project.to_str().unwrap();
    let master = success(&["listen", project_text]);
    let bass = success(&["listen", project_text, "--track", "Bass"]);
    let kick = success(&["listen", project_text, "--track", "Kick"]);
    let summary = &master["summary"];

    let pack = write_pack_custom(
        &temp.0.join("golden"),
        &["bass", "kick"],
        json!({
            "integrated_lufs": [-1.0, 0.0],
            "true_peak_estimate_dbtp": -24.0,
            "sub_mono_below_hz": 80.0,
            "tilt_db_per_octave": [10.0, 12.0],
            "sidechain_dip_db": [20.0, 24.0]
        }),
        json!(["probe"]),
        "straight",
        json!([{"track": "bass", "duck_from": "kick", "duck_db": 19}]),
        json!([{"name": "Loop", "bars": 4, "energy": 0.75, "active": ["bass", "kick"], "variations": [0]}]),
        json!([]),
    );
    let report = success(&["critique", project_text, "--style", pack.to_str().unwrap()]);

    let lufs = summary["integrated_lufs"].as_f64().unwrap();
    let true_peak = summary["true_peak_estimate_dbtp"].as_f64().unwrap();
    let correlation = summary["sub_correlation_ratio"].as_f64().unwrap();
    let tilt = summary["tilt_db_per_octave"].as_f64().unwrap();
    let dip = summary["sidechain_dip_db"].as_f64().unwrap();
    assert!(lufs < -1.0, "lufs={lufs}");
    assert!(true_peak > -24.0, "true_peak={true_peak}");
    assert!(correlation < 0.95, "correlation={correlation}");
    assert!(tilt < 10.0, "tilt={tilt}");
    assert!(dip < 20.0, "dip={dip}");

    let gain_db = round2((-1.0 - lufs).clamp(-60.0, 24.0));
    let tilt_delta = round2((10.0 - tilt).clamp(-6.0, 6.0));
    let duck_db = round2((19.0 + (20.0 - dip).max(1.0)).clamp(20.0, 24.0));
    let bass_peak = bar_peak_dbfs(&bass, &[1, 2, 3, 4]).unwrap();
    let kick_peak = bar_peak_dbfs(&kick, &[1, 2, 3, 4]).unwrap();
    assert!(bass_peak > -100.0 && kick_peak > -100.0);
    let clipped = summary["clipped_samples"].clone();

    let expected = json!({
        "version": 1,
        "revision": revision,
        "style": "Critique Probe",
        "range": {"first_bar": 1, "last_bar": 4},
        "findings": [
            {
                "id": "integrated_lufs",
                "severity": "low",
                "measured": lufs,
                "target": [-1.0, 0.0],
                "where": "master",
                "fix": {"version": 1, "actions": [{
                    "op": "insert", "track": null, "type": "builtin.gain_pan",
                    "params": {"gain_db": gain_db}
                }]}
            },
            {
                "id": "true_peak_estimate_dbtp",
                "severity": "high",
                "measured": true_peak,
                "target": -24.0,
                "where": "master",
                "fix": {"version": 1, "actions": [{
                    "op": "insert", "track": null, "type": "builtin.limiter",
                    "params": {"ceiling_db": -24.0}
                }]}
            },
            {
                "id": "sub_mono",
                "severity": "low",
                "measured": correlation,
                "target": {"below_hz": 80.0, "min_correlation": 0.95},
                "where": "master sub band (20-120 Hz)",
                "fix": {"version": 1, "actions": [{
                    "op": "insert", "track": null, "type": "builtin.imager",
                    "params": {"mono_bass_hz": 80.0}
                }]},
                "note": "approximated with listen's fixed 20-120 Hz sub correlation band; exact crossovers below 120 Hz are unavailable"
            },
            {
                "id": "tilt_db_per_octave",
                "severity": "low",
                "measured": tilt,
                "target": [10.0, 12.0],
                "where": "master",
                "fix": {"version": 1, "actions": [{
                    "op": "insert", "track": null, "type": "builtin.equalizer",
                    "params": {"band8_gain_db": tilt_delta}
                }]}
            },
            {
                "id": "sidechain_dip_db",
                "severity": "low",
                "measured": dip,
                "target": [20.0, 24.0],
                "where": "master sidechain dips",
                "fix": {"version": 1, "actions": [{
                    "op": "route", "track": BASS_ID, "duck_from": KICK_ID,
                    "duck_db": duck_db
                }]}
            },
            {
                "id": "clipped_samples",
                "severity": "ok",
                "measured": clipped,
                "target": 0,
                "where": "master",
                "fix": null
            },
            {
                "id": "tempo_bpm",
                "severity": "ok",
                "measured": 120.0,
                "target": [100.0, 140.0],
                "where": "grid",
                "fix": null
            },
            {
                "id": "section_activity.1",
                "severity": "ok",
                "measured": {"roles": {
                    "bass": {"track": "Bass", "peak_dbfs": bass_peak, "severity": "ok"},
                    "kick": {"track": "Kick", "peak_dbfs": kick_peak, "severity": "ok"}
                }},
                "target": {
                    "min_dbfs": -100.0, "section": "Loop",
                    "active": ["bass", "kick"], "energy": 0.75
                },
                "where": "section Loop (bars 1-4)",
                "fix": null
            }
        ]
    });
    assert_eq!(report, expected, "real fixture golden mismatch");
    assert_fixes_plan(&project, &report, &temp);
}

#[test]
fn critique_cli_advises_manual_wobble_and_skips_ranges_without_bass() {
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
    assert_fixes_plan(&project, &report, &temp);
    assert_eq!(report["range"], json!({"first_bar": 2, "last_bar": 2}));
    let wobble = finding(&report, "wobble");
    assert_eq!(wobble["severity"], "missing");
    assert_eq!(wobble["where"], "Bass");
    assert_eq!(wobble["measured"]["bars_checked"], 1);
    assert_eq!(wobble["measured"]["bars_with_modulation"], 0);
    assert!(wobble["fix"].is_null());
    let note = wobble["note"].as_str().unwrap();
    assert!(
        note.contains("'wobble'") && note.contains("adds a source"),
        "{note}"
    );
    for item in report["findings"].as_array().unwrap() {
        if let Some(actions) = item["fix"]["actions"].as_array() {
            assert!(actions.iter().all(|action| action["op"] != "wobble"));
        }
    }

    // The minimal pack only activates "bass" in bars 3-4; range 1:1 must not
    // report a missing wobble expectation.
    let mut minimal: Value =
        serde_json::from_str(include_str!("../../../examples/styles/minimal/style.json")).unwrap();
    minimal["meta"]["tags"] = json!(["wobble", "study"]);
    let dir = temp.0.join("minimal-wobble");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("style.json"),
        serde_json::to_vec(&minimal).unwrap(),
    )
    .unwrap();
    let report = success(&[
        "critique",
        project_text,
        "--style",
        dir.to_str().unwrap(),
        "--range",
        "1:1",
    ]);
    assert_eq!(report["range"], json!({"first_bar": 1, "last_bar": 1}));
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["id"] != "wobble")
    );
    let section = finding(&report, "section_activity.1");
    assert_eq!(section["severity"], "missing");
    assert!(section["measured"]["roles"]["lead"]["track"].is_null());
}
