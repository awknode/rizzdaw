//! End-to-end tests of the real `rizzdaw-cli` executable (T-24, R-ENG-06,
//! R-PLUG-01). Fixture projects are written through `rizz-persist` and media
//! through `rizz-fixtures`; nothing tests a private reimplementation.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use rizz_core::document::{Blake3Hex, MediaRef, ProjectMeta, Rgb};
use rizz_core::{
    BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, DeviceSlot, Document, MediaId,
    ParamValues, ProjectId, Ticks, Track, TrackId,
};
use rizz_persist::{Extensions, ParamCodec, SaveOptions, save_atomic};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "rizzdaw-cli-test-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

struct TestParamCodec;

impl ParamCodec for TestParamCodec {
    fn choices(&self, device_type: &str, key: &str) -> Option<&'static [&'static str]> {
        let kind = BuiltinKind::from_type_str(device_type)?;
        let desc = rizz_dsp::builtin_params(kind)
            .iter()
            .find(|desc| desc.key == key)?;
        desc.is_discrete().then_some(desc.choices)
    }
}

fn cli(args: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .args(args)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn write_media(
    dir: &Path,
    name: &str,
    samples: Vec<f32>,
    rate: u32,
) -> (MediaRef, MediaId, PathBuf) {
    let path = dir.join(name);
    let frames = samples.len() as u64;
    rizz_fixtures::write_wav(&path, &[samples], rate, rizz_fixtures::WavFormat::Float32).unwrap();
    let id = MediaId::new();
    let hash = rizz_media::to_hex(&rizz_media::hash_file(&path).unwrap());
    let media = MediaRef::new(
        id,
        path.to_string_lossy().into_owned(),
        hash,
        1,
        rate,
        frames,
    )
    .unwrap();
    (media, id, path)
}

fn save_project(dir: &Path, name: &str, doc: &Document) -> PathBuf {
    let path = dir.join(name);
    save_atomic(
        &path,
        doc,
        &Extensions::default(),
        &TestParamCodec,
        &SaveOptions::default(),
    )
    .unwrap();
    path
}

fn project_with_clip(
    title: &str,
    media: MediaRef,
    _media_id: MediaId,
    clip: Clip,
    devices: Vec<DeviceSlot>,
) -> Document {
    let track = Track::new(TrackId::new(), "fixture track", Rgb::new(0x33, 0x99, 0xCC))
        .with_clip(Arc::new(clip))
        .with_devices(devices.into_iter().map(Arc::new).collect());
    Document::new(ProjectMeta::new(
        ProjectId::new(),
        title,
        "2026-01-01T00:00:00Z",
        "0.1.0",
    ))
    .with_media(Arc::new(media))
    .with_track(Arc::new(track))
}

fn loud_fixture_signal(rate: u32, frames: usize) -> Vec<f32> {
    let mut signal = rizz_fixtures::sine(5_000.0, 0.8, rate, frames);
    signal[0] = 1.0;
    signal
}

fn dsp_project(dir: &Path) -> PathBuf {
    let rate = 48_000;
    let frames = 48_000;
    let (media, media_id, _) = write_media(
        dir,
        "dsp-media.wav",
        loud_fixture_signal(rate, frames),
        rate,
    );
    let clip = Clip::new(ClipId::new(), media_id, Ticks(960), Ticks(1920)).unwrap();
    let filter = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Filter))
        .with_params(
            ParamValues::new()
                .with("mode", 0.0)
                .with("freq_hz", 4_000.0)
                .with("q", 0.9),
        );
    let compressor = DeviceSlot::new(
        DeviceId::new(),
        DeviceKind::Builtin(BuiltinKind::Compressor),
    )
    .with_params(
        ParamValues::new()
            .with("threshold_db", -24.0)
            .with("ratio", 6.0)
            .with("attack_ms", 2.0)
            .with("release_ms", 80.0),
    );
    let doc = project_with_clip(
        "DSP fixture",
        media,
        media_id,
        clip,
        vec![filter, compressor],
    );
    save_project(dir, "dsp-fixture.rizz", &doc)
}

fn read_float_wav(path: &Path) -> (hound::WavSpec, Vec<f32>, Vec<f32>) {
    let mut reader = hound::WavReader::open(path).unwrap();
    let spec = reader.spec();
    let interleaved: Vec<f32> = reader.samples::<f32>().map(Result::unwrap).collect();
    let mut left = Vec::with_capacity(interleaved.len() / 2);
    let mut right = Vec::with_capacity(interleaved.len() / 2);
    for frame in interleaved.as_chunks::<2>().0 {
        left.push(frame[0]);
        right.push(frame[1]);
    }
    (spec, left, right)
}

fn render(project: &Path, out: &Path, block: usize, extra: &[&str]) -> Output {
    let block_text = block.to_string();
    let mut args = vec![
        OsStr::new("render"),
        project.as_os_str(),
        out.as_os_str(),
        OsStr::new("--block"),
        OsStr::new(&block_text),
        OsStr::new("--rate"),
        OsStr::new("48000"),
        OsStr::new("--range"),
        OsStr::new("1"),
    ];
    for flag in extra {
        args.push(OsStr::new(flag));
    }
    cli(&args)
}

fn assert_success(output: &Output) {
    assert_eq!(
        output.status.code(),
        Some(0),
        "command failed\nstdout:\n{}\nstderr:\n{}",
        stdout(output),
        stderr(output)
    );
}

#[test]
fn validate_and_info_commands() {
    let temp = TempDir::new("validate-info");
    let project = dsp_project(&temp.path);

    let valid = cli(&[OsStr::new("validate"), project.as_os_str()]);
    assert_success(&valid);
    assert_eq!(stdout(&valid).trim(), "valid");

    let invalid = temp.path.join("invalid.rizz");
    std::fs::write(&invalid, b"this is not a project").unwrap();
    let bad = cli(&[OsStr::new("validate"), invalid.as_os_str()]);
    assert_eq!(bad.status.code(), Some(2));
    assert!(
        stderr(&bad).contains("invalid project"),
        "unexpected stderr: {}",
        stderr(&bad)
    );

    let info = cli(&[OsStr::new("info"), project.as_os_str()]);
    assert_success(&info);
    let summary: serde_json::Value = serde_json::from_str(&stdout(&info)).unwrap();
    assert_eq!(summary["title"], "DSP fixture");
    assert_eq!(summary["tempo_bpm"], 120.0);
    assert_eq!(summary["track_count"], 1);
    assert_eq!(summary["clip_count"], 1);
    assert_eq!(summary["device_count"], 2);
    assert_eq!(summary["media_count"], 1);
    assert_eq!(summary["tracks"][0]["devices"].as_array().unwrap().len(), 2);
}

