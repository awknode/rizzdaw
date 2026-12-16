//! Exercise the shipped entry point, including native effects and the WAV codec.
use rizz_core::Db;
use rizz_persist::{NoCodec, encode_rizz, open_project};
use rizzdaw_cli::Staging;
use serde_json::Value;
use std::{fs, path::Path, process::Command, sync::Arc};

fn read(path: &Path, args: &[&str]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .arg("listen")
        .arg(path)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout.iter().filter(|&&x| x == b'\n').count(), 1);
    serde_json::from_slice(&output.stdout).unwrap()
}

fn save_audio_fixture(path: &Path, doc: &rizz_core::Document, printed: bool) {
    // Replacing the clip metadata is the point of these fixtures. Passing the
    // original song's legacy side map would merge its live patterns back in.
    fs::write(
        path,
        encode_rizz(doc, &Default::default(), &NoCodec).unwrap(),
    )
    .unwrap();
    let saved = open_project(path, &NoCodec).unwrap();
    let mut scores = 0;
    for clip in saved.document.tracks().iter().flat_map(|t| t.clips()) {
        assert!(!rizz_engine::freeze::has_pattern(clip));
        if let Some(fields) = clip.passthrough().as_json() {
            let data: Value = serde_json::from_str(fields).unwrap();
            scores += usize::from(data["org.rizzdaw.forge-score"].is_object());
        }
    }
    assert_eq!(scores > 0, printed);
}

#[test]
fn opaque_score_preserves_resident_audio_and_rejects_changes_outside_the_tap() {
    use rizz_core::Passthrough;
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let dir = root.path().join("pages");
    let cli = env!("CARGO_BIN_EXE_rizzdaw-cli");
    let created = Command::new(cli)
        .arg("new-song")
        .arg(&dir)
        .args(["--bars", "2", "--bpm", "120"])
        .output()
        .unwrap();
    assert!(created.status.success());
    let loaded = open_project(&dir.join("Song.rizz"), &NoCodec).unwrap();
    let bake = |name: &str, metadata: Passthrough| {
        let tracks = loaded
            .document
            .tracks()
            .iter()
            .map(|track| {
                let clip = (*track.clips()[0])
                    .clone()
                    .with_passthrough(metadata.clone());
                Arc::new((**track).clone().with_clips(vec![Arc::new(clip)]))
            })
            .collect();
        let doc = (*loaded.document).clone().with_tracks(tracks);
        let path = dir.join(name);
        save_audio_fixture(&path, &doc, !metadata.is_empty());
        path
    };
    let plain = bake("plain.rizz", Passthrough::default());
    let printed = bake(
        "printed.rizz",
        Passthrough::from_json(r#"{"org.rizzdaw.forge-score":{}}"#.to_owned()),
    );
    for args in [
        &["--range", "2:2"][..],
        &["--track", "Bass", "--range", "2:2"],
    ] {
        let expected = read(&plain, args);
        assert!(expected["summary"]["sample_peak_dbfs"].as_f64().unwrap() > -80.);
        assert_eq!(read(&printed, args), expected);
    }
    let lead = dir.join("Lead.wav");
    let mut data = fs::read(&lead).unwrap();
    *data.last_mut().unwrap() ^= 1;
    fs::write(&lead, data).unwrap();
    let rejected = Command::new(cli)
        .arg("listen")
        .arg(printed)
        .args(["--track", "Bass", "--range", "1:1"])
        .output()
        .unwrap();
    assert!(!rejected.status.success() && rejected.stdout.is_empty());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("snapshot"));
}