#[test]
fn validate_distinguishes_generated_midi_from_audio_sharing_the_same_media() {
    use rizz_core::{Passthrough, TempoBpm};
    use serde_json::json;

    let temp = TempDir::new("tempo-validation");
    let (media, mid, _) = write_media(&temp.path, "Pattern-legacy.wav", vec![0.25; 96_000], 48_000);
    let note = json!({"key":67,"start":3792,"duration":48,"velocity":110});
    let recipe = |version: u32, voices: usize| {
        Passthrough::from_json(
            json!({"org.rizzdaw.pattern": {
                "version":version, "instrument":"synth", "midi":{
                    "version":1,"bars":1,"root":0,"scale":"Chromatic","step":240,
                    "tone":"Silk","notes":vec![note.clone(); voices]
                }
            }})
            .to_string(),
        )
    };
    let clip = |start, length| Clip::new(ClipId::new(), mid, Ticks(start), Ticks(length)).unwrap();
    let midi = clip(0, 3840).with_passthrough(recipe(1, 1));
    let doc = project_with_clip("Legacy MIDI", media, mid, midi, vec![])
        .with_tempo(TempoBpm::new(118.).unwrap());
    let saved = save_project(&temp.path, "midi.rizz", &doc);
    let valid = cli(&[OsStr::new("validate"), saved.as_os_str()]);
    assert_success(&valid);
    assert!(valid.stderr.is_empty(), "{}", stderr(&valid));

    let mut track = (*doc.tracks()[0]).clone();
    for c in [
        clip(3840, 3840),
        clip(7680, 3840).with_passthrough(recipe(2, 1)),
        clip(11520, 3840).with_passthrough(recipe(1, 33)),
        clip(15360, 4000).with_passthrough(recipe(1, 1)),
    ] {
        track = track.with_clip(Arc::new(c));
    }
    let mixed = doc.with_tracks(vec![Arc::new(track)]);
    let saved = save_project(&temp.path, "mixed.rizz", &mixed);
    let valid = cli(&[OsStr::new("validate"), saved.as_os_str()]);
    assert_success(&valid);
    // Real audio, unsupported recipe, polyphony fallback, actual overrun.
    let warnings = stderr(&valid);
    assert_eq!(warnings.matches("will be clamped").count(), 4, "{warnings}");
}

#[test]
fn repeated_live_midi_does_not_spend_synth_lanes_or_hide_shared_pcm_clamps() {
    use rizz_core::{NativeInstrumentSlot, Passthrough, TempoBpm};
    use serde_json::json;

    let temp = TempDir::new("tempo-live");
    let (media, mid, _) = write_media(&temp.path, "Pattern.wav", vec![0.; 384_000], 48_000);
    let mut doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Repeated MIDI",
        "2026-01-01T00:00:00Z",
        "0.1.0",
    ))
    .with_media(Arc::new(media))
    .with_tempo(TempoBpm::new(114.).unwrap());
    let notes: Vec<_> = (48..80)
        .map(|key| json!({"key":key,"start":15200,"duration":160,"velocity":110}))
        .collect();
    let fields = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":4,"step":240,"root":0,"scale":"Chromatic","notes":notes
    }}});
    let clip = |n: i64| Clip::new(ClipId::new(), mid, Ticks(n * 15_360), Ticks(15_360)).unwrap();
    // 24 repeated four-bar placements: 8 simultaneous Forge tracks would
    // wrongly exhaust all 256 synth lanes if opened with the fallback codec.
    for _ in 0..8 {
        let mut track = Track::new(TrackId::new(), "Live", Rgb::new(1, 2, 3))
            .with_native_instrument(Some(NativeInstrumentSlot {
                id: DeviceId::new(),
                enabled: true,
                patch_json: json!({"version":1,"set":{}}).to_string(),
            }))
            .with_passthrough(Passthrough::from_json(
                json!({"org.rizzdaw.live-midi":1}).to_string(),
            ));
        for n in 0..3 {
            track = track.with_clip(Arc::new(
                clip(n).with_passthrough(Passthrough::from_json(fields.to_string())),
            ));
        }
        doc = doc.with_track(Arc::new(track));
    }
    let mixed = Track::new(TrackId::new(), "Mixed", Rgb::new(4, 5, 6))
        .with_clip(Arc::new(
            clip(0).with_passthrough(Passthrough::from_json(fields.to_string())),
        ))
        .with_clip(Arc::new(clip(1)));
    doc = doc.with_track(Arc::new(mixed));
    let path = temp.path.join("mixed.rizz");
    let dsp = rizz_engine::DspProcessorFactory::new();
    let host = rizzdaw_cli::forge::ProjectForge::new(&path, &TestParamCodec, &dsp);
    std::fs::write(
        &path,
        rizz_persist::encode_rizz(&doc, &Extensions::default(), &host).unwrap(),
    )
    .unwrap();
    for cmd in ["validate", "info"] {
        let result = cli(&[OsStr::new(cmd), path.as_os_str()]);
        assert_success(&result);
        let warnings = stderr(&result);
        assert_eq!(warnings.matches("will be clamped").count(), 1, "{warnings}");
        assert!(
            warnings.contains("404211 but media has 384000"),
            "{warnings}"
        );
    }
}

#[test]
fn verified_paged_export_matches_resident_and_refuses_changed_input() {
    let temp = TempDir::new("paged-export");
    let project = dsp_project(&temp.path);
    let run = |name: &str, setting: &str, block: &str, rate: &str| {
        let path = temp.path.join(name);
        let out = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .env("RIZZ_PAGED_EXPORT", setting)
            .arg("render")
            .arg(&project)
            .arg(&path)
            .args(["--range", "1", "--block", block, "--rate", rate])
            .output()
            .unwrap();
        (path, out)
    };
    for block in ["64", "256", "480", "512", "4096"] {
        let (resident, output) = run(&format!("resident-{block}.wav"), "0", block, "48000");
        assert_success(&output);
        assert!(!stderr(&output).contains("paged export:"));
        let (paged, output) = run(&format!("paged-{block}.wav"), "1", block, "48000");
        assert_success(&output);
        assert!(
            stderr(&output).contains("paged export: verified WAV"),
            "{}",
            stderr(&output)
        );
        assert!(
            std::fs::read(paged).unwrap() == std::fs::read(resident).unwrap(),
            "block {block}"
        );
    }
    let (reference, output) = run("reference.wav", "0", "512", "44100");
    assert_success(&output);
    let (converted, output) = run("converted.wav", "1", "512", "44100");
    assert_success(&output);
    assert!(stderr(&output).contains("paged export: resident fallback"));
    assert!(std::fs::read(converted).unwrap() == std::fs::read(reference).unwrap());
    let source = temp.path.join("dsp-media.wav");
    let mut bytes = std::fs::read(&source).unwrap();
    let i = bytes.len() - 4;
    bytes[i] ^= 1;
    std::fs::write(source, bytes).unwrap();
    let (path, output) = run("changed.wav", "1", "512", "48000");
    assert_eq!(output.status.code(), Some(4));
    assert!(!path.exists());
    let (path, output) = run("changed-rate.wav", "1", "512", "44100");
    assert_eq!(output.status.code(), Some(4));
    assert!(!path.exists());
    no_staging(&temp.path);
}

// Hash the fixture *after* damage: identity alone cannot prove completeness.
fn fallback_refusal(bytes: &[u8], channels: u16, rate: u32, frames: u64, message: &str) {
    let temp = TempDir::new("fallback");
    let path = temp.path.join("input.wav");
    std::fs::write(&path, bytes).unwrap();
    let id = MediaId::new();
    let media = MediaRef::new(
        id,
        path.to_string_lossy().into_owned(),
        rizz_media::to_hex(&blake3::hash(bytes)),
        channels,
        rate,
        frames,
    )
    .unwrap();
    let clip = Clip::new(ClipId::new(), id, Ticks(0), Ticks(10)).unwrap();
    let doc = project_with_clip("fallback", media, id, clip, vec![]);
    let project = save_project(&temp.path, "fixture.rizz", &doc);
    let out = temp.path.join("mix.wav");
    let output = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .env("RIZZ_PAGED_EXPORT", "1")
        .arg("render")
        .arg(project)
        .arg(&out)
        .args(["--rate", "44100"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(4), "{}", stderr(&output));
    assert!(stderr(&output).contains(message), "{}", stderr(&output));
    assert!(!out.exists());
    no_staging(&temp.path);
}

#[test]
fn paged_fallback_short_wav_matches_resident_and_reports_once() {
    let temp = TempDir::new("short");
    let (media, id, _) = write_media(&temp.path, "short.wav", vec![0.25; 8192], 48000);
    let clip = Clip::new(ClipId::new(), id, Ticks(0), Ticks(320)).unwrap();
    let doc = project_with_clip("short", media, id, clip, vec![]);
    let project = save_project(&temp.path, "short.rizz", &doc);
    let run = |mode: &str| {
        let out = temp.path.join(format!("short-{mode}.wav"));
        let output = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .env("RIZZ_PAGED_EXPORT", mode)
            .arg("render")
            .arg(&project)
            .arg(&out)
            .args(["--rate", "48000"])
            .output()
            .unwrap();
        assert_success(&output);
        (std::fs::read(out).unwrap(), stderr(&output))
    };
    let (resident, _) = run("0");
    let (paged, diagnostics) = run("1");
    assert!(resident == paged);
    assert!(diagnostics.starts_with("paged export: resident fallback (Short: 1"));
    assert_eq!(diagnostics.matches("resident fallback").count(), 1);
}

#[test]
fn paged_fallback_rejects_mismatched_project_geometry() {
    let wav = rizz_fixtures::wav_bytes(&[vec![0.5; 1024]], 48000, rizz_fixtures::WavFormat::Int16)
        .unwrap();
    for (channels, rate, frames) in [
        (1, 48000, 512),
        (1, 48000, 2048),
        (1, 96000, 1024),
        (2, 48000, 1024),
    ] {
        fallback_refusal(&wav, channels, rate, frames, "metadata");
    }
}

#[test]
fn paged_fallback_rejects_early_eof_after_rate_selection() {
    let mut wav =
        rizz_fixtures::wav_bytes(&[vec![0.5; 4096]], 48000, rizz_fixtures::WavFormat::Int16)
            .unwrap();
    wav.truncate(wav.len() - 512);
    let len = (wav.len() - 8) as u32;
    wav[4..8].copy_from_slice(&len.to_le_bytes());
    fallback_refusal(&wav, 1, 48000, 4096, "incomplete");
}

#[test]
fn paged_fallback_rejects_nonfinite_tail_outside_clip() {
    let mut samples = vec![0.5; 1024];
    samples[1023] = f32::NAN;
    let wav =
        rizz_fixtures::wav_bytes(&[samples], 48000, rizz_fixtures::WavFormat::Float32).unwrap();
    fallback_refusal(&wav, 1, 48000, 1024, "non-finite");
}

#[test]
fn paged_fallback_refuses_unsupported_channels_explicitly() {
    let wav = rizz_fixtures::wav_bytes(
        &vec![vec![0.5; 1024]; 3],
        48000,
        rizz_fixtures::WavFormat::Int16,
    )
    .unwrap();
    fallback_refusal(&wav, 3, 48000, 1024, "unsupported");
}

#[test]
fn render_is_sample_accurate_block_independent_and_deterministic_with_real_dsp() {
    let temp = TempDir::new("render-equivalence");
    let project = dsp_project(&temp.path);
    let mut renders = Vec::new();
    for block in [64usize, 512, 4096] {
        let out = temp.path.join(format!("render-{block}.wav"));
        let output = render(&project, &out, block, &[]);
        assert_success(&output);
        let (spec, left, right) = read_float_wav(&out);
        assert_eq!(spec.sample_rate, 48_000);
        assert_eq!(spec.channels, 2);
        assert_eq!(spec.bits_per_sample, 32);
        assert_eq!(spec.sample_format, hound::SampleFormat::Float);
        assert_eq!(left.len(), 96_000, "one bar at 120 BPM/48 kHz");
        assert_eq!(right.len(), 96_000);
        renders.push((left, right));
    }

    let (reference_l, reference_r) = &renders[1]; // 512-frame reference
    let first_nonzero = reference_l
        .iter()
        .position(|sample| sample.abs() > 1e-8)
        .expect("the DSP fixture must not render silence");
    assert_eq!(
        first_nonzero, 24_000,
        "the impulse at tick 960 must start exactly at one beat (R-ENG-01)"
    );

    for (block, (left, right)) in [64usize, 4096].into_iter().zip([&renders[0], &renders[2]]) {
        for (index, (a, b)) in reference_l
            .iter()
            .zip(left.iter())
            .chain(reference_r.iter().zip(right.iter()))
            .enumerate()
        {
            assert!(
                (a - b).abs() <= 1e-6,
                "block {block} differs at flattened sample {index}: reference {a}, candidate {b}"
            );
        }
    }

    let repeat_path = temp.path.join("render-repeat.wav");
    let repeat = render(&project, &repeat_path, 512, &[]);
    assert_success(&repeat);
    let first_bytes = std::fs::read(temp.path.join("render-512.wav")).unwrap();
    let repeat_bytes = std::fs::read(&repeat_path).unwrap();
    assert_eq!(
        first_bytes, repeat_bytes,
        "two identical renders must be bit-identical (R-ENG-06)"
    );
}

#[test]
fn render_resamples_media_to_the_requested_engine_rate() {
    let temp = TempDir::new("render-resample");
    let native_rate = 44_100;
    let (media, media_id, _) = write_media(
        &temp.path,
        "dc-44k1.wav",
        rizz_fixtures::dc(0.5, 44_100),
        native_rate,
    );
    let clip = Clip::new(ClipId::new(), media_id, Ticks(960), Ticks(1920)).unwrap();
    let doc = project_with_clip("resample fixture", media, media_id, clip, Vec::new());
    let project = save_project(&temp.path, "resample.rizz", &doc);

    let mut rendered = Vec::new();
    for block in [64usize, 512] {
        let out = temp.path.join(format!("resampled-{block}.wav"));
        let output = render(&project, &out, block, &[]);
        assert_success(&output);
        let (spec, left, _) = read_float_wav(&out);
        assert_eq!(spec.sample_rate, 48_000);
        assert!(
            left[24_000..48_000]
                .iter()
                .any(|sample| sample.abs() > 0.01),
            "resampled media did not become audible"
        );
        rendered.push(left);
    }
    for (index, (a, b)) in rendered[0].iter().zip(&rendered[1]).enumerate() {
        assert!(
            (a - b).abs() <= 1e-6,
            "44.1→48 kHz render differs by block size at sample {index}: {a} vs {b}"
        );
    }
}

#[test]
fn render_applies_clip_gain_and_pcm24_writes_dithered_24_bit_wav() {
    let temp = TempDir::new("gain-pcm24");
    let rate = 48_000;
    let impulse = rizz_fixtures::impulse(48_000, 0, 0.8);
    let (media, media_id, _) = write_media(&temp.path, "impulse.wav", impulse, rate);
    let clip = Clip::new(ClipId::new(), media_id, Ticks(960), Ticks(1920))
        .unwrap()
        .with_gain_db(Db::new(-6.0).unwrap())
        .unwrap();
    let doc = project_with_clip("gain fixture", media, media_id, clip, Vec::new());
    let project = save_project(&temp.path, "gain.rizz", &doc);

    let float_out = temp.path.join("gain.wav");
    let rendered = render(&project, &float_out, 512, &[]);
    assert_success(&rendered);
    let (_, left, _) = read_float_wav(&float_out);
    let expected = 0.8 * Db::new(-6.0).unwrap().to_linear() * std::f32::consts::FRAC_1_SQRT_2;
    assert!(
        (left[24_000] - expected).abs() < 2e-5,
        "impulse gain mismatch: got {}, expected {expected}",
        left[24_000]
    );

    let pcm_out = temp.path.join("gain-pcm24.wav");
    let pcm = render(&project, &pcm_out, 512, &["--pcm24"]);
    assert_success(&pcm);
    let mut reader = hound::WavReader::open(&pcm_out).unwrap();
    let spec = reader.spec();
    assert_eq!(spec.bits_per_sample, 24);
    assert_eq!(spec.sample_format, hound::SampleFormat::Int);
    assert!(reader.samples::<i32>().count() > 0);
}

fn direct_midi_fixture(temp: &TempDir) -> serde_json::Value {
    use rizz_engine::forge_score::LIVE_MIDI_KEY;
    use serde_json::json;

    let (media, id, _) = write_media(&temp.path, "silence.wav", vec![0.; 96_000], 48000);
    let clip = Clip::new(ClipId::new(), id, Ticks::ZERO, Ticks(3840)).unwrap();
    let doc = project_with_clip("marker", media, id, clip, vec![]);
    let mut data =
        rizz_persist::project::to_json_value(&doc, &Extensions::default(), &TestParamCodec)
            .unwrap();
    let track = &mut data["project"]["tracks"][0];
    track["clips"][0]["org.rizzdaw.pattern"] = json!({
        "version":1,"instrument":"synth","midi":{
            "version":1,"bars":1,"tone":"Silk","root":0,"scale":"Chromatic","step":240,
            "notes":[{"start":0,"duration":960,"key":69,"velocity":100}]
        }
    });
    track[LIVE_MIDI_KEY] = json!(1);
    track["org.rizzdaw.forge"] = json!({"version":1,"id":DeviceId::new(),"enabled":true,
        "patch":{"version":1,"set":{"osc1.pos":0.25}}});
    data
}

fn check_direct_rejection(temp: &TempDir, data: &serde_json::Value, reason: &str) {
    let project = temp.path.join("broken.rizz.json");
    let out = temp.path.join("rejected.wav");
    let bytes = serde_json::to_vec(data).unwrap();
    std::fs::write(&project, &bytes).unwrap();
    let run = |verb: &str| cli(&[OsStr::new(verb), project.as_os_str()]);
    for failed in [
        render(&project, &out, 256, &[]),
        run("validate"),
        run("info"),
    ] {
        let message = stderr(&failed);
        assert_eq!(failed.status.code(), Some(2), "{message}");
        assert!(
            message.contains("cannot verify live MIDI instrument")
                && message.contains("fixture track")
                && message.contains(reason),
            "{message}"
        );
    }
    for verb in ["inspect", "overview"] {
        let output = run(verb);
        assert_success(&output);
        let view: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let row = &view["tracks"][0];
        let error = row["forge_error"].as_str().unwrap();
        assert!(
            error.contains(reason) && error.contains("backup"),
            "{error}"
        );
        assert!(row.get("forge").is_none(), "{row}");
        assert_eq!(view["overview"]["note_count"], 1);
    }
    assert!(!out.exists());
    assert_eq!(std::fs::read(&project).unwrap(), bytes);
}

#[test]
fn direct_midi_slowdown_classifies_each_clip_even_with_shared_backing() {
    use rizz_engine::forge_score::LIVE_MIDI_KEY;
    use serde_json::{Value, json};

    let temp = TempDir::new("direct-slowdown");
    let path = temp.path.join("slow.rizz.json");
    let mut data = direct_midi_fixture(&temp);
    let project = &mut data["project"];
    assert_eq!(project["tempo_bpm"].as_f64(), Some(120.));
    project["tempo_bpm"] = json!(96.);
    let mut fixed = project["tracks"][0].clone();
    fixed["id"] = json!(TrackId::new());
    let id = ClipId::new();
    fixed["clips"][0]["id"] = json!(id);
    for key in [LIVE_MIDI_KEY, "org.rizzdaw.forge"] {
        assert!(fixed.as_object_mut().unwrap().remove(key).is_some());
    }
    assert!(
        fixed["clips"][0]
            .as_object_mut()
            .unwrap()
            .remove("org.rizzdaw.pattern")
            .is_some()
    );
    let run = |verb: &str| {
        let output = cli(&[OsStr::new(verb), path.as_os_str()]);
        assert_success(&output);
        output
    };
    for expected in [0, 1] {
        if expected == 1 {
            data["project"]["tracks"]
                .as_array_mut()
                .unwrap()
                .push(fixed.clone());
        }
        let bytes = serde_json::to_vec(&data).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        for verb in ["validate", "info", "inspect", "overview"] {
            let output = run(verb);
            let messages = if matches!(verb, "inspect" | "overview") {
                let view: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(view["overview"]["note_count"], 1);
                assert_eq!(view["overview"]["end_ticks"], 3840);
                assert_eq!(view["tracks"][0]["forge"]["enabled"], true);
                view["warnings"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                stderr(&output)
            };
            assert_eq!(
                messages.matches("will be clamped").count(),
                expected,
                "{verb}: {messages}"
            );
            if expected == 1 {
                assert!(
                    messages.contains("120000")
                        && messages.contains("96000")
                        && messages.contains(&id.to_string()),
                    "{verb}: {messages}"
                );
            }
        }
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn direct_midi_requires_embedded_settings_for_an_unknown_preset() {
    use serde_json::{Value, json};

    const SLOT: &str = "org.rizzdaw.forge";
    let temp = TempDir::new("direct-preset");
    let project = temp.path.join("live.rizz.json");
    let mut data = direct_midi_fixture(&temp);
    let factory = rizzdaw_cli::forge_edit::patch(None, &json!({"preset":"Ballast"})).unwrap();
    data["project"]["tracks"][0][SLOT]["patch"] = serde_json::from_str(&factory).unwrap();
    let play = |data: &Value, file: &str| {
        std::fs::write(&project, data.to_string()).unwrap();
        let output = temp.path.join(file);
        assert_success(&render(&project, &output, 256, &[]));
        let samples = read_float_wav(&output).1;
        assert!(samples.iter().any(|v| v.abs() > 0.001));
        samples
    };
    let reference = play(&data, "factory.wav");
    let label = data["project"]["tracks"][0][SLOT]["patch"]
        .get_mut("preset")
        .unwrap();
    assert_eq!(label.as_str(), Some("Ballast"));
    let name = "My missing reed";
    *label = json!(name);
    assert_eq!(reference, play(&data, "custom.wav"));
    for verb in ["validate", "info", "inspect", "overview"] {
        let result = cli(&[OsStr::new(verb), project.as_os_str()]);
        assert_success(&result);
        if verb != "validate" {
            let view: Value = serde_json::from_slice(&result.stdout).unwrap();
            let row = &view["tracks"][0];
            assert_eq!(row["forge"], data["project"]["tracks"][0][SLOT]);
            assert!(row.get("forge_error").is_none());
        }
    }
    for case in ["empty", "missing", "opaque", "invalid"] {
        let mut broken = data.clone();
        let row = &mut broken["project"]["tracks"][0];
        let reason = match case {
            "empty" => {
                let set = row[SLOT]["patch"].get_mut("set").unwrap();
                assert!(!set.as_object().unwrap().is_empty());
                *set = json!({});
                name
            }
            "missing" => {
                assert!(row.as_object_mut().unwrap().remove(SLOT).is_some());
                "Missing"
            }
            "opaque" => {
                assert_eq!(row[SLOT]["version"], 1);
                row[SLOT]["version"] = json!(2);
                name
            }
            _ => {
                assert!(row[SLOT]["patch"]["set"]["osc1.pos"].is_number());
                row[SLOT]["patch"]["set"]["osc1.pos"] = json!("bad");
                name
            }
        };
        assert_ne!(broken, data);
        check_direct_rejection(&temp, &broken, reason);
    }
    data["project"]["tracks"][0][SLOT]["patch"] = json!({"version":1,"set":{}});
    assert_ne!(reference, play(&data, "default.wav"));
}

#[test]
fn unmarked_opaque_forge_keeps_compatibility_playback() {
    use rizz_engine::forge_score::LIVE_MIDI_KEY;
    use serde_json::{Value, json};

    let temp = TempDir::new("legacy-forge");
    let mut data = direct_midi_fixture(&temp);
    let row = &mut data["project"]["tracks"][0];
    assert_eq!(
        row.as_object_mut().unwrap().remove(LIVE_MIDI_KEY),
        Some(json!(1))
    );
    assert!(
        row["clips"][0]
            .as_object_mut()
            .unwrap()
            .remove("org.rizzdaw.pattern")
            .is_some()
    );
    let patch = row["org.rizzdaw.forge"].get_mut("patch").unwrap();
    assert_eq!(patch["set"]["osc1.pos"], 0.25);
    *patch = json!({"version":1,"preset":"Missing Reed","set":{}});
    let project = temp.path.join("legacy.rizz.json");
    std::fs::write(&project, data.to_string()).unwrap();
    let out = temp.path.join("print.wav");
    assert_success(&render(&project, &out, 256, &[]));
    assert!(read_float_wav(&out).1.iter().all(|v| *v == 0.));
    for verb in ["validate", "info", "overview"] {
        let result = cli(&[OsStr::new(verb), project.as_os_str()]);
        assert_success(&result);
        if verb == "overview" {
            let view: Value = serde_json::from_slice(&result.stdout).unwrap();
            let track = &view["tracks"][0];
            assert!(track.get("forge_error").is_none());
            assert_eq!(
                track["forge"],
                data["project"]["tracks"][0]["org.rizzdaw.forge"]
            );
        }
    }
}

#[test]
fn render_rejects_unsupported_live_markers_before_synth_fallback() {
    use rizz_engine::forge_score::LIVE_MIDI_KEY;
    use serde_json::json;

    let temp = TempDir::new("live-marker");
    let data = direct_midi_fixture(&temp);
    let project = temp.path.join("live.rizz.json");
    let reference = temp.path.join("valid.wav");
    std::fs::write(&project, data.to_string()).unwrap();
    assert_success(&render(&project, &reference, 256, &[]));
    assert!(read_float_wav(&reference).1.iter().any(|x| x.abs() > 0.001));
    for marker in [json!(true), json!("1"), json!(1.0), json!(2), json!(null)] {
        let mut invalid = data.clone();
        let existing = invalid["project"]["tracks"][0]
            .get_mut(LIVE_MIDI_KEY)
            .unwrap();
        assert_eq!(existing.as_u64(), Some(1));
        *existing = marker;
        check_direct_rejection(&temp, &invalid, "Unsupported live MIDI version");
    }
}

#[test]
fn render_skips_unused_revisions_but_requires_the_live_clips_backing_wav() {
    let temp = TempDir::new("revisions");
    let (media, id, current) = write_media(&temp.path, "current.wav", vec![0.; 48000], 48000);
    let (old, _, obsolete) = write_media(&temp.path, "obsolete.wav", vec![0.; 48000], 48000);
    let clip = Clip::new(ClipId::new(), id, Ticks::ZERO, Ticks(3840)).unwrap();
    let doc = project_with_clip("revisions", media, id, clip, vec![]).with_media(Arc::new(old));
    let mut data =
        rizz_persist::project::to_json_value(&doc, &Extensions::default(), &TestParamCodec)
            .unwrap();
    data["project"]["tracks"][0]["clips"][0]["org.rizzdaw.pattern"] = serde_json::json!({
        "version": 1, "instrument": "synth", "midi": {
            "version": 1, "bars": 1, "tone": "Silk", "root": 0, "scale": "Chromatic", "step": 240,
            "notes": [{"start": 0, "duration": 960, "key": 69, "velocity": 100}]
        }
    });
    let project = temp.path.join("song.rizz.json");
    std::fs::write(&project, data.to_string()).unwrap();

    std::fs::remove_file(&obsolete).unwrap();
    let out = temp.path.join("mix.wav");
    assert_success(&render(&project, &out, 512, &[]));
    // A silent backing file ensures this really exercised the live synth.
    assert!(read_float_wav(&out).1.iter().any(|x| x.abs() > 0.001));

    std::fs::write(&obsolete, b"corrupt").unwrap();
    let second = temp.path.join("second.wav");
    assert_success(&render(&project, &second, 512, &[]));
    assert_eq!(std::fs::read(out).unwrap(), std::fs::read(second).unwrap());
    assert_eq!(render(&project, &obsolete, 512, &[]).status.code(), Some(4));
    assert_eq!(std::fs::read(obsolete).unwrap(), b"corrupt");

    std::fs::remove_file(current).unwrap();
    let failed = temp.path.join("failed.wav");
    let result = render(&project, &failed, 512, &[]);
    assert_eq!(result.status.code(), Some(3));
    assert!(stderr(&result).contains("current.wav"));
    assert!(!failed.exists());
}

#[test]
fn render_reports_missing_media_with_exit_code_3() {
    let temp = TempDir::new("missing-media");
    let media_id = MediaId::new();
    let hash = Blake3Hex::new("ab".repeat(32)).unwrap();
    let missing_path = temp.path.join("does-not-exist.wav");
    let media = MediaRef::new(
        media_id,
        missing_path.to_string_lossy().into_owned(),
        hash,
        1,
        48_000,
        48_000,
    )
    .unwrap();
    let clip = Clip::new(ClipId::new(), media_id, Ticks::ZERO, Ticks(1920)).unwrap();
    let doc = project_with_clip("missing media", media, media_id, clip, Vec::new());
    let project = save_project(&temp.path, "missing.rizz", &doc);
    let out = temp.path.join("out.wav");

    let result = render(&project, &out, 512, &[]);
    assert_eq!(result.status.code(), Some(3));
    assert!(
        stderr(&result).contains("missing media"),
        "unexpected stderr: {}",
        stderr(&result)
    );
    assert!(!out.exists());
}

#[test]
fn scan_plugins_child_protocol_and_cached_parent_scan() {
    let temp = TempDir::new("scan-plugins");
    let scan_root = temp.path.join("plugins");
    std::fs::create_dir_all(&scan_root).unwrap();
    let fake = scan_root.join("fake.clap");
    std::fs::write(&fake, b"not a loadable plugin").unwrap();
    let report = temp.path.join("report.json");

    let child = cli(&[
        OsStr::new("scan-plugins"),
        OsStr::new("--one"),
        fake.as_os_str(),
        OsStr::new("--out"),
        report.as_os_str(),
    ]);
    assert_eq!(child.status.code(), Some(2));
    let report_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report).unwrap()).unwrap();
    assert_eq!(report_json["format_version"], 1);
    assert_eq!(report_json["result"]["kind"], "error");

    let cache_path = temp.path.join("scan.json");
    std::fs::write(scan_root.join("other.clap"), b"unrelated").unwrap();
    let run_scan = || {
        Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .args(["scan-plugins", "--isolated-file"])
            .arg(&fake)
            .arg("--cache")
            .arg(&cache_path)
            .env("LOCALAPPDATA", &temp.path)
            .env("CLAP_PATH", &scan_root)
            .output()
            .unwrap()
    };
    let first = run_scan();
    assert_success(&first);
    let first_stdout = stdout(&first);
    assert_eq!(
        first_stdout.lines().next().unwrap(),
        "scan complete: files=1 probed=1 cached=0 failed=1 plugins=0"
    );
    assert!(cache_path.is_file(), "scan cache was not written");

    let second = run_scan();
    assert_success(&second);
    let second_stdout = stdout(&second);
    assert_eq!(
        second_stdout.lines().next().unwrap(),
        "scan complete: files=1 probed=0 cached=1 failed=1 plugins=0"
    );
    std::fs::write(&cache_path, b"corrupt").unwrap();
    assert!(!run_scan().status.success());
    assert_eq!(std::fs::read(&cache_path).unwrap(), b"corrupt");
    assert!(!temp.path.join("RizzDAW/plugins/clap-cache.json").exists());
}

#[test]
fn scan_plugins_isolated_cache_drops_foreign_entries_without_reporting_or_retrying_them() {
    use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};

    let temp = TempDir::new("shared-cache");
    let gui = temp.path.join("gui-only");
    let cli = temp.path.join("cli");
    std::fs::create_dir(&gui).unwrap();
    std::fs::create_dir(&cli).unwrap();
    let cache_path = temp.path.join("RizzDAW/plugins/clap-cache.json");
    let locked = gui.join("locked.clap");
    let pending = gui.join("pending.vst3");
    let removed = gui.join("removed.clap");
    let changed = gui.join("changed.clap");
    let stale = gui.join("stale.clap");
    let visible = cli.join("visible.clap");
    let mut before = ScanCache::new();
    for path in [&locked, &pending, &removed, &changed, &stale, &visible] {
        std::fs::write(path, b"invalid module").unwrap();
        before.upsert(CacheEntry {
            key: FileKey::from_file(path).unwrap(),
            status: if path == &stale {
                EntryStatus::Ok { plugins: vec![] }
            } else {
                EntryStatus::Failed {
                    reason: "previous timeout".into(),
                    retry: false,
                }
            },
        });
    }
    assert!(before.mark_retry(&pending));
    assert!(before.mark_retry(&visible));
    before.save(&cache_path).unwrap();
    std::fs::remove_file(&removed).unwrap();
    std::fs::write(&changed, b"replacement").unwrap();
    std::fs::write(&stale, b"replacement").unwrap();

    let scan = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .args(["scan-plugins", "--isolated-file"])
        .arg(&visible)
        .arg("--cache")
        .arg(&cache_path)
        .env("LOCALAPPDATA", &temp.path)
        .env("CLAP_PATH", &gui)
        .output()
        .unwrap();
    assert_success(&scan);
    let after = ScanCache::load(&cache_path).unwrap();
    assert_eq!(after.entries.len(), 1);
    assert_eq!(after.entries[0].key.path, visible);
    assert!(!after.needs_probe(&FileKey::from_file(&visible).unwrap()));
    assert!(stderr(&scan).contains("visible.clap"));
    assert!(!stderr(&scan).contains("gui-only"));
    assert!(!stderr(&scan).contains("previous timeout"));
    assert_eq!(
        stdout(&scan).lines().next().unwrap(),
        "scan complete: files=1 probed=1 cached=0 failed=1 plugins=0"
    );
}

#[test]
fn help_documents_commands_and_exit_codes() {
    let help = cli(&[OsStr::new("--help")]);
    assert_success(&help);
    let text = stdout(&help);
    for needle in [
        "render <project.rizz> <out.wav>",
        "validate <project.rizz>",
        "info <project.rizz>",
        "scan-plugins",
        "EXIT CODES:",
        "3   one or more referenced media files are missing",
    ] {
        assert!(text.contains(needle), "help is missing {needle:?}");
    }

    let usage = cli(&[OsStr::new("render")]);
    assert_eq!(usage.status.code(), Some(64));
}

fn no_staging(dir: &Path) {
    for entry in std::fs::read_dir(dir).unwrap() {
        assert!(
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".rizz-export-")
        );
    }
}