#[test]
fn large_score_pages_mix_with_unpadded_odd_pcm24_without_changing_the_tap() {
    use rizz_core::{MediaRef, Passthrough};
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let dir = root.path().join("mixed");
    let cli = env!("CARGO_BIN_EXE_rizzdaw-cli");
    assert!(
        Command::new(cli)
            .arg("new-song")
            .arg(&dir)
            .args(["--bars", "2", "--bpm", "120"])
            .output()
            .unwrap()
            .status
            .success()
    );
    let loaded = open_project(&dir.join("Song.rizz"), &NoCodec).unwrap();
    // Same audible samples; a long silent suffix on the second source
    // exceeds the resident frame budget and requires checked paging.
    let bake = |name: &str, long: bool| {
        let mut doc = (*loaded.document).clone();
        let mut tracks = Vec::new();
        for (track_name, bits, frames) in [
            ("Bass", 24u16, 192001u32),
            ("Lead", 16, if long { 16_000_000 } else { 192000 }),
        ] {
            let track = loaded
                .document
                .tracks()
                .iter()
                .find(|t| t.name() == track_name)
                .unwrap();
            let clip = (*track.clips()[0])
                .clone()
                .with_passthrough(Passthrough::from_json(
                    if long && track_name == "Lead" {
                        r#"{"org.rizzdaw.forge-score":{}}"#
                    } else {
                        "{}"
                    }
                    .to_owned(),
                ));
            let file = format!("{name}-{track_name}.wav");
            let path = dir.join(&file);
            let width = bits / 8;
            let size = frames * u32::from(width);
            let mut bytes = Vec::with_capacity(44 + size as usize);
            bytes.extend_from_slice(b"RIFF");
            bytes.extend((36 + size).to_le_bytes());
            bytes.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
            bytes.extend(48000u32.to_le_bytes());
            bytes.extend((48000 * u32::from(width)).to_le_bytes());
            bytes.extend(width.to_le_bytes());
            bytes.extend(bits.to_le_bytes());
            bytes.extend_from_slice(b"data");
            bytes.extend(size.to_le_bytes());
            bytes.resize(44 + size as usize, 0);
            for (i, frame) in bytes[44..]
                .chunks_exact_mut(usize::from(width))
                .take(192000)
                .enumerate()
            {
                frame[usize::from(width) - 1] = if (i / 200) % 2 == 0 { 16 } else { 240 };
            }
            fs::write(&path, &bytes).unwrap();
            let media = MediaRef::new(
                clip.media(),
                path.to_string_lossy(),
                rizz_media::to_hex(&blake3::hash(&bytes)),
                1,
                48000,
                u64::from(frames),
            )
            .unwrap()
            .with_path_relative(Some(file));
            doc = doc.with_media(Arc::new(media));
            tracks.push(Arc::new((**track).clone().with_clips(vec![Arc::new(clip)])));
        }
        let path = dir.join(format!("{name}.rizz"));
        save_audio_fixture(&path, &doc.with_tracks(tracks), long);
        path
    };
    let plain = bake("resident", false);
    let mixed = bake("paged", true);
    let args = ["--track", "Bass", "--range", "2:2"];
    let reference = read(&plain, &args);
    assert!(reference["summary"]["sample_peak_dbfs"].as_f64().unwrap() > -80.);
    assert_eq!(read(&mixed, &args), reference);
    // Also verify bytes in a never-rendered page of the non-tapped source.
    use std::io::{Seek, SeekFrom, Write};
    let mut file = fs::OpenOptions::new()
        .write(true)
        .open(dir.join("paged-Lead.wav"))
        .unwrap();
    file.seek(SeekFrom::End(-1)).unwrap();
    file.write_all(&[1]).unwrap();
    drop(file);
    let rejected = Command::new(cli)
        .arg("listen")
        .arg(mixed)
        .args(args)
        .output()
        .unwrap();
    assert!(!rejected.status.success() && rejected.stdout.is_empty());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("snapshot"));
}