#[test]
fn render_never_overwrites_a_project_media_or_previous_mix() {
    let temp = TempDir::new("protect");
    let project = dsp_project(&temp.path);
    let mix = temp.path.join("previous.wav");
    std::fs::write(&mix, b"keep this").unwrap();
    let media = temp.path.join("dsp-media.wav");
    let alias = temp.path.join("other.wav");
    std::fs::hard_link(&media, &alias).unwrap();
    for path in [&project, &media, &mix, &alias] {
        let original = std::fs::read(path).unwrap();
        let result = render(&project, path, 512, &[]);
        assert_eq!(result.status.code(), Some(4));
        assert!(stderr(&result).contains("already exists"));
        assert!(std::fs::read(path).unwrap() == original);
    }
    let out = temp.path.join("failed.wav");
    for flags in [
        ["--block", "999999999"],
        ["--range", "100000"],
        ["--rate", "4294967295"],
    ] {
        assert_eq!(render(&project, &out, 512, &flags).status.code(), Some(4));
        assert!(!out.exists());
    }
    no_staging(&temp.path);
}

#[test]
fn scanned_clap_gain_after_compressor_matches_half_the_dry_mix() {
    use rizz_core::document::Blob;
    use rizz_core::edit::{DeviceTarget, EditCommand, apply};
    use rizz_plugin_clap::host_service::PluginHostService;
    use rizz_test_plugin::{PARAM_GAIN, PLUGIN_ID, PLUGIN_NAME};
    use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};

    let temp = TempDir::new("wet");
    let dir = &temp.path;
    let plugin = dir.join("Test gain.clap");
    // As in T-16, build the cdylib separately: a dev dependency gives us
    // the rlib, but Cargo need not put the shared library beside this test.
    let target =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/rizz-test-plugin-build/normal");
    assert!(
        Command::new(env!("CARGO"))
            .args([
                "build",
                "--quiet",
                "-p",
                "rizz-test-plugin",
                "--lib",
                "--target-dir"
            ])
            .arg(&target)
            .status()
            .unwrap()
            .success()
    );
    let fixture = target
        .join("debug")
        .join(format!("{DLL_PREFIX}rizz_test_plugin{DLL_SUFFIX}"));
    std::fs::copy(fixture, &plugin).unwrap();
    let cache = dir.join("RizzDAW/plugins/clap-cache.json");
    let scan = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .args(["scan-plugins", "--isolated-file"])
        .arg(&plugin)
        .arg("--cache")
        .arg(&cache)
        .output()
        .unwrap();
    assert_success(&scan);
    let mut host = PluginHostService::new_with_clap(rizz_plugin::ScanCache::load(&cache).unwrap());
    assert_eq!(host.cache().entries.len(), 1);
    let [descriptor] = host.registry().plugins() else {
        panic!("expected one test gain")
    };
    assert_eq!(descriptor.name, PLUGIN_NAME);
    assert_eq!(descriptor.id, PLUGIN_ID);
    assert_eq!(descriptor.path, plugin);
    let instance = host.instantiate(PLUGIN_ID).unwrap();
    host.set_param(instance, PARAM_GAIN, 0.5).unwrap();
    let state = host.capture_state(instance).unwrap().unwrap();
    assert_eq!(rizz_test_plugin::decode_state(&state).unwrap().gain, 0.5);
    drop(host);
    let dry = dsp_project(dir);
    let reference = dir.join("dry.wav");
    assert_success(&render(&dry, &reference, 512, &[]));
    let (_, left, right) = read_float_wav(&reference);
    assert!(left.iter().any(|&s| s.abs() > 0.01));
    let doc = rizz_persist::open_project(&dry, &TestParamCodec)
        .unwrap()
        .document;
    let with_plugin = |plugin_id: &str, blob| {
        apply(
            &doc,
            &EditCommand::AddDevice {
                target: DeviceTarget::Track(doc.tracks()[0].id()),
                index: 2,
                id: DeviceId::new(),
                kind: DeviceKind::Clap {
                    instance,
                    plugin_id: plugin_id.into(),
                    plugin_name: PLUGIN_NAME.into(),
                    state: Some(Blob::new(blob)),
                },
            },
        )
        .unwrap()
    };
    let wet = save_project(dir, "wet.rizz", &with_plugin(PLUGIN_ID, state.clone()));
    let flags = ["--plugin-cache", cache.to_str().unwrap()];
    for block in [64, 512, 4096] {
        let out = dir.join(format!("wet-{block}.wav"));
        assert_success(&render(&wet, &out, block, &flags));
        let (_, l, r) = read_float_wav(&out);
        assert_eq!((l.len(), r.len()), (96000, 96000));
        for (sample, dry) in l.iter().chain(&r).zip(left.iter().chain(&right)) {
            assert!((sample - 0.5 * dry).abs() <= 1e-6);
        }
        let repeat = dir.join(format!("repeat-{block}.wav"));
        assert_success(&render(&wet, &repeat, block, &flags));
        assert!(std::fs::read(repeat).unwrap() == std::fs::read(out).unwrap());
    }
    // Exercise the ordinary scan-cache lookup as well as the explicit cache
    // path used by GUI jobs. Dither must continue across block boundaries.
    let mut pcm_reference = None;
    for block in ["64", "512", "4096"] {
        let out = dir.join(format!("pcm-{block}.wav"));
        let result = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .arg("render")
            .arg(&wet)
            .arg(&out)
            .args(["--pcm24", "--block", block, "--range", "1"])
            .env("LOCALAPPDATA", dir)
            .output()
            .unwrap();
        assert_success(&result);
        let mut reader = hound::WavReader::open(&out).unwrap();
        assert_eq!(reader.spec().bits_per_sample, 24);
        assert_eq!(reader.duration(), 96000);
        for (i, sample) in reader.samples::<i32>().enumerate() {
            let dry = if i % 2 == 0 {
                left[i / 2]
            } else {
                right[i / 2]
            };
            assert!((sample.unwrap() as f32 / 8_388_608. - 0.5 * dry).abs() <= 1e-6);
        }
        let bytes = std::fs::read(out).unwrap();
        assert!(
            pcm_reference
                .replace(bytes.clone())
                .is_none_or(|prior| prior == bytes)
        );
    }
    let bad_state = save_project(dir, "bad.rizz", &with_plugin(PLUGIN_ID, vec![1]));
    let path_id = save_project(
        dir,
        "path.rizz",
        &with_plugin(plugin.to_str().unwrap(), state),
    );
    let out = dir.join("failed.wav");
    let failure = |project: &Path, message: &str| {
        let result = render(project, &out, 512, &flags);
        assert_eq!(result.status.code(), Some(4), "{}", stderr(&result));
        assert!(stderr(&result).contains(message), "{}", stderr(&result));
        assert!(!out.exists());
        no_staging(dir);
    };
    failure(&bad_state, "Cannot restore CLAP");
    failure(&path_id, "Unavailable CLAP");
    std::fs::write(&plugin, b"changed since scan").unwrap();
    failure(&wet, "Unavailable CLAP");
}

#[path = "../../../crates/rizz-plugin-clap/tests/common/mod.rs"]
mod clap_fixture;

fn check_clap_process_failure(paged: bool) {
    use rizz_core::{Passthrough, PluginInstanceId};
    use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
    use serde_json::json;

    let temp = TempDir::new("clap-process");
    let dir = &temp.path;
    let path = clap_fixture::plugin_path(clap_fixture::Variant::Instrument);
    let cache_path = dir.join("plugins.json");
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&path).unwrap(),
        status: EntryStatus::Ok {
            plugins: rizz_plugin_clap::scan_one(&path).unwrap(),
        },
    });
    cache.save(&cache_path).unwrap();

    // A separate silent audio track exercises the actual paged driver even
    // when the instrument replaces its own backing clip with a live score.
    let (media, id, _) = write_media(dir, "silent.wav", vec![0.; 96_000], 48_000);
    let clip = || Clip::new(ClipId::new(), id, Ticks::ZERO, Ticks(3840)).unwrap();
    let base = project_with_clip("pulse", media, id, clip(), vec![]);
    let pulse = DeviceSlot::new(
        DeviceId::new(),
        DeviceKind::Clap {
            plugin_id: "org.rizzdaw.test-pulse".into(),
            plugin_name: "Pulse".into(),
            instance: PluginInstanceId::new(),
            state: None,
        },
    );
    let track =
        Track::new(TrackId::new(), "Pulse", Rgb::new(1, 2, 3)).with_devices(vec![Arc::new(pulse)]);
    // Pulse accepts 16 voices and returns a CLAP process error on the 17th.
    // Start after several good blocks so partial output must be discarded.
    for voices in [16, 17] {
        let notes: Vec<_> = (60..60 + voices)
            .map(|key| json!({"start": 240, "duration": 960, "key": key, "velocity": 4}))
            .collect();
        let data = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
            "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic",
            "notes":notes
        }}});
        let score = clip().with_passthrough(Passthrough::from_json(data.to_string()));
        let doc = base
            .clone()
            .with_track(Arc::new(track.clone().with_clip(Arc::new(score))));
        let project = save_project(dir, "pulse.rizz", &doc);
        let out = dir.join(format!("voices-{voices}.wav"));
        let result = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .env("RIZZ_PAGED_EXPORT", if paged { "1" } else { "0" })
            .arg("render")
            .arg(project)
            .arg(&out)
            .args([
                "--range",
                "1",
                "--block",
                "512",
                "--trust-instruments",
                "--plugin-cache",
            ])
            .arg(&cache_path)
            .output()
            .unwrap();
        let log = stderr(&result);
        assert_eq!(log.contains("paged export: verified WAV"), paged, "{log}");
        if voices == 16 {
            assert_success(&result);
            assert!(read_float_wav(&out).1.iter().any(|v| v.abs() > 0.1));
        } else {
            assert_eq!(result.status.code(), Some(4), "{log}");
            assert!(!out.exists());
        }
        no_staging(dir);
    }
}