#[test]
fn project_track_follows_live_fader_and_keeps_absolute_bar_numbers() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let dir = root.path().join("fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .arg("new-song")
        .arg(&dir)
        .args(["--bars", "2", "--bpm", "120"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let path = dir.join("Song.rizz");
    let before = fs::read(&path).unwrap();
    let args = ["--track", "Bass", "--range", "2:2"];
    let original = read(&path, &args);
    assert_eq!(original["tap"], "track_post_fader");
    assert_eq!(original["track"], "Bass");
    assert_eq!(original["per_bar"][0]["bar"], 2);
    assert_eq!(original["per_beat"][3]["beat"], 4);
    assert_eq!(original["start_sample"], 96000);
    assert_eq!(fs::read(&path).unwrap(), before);
    let loaded = open_project(&path, &NoCodec).unwrap();
    let mut tracks = loaded.document.tracks().to_vec();
    let track = tracks.iter_mut().find(|t| t.name() == "Bass").unwrap();
    *track = Arc::new(
        (**track)
            .clone()
            .with_volume_db(Db::new(-24.).unwrap())
            .unwrap(),
    );
    let doc = (*loaded.document).clone().with_tracks(tracks);
    let quiet = dir.join("quiet.rizz");
    fs::write(
        &quiet,
        encode_rizz(&doc, &loaded.extensions, &NoCodec).unwrap(),
    )
    .unwrap();
    let adjusted = read(&quiet, &args);
    let peak = |v: &Value| v["summary"]["sample_peak_dbfs"].as_f64().unwrap();
    let gain = loaded
        .document
        .tracks()
        .iter()
        .find(|t| t.name() == "Bass")
        .unwrap()
        .volume_db()
        .get();
    assert!((peak(&original) - peak(&adjusted) - 24. - f64::from(gain)).abs() < 0.01);
    let mut tracks = doc.tracks().to_vec();
    let other = tracks.iter_mut().find(|t| t.name() != "Bass").unwrap();
    *other = Arc::new((**other).clone().with_name("Bass"));
    let ambiguous = dir.join("ambiguous.rizz");
    fs::write(
        &ambiguous,
        encode_rizz(
            &doc.clone().with_tracks(tracks),
            &loaded.extensions,
            &NoCodec,
        )
        .unwrap(),
    )
    .unwrap();
    for (file, invalid, diagnostic) in [
        (&path, ["--track", "missing"], "no track"),
        (&path, ["--range", "3:3"], "--range"),
        (&ambiguous, ["--track", "Bass"], "not unique"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .arg("listen")
            .arg(file)
            .args(invalid)
            .output()
            .unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains(diagnostic));
    }
    // Keep the WAV decodable, change only its last sample. A snapshot with
    // a stale content hash must not produce even a partial measurement.
    let bass = doc.tracks().iter().find(|t| t.name() == "Bass").unwrap();
    let media = &doc.media()[&bass.clips()[0].media()];
    let wav = dir.join(media.path_relative().unwrap());
    let mut bytes = fs::read(&wav).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(wav, bytes).unwrap();
    let refused = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .arg("listen")
        .arg(&path)
        .args(args)
        .output()
        .unwrap();
    assert!(!refused.status.success() && refused.stdout.is_empty());
}

#[test]
fn wav_mono_positive_rail_and_optional_grid() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let path = root.path().join("rails.wav");
    let mut out = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for v in [i16::MAX, i16::MIN]
        .into_iter()
        .chain(std::iter::repeat_n(0, 47998))
    {
        out.write_sample(v).unwrap();
    }
    out.finalize().unwrap();
    let report = read(&path, &[]);
    assert_eq!(report["tap"], "wav");
    assert!(report["grid_bpm"].is_null());
    assert!(report["per_beat"].as_array().unwrap().is_empty());
    assert_eq!(report["summary"]["clipped_samples"], 2);
    assert_eq!(report["summary"]["sample_peak_dbfs"], 0.0);
    // At 120 BPM a one-second file has two complete beats but no whole bar.
    let partial = read(&path, &["--bpm", "120"]);
    assert!(partial["per_bar"].as_array().unwrap().is_empty());
    assert_eq!(partial["per_beat"].as_array().unwrap().len(), 2);
    assert_eq!(partial["per_beat"][1]["bar"], 1);
    assert_eq!(partial["per_beat"][1]["beat"], 2);
}