#[test]
fn resident_clap_process_failure_prevents_publication() {
    check_clap_process_failure(false);
}

#[test]
fn paged_clap_process_failure_prevents_publication() {
    check_clap_process_failure(true);
}

#[cfg(any(windows, target_os = "linux"))]
#[path = "../../../crates/rizz-plugin-clap/tests/common/vst_fixture.rs"]
mod vst_fixture;

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn vst3_scan_container_recall_and_worker_render() {
    use rizz_core::document::Blob;
    use rizz_core::edit::{DeviceTarget, EditCommand, apply};
    use rizz_plugin_clap::host_service::PluginHostService;
    use vst_fixture::{FX, SYNTH, fixture};

    let temp = TempDir::new("vst3");
    let dir = &temp.path;
    let binary = fixture();
    let cache = dir.join("vst3.json");
    let scan = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .args(["scan-plugins", "--isolated-file"])
        .arg(binary)
        .arg("--cache")
        .arg(&cache)
        .output()
        .unwrap();
    assert_success(&scan);
    let mut host = PluginHostService::new_with_clap(rizz_plugin::ScanCache::load(&cache).unwrap());
    assert_eq!(host.cache().entries.len(), 1);
    assert_eq!(host.cache().trusted_instrument(SYNTH).unwrap().path, binary);
    let instance = host.instantiate(FX).unwrap();
    let mut device = host.processor_for_instance(instance, 48_000, 64).unwrap();
    host.set_param_normalized(instance, 1, 0.25).unwrap();
    device
        .processor
        .process(&[&[0.], &[0.]], &mut [&mut [0.], &mut [0.]], 1, &[]);
    drop(device);
    host.poll();
    let state = host.capture_state(instance).unwrap().unwrap();
    drop(host);
    let dry = dsp_project(dir);
    let reference = dir.join("reference.wav");
    assert_success(&render(&dry, &reference, 512, &[]));
    let (_, left, right) = read_float_wav(&reference);
    assert!(left.iter().any(|&s| s.abs() > 0.01));
    let doc = rizz_persist::open_project(&dry, &TestParamCodec)
        .unwrap()
        .document;
    let wet = apply(
        &doc,
        &EditCommand::AddDevice {
            target: DeviceTarget::Track(doc.tracks()[0].id()),
            index: 2,
            id: DeviceId::new(),
            kind: DeviceKind::Clap {
                instance,
                plugin_id: FX.into(),
                plugin_name: "Gain".into(),
                state: Some(Blob::new(state)),
            },
        },
    )
    .unwrap();
    let project = save_project(dir, "vst3.rizz", &wet);
    let flags = ["--plugin-cache", cache.to_str().unwrap()];
    for block in [64, 512, 4096] {
        let out = dir.join(format!("wet-{block}.wav"));
        assert_success(&render(&project, &out, block, &flags));
        let (_, l, r) = read_float_wav(&out);
        assert_eq!((l.len(), r.len()), (96000, 96000));
        for (sample, dry) in l.iter().chain(&r).zip(left.iter().chain(&right)) {
            assert!((sample - 0.25 * dry).abs() <= 1e-6);
        }
    }
}
