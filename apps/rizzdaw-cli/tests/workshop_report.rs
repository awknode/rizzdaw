//! A9 exercises the private process boundary, including dormant media that
//! the mix renderer would never request.
use rizz_core::{
    Clip, ClipId, DeviceId, DeviceKind, DeviceSlot, Document, MediaId, MediaRef, PluginInstanceId,
    ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
};
use rizz_persist::{NoCodec, encode_rizz};
use rizzdaw_cli::Staging;
use serde_json::{Value, json};
use std::{
    fs,
    process::{Command, Output},
    sync::Arc,
};

struct Song {
    root: Staging,
    doc: Document,
}

impl Song {
    fn new() -> Self {
        let root = Staging::new(&std::env::temp_dir()).unwrap();
        let dir = root.path().join("audio");
        fs::create_dir(&dir).unwrap();
        let file = dir.join("active.wav");
        let mut writer = hound::WavWriter::create(
            &file,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for i in 0..96000 {
            writer
                .write_sample((12000. * (f64::from(i) * std::f64::consts::TAU / 120.).sin()) as i16)
                .unwrap();
        }
        writer.finalize().unwrap();
        fs::copy(&file, dir.join("private.wav")).unwrap();
        let media = |relative: &str| {
            Arc::new(
                MediaRef::new(
                    MediaId::new(),
                    // Even a usable alternate absolute path cannot rescue a bad copy.
                    file.to_string_lossy(),
                    rizz_media::to_hex(&rizz_media::hash_file(&file).unwrap()),
                    1,
                    48000,
                    96000,
                )
                .unwrap()
                .with_path_relative(Some(relative.into())),
            )
        };
        let active = media("audio/active.wav");
        let clip = Clip::new(ClipId::new(), active.id(), Ticks::ZERO, Ticks::BAR).unwrap();
        let track =
            Track::new(TrackId::new(), "Lead", Rgb::new(10, 90, 100)).with_clip(Arc::new(clip));
        let doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Song",
            "2026-12-15T00:00:00Z",
            "0.9.0",
        ))
        .with_sample_rate_hint(48000)
        .with_media(active)
        .with_media(media("audio/private.wav"))
        .with_track(Arc::new(track));
        Self { root, doc }
    }

    fn save(&self, doc: &Document) -> String {
        let bytes = encode_rizz(doc, &Default::default(), &NoCodec).unwrap();
        fs::write(self.root.path().join("snapshot.rizz"), &bytes).unwrap();
        blake3::hash(&bytes).to_string()
    }

    fn call(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .current_dir(self.root.path())
            .args(args)
            .output()
            .unwrap()
    }

    #[track_caller]
    fn report(&self, revision: &str, extra: &[&str]) -> Value {
        let mut args = vec!["workshop-report", "snapshot.rizz", "--revision", revision];
        args.extend_from_slice(extra);
        let out = self.call(&args);
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "expected success for {args:?}: {out:?}"
        );
        assert!(out.stdout.len() <= 400 * 1024);
        assert_eq!(out.stdout.iter().filter(|&&b| b == b'\n').count(), 1);
        let text = std::str::from_utf8(&out.stdout).unwrap();
        assert!(!text.contains(".wav") && !text.contains("snapshot.rizz"));
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result["version"], 1);
        assert_eq!(result["ok"], true);
        assert_eq!(result["revision"], revision);
        result["report"].clone()
    }

    #[track_caller]
    fn refuses(&self, flags: &[&str]) {
        let mut args = vec!["workshop-report", "snapshot.rizz"];
        args.extend_from_slice(flags);
        let out = self.call(&args);
        assert!(
            !out.status.success() && out.stdout.is_empty() && out.stderr.is_empty(),
            "expected silent refusal for {args:?}: {out:?}"
        );
    }
}

#[test]
fn pinned_master_track_and_bundled_critique_are_real_and_read_only() {
    let song = Song::new();
    let rev = song.save(&song.doc);
    let master = song.report(&rev, &[]);
    assert_eq!(master["tap"], "master");
    assert_eq!(master["start_sample"], 0);
    assert_eq!(master["end_sample"], 96000);
    assert!(master["summary"]["sample_peak_dbfs"].as_f64().unwrap() > -30.);
    assert_eq!(master["per_beat"].as_array().unwrap().len(), 4);
    let track = song.report(&rev, &["--range", "1:1", "--track", "Lead"]);
    assert_eq!(track["tap"], "track_post_fader");
    let local = song.call(&[
        "listen",
        "snapshot.rizz",
        "--range",
        "1:1",
        "--track",
        "Lead",
    ]);
    assert!(local.status.success());
    let mut expected: Value = serde_json::from_slice(&local.stdout).unwrap();
    assert!(
        !expected
            .as_object_mut()
            .unwrap()
            .remove("frames")
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(track, expected);
    let shadow = song.root.path().join("examples/styles/minimal");
    fs::create_dir_all(&shadow).unwrap();
    fs::write(shadow.join("style.json"), b"invalid").unwrap();
    let critique = song.report(&rev, &["--style", "minimal", "--range", "1:1"]);
    assert_eq!(critique["style"], "Glass Orchard");
    assert!(
        critique["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["id"] == "section_activity.1" && f["severity"] == "ok")
    );
    assert_eq!(
        rizz_media::hash_file(&song.root.path().join("snapshot.rizz"))
            .unwrap()
            .to_string(),
        rev
    );
}

#[test]
fn enabled_forge_is_reviewed_as_its_compatibility_print() {
    let song = Song::new();
    let root = song.root.path();
    let mut input =
        rizz_persist::project::to_json_value(&song.doc, &Default::default(), &NoCodec).unwrap();
    input["project"]["tracks"][0]["clips"][0]["org.rizzdaw.pattern"] = json!({
        "version":1,"instrument":"synth","midi":{
            "version":1,"bars":1,"step":240,"root":0,"scale":"Major","tone":"Silk",
            "notes":[{"key":60,"start":0,"duration":1920,"velocity":90}]}
    });
    fs::write(root.join("input.rizz.json"), input.to_string()).unwrap();
    let recipe =
        json!({"version":1,"actions":[{"op":"forge","track":"Lead","preset":"Crosswalk"}]});
    fs::write(root.join("recipe.json"), recipe.to_string()).unwrap();
    let applied = song.call(&["apply", "input.rizz.json", "recipe.json", "snapshot.rizz"]);
    assert!(applied.status.success(), "{applied:?}");

    let path = root.join("snapshot.rizz");
    let bytes = fs::read(&path).unwrap();
    let rev = blake3::hash(&bytes).to_string();
    let loaded = rizz_persist::decode_any(&bytes, &NoCodec).unwrap();
    let track = &loaded.document.tracks()[0];
    assert!(track.native_instrument().is_none());
    let fields: Value = serde_json::from_str(track.passthrough().as_json().unwrap()).unwrap();
    assert_eq!(fields["org.rizzdaw.forge"]["enabled"], true);
    assert_eq!(fields["org.rizzdaw.forge"]["patch"]["preset"], "Crosswalk");
    let print = &loaded.document.media()[&track.clips()[0].media()];
    let wav = root.join(print.path_relative().unwrap());
    assert_ne!(wav, root.join("audio/active.wav"));

    // The review reader uses BuiltinParamCodec. Compare with the same WAV
    // and mixer after removing the opaque instrument from a control project.
    let listen = ["--track", "Lead", "--range", "1:1"];
    let style = ["--style", "minimal", "--range", "1:1"];
    let heard = song.report(&rev, &listen);
    assert!(heard["summary"]["sample_peak_dbfs"].as_f64().unwrap() > -60.);
    let mut critique = song.report(&rev, &style);
    assert_eq!(critique["range"], json!({"first_bar":1,"last_bar":1}));
    // Forge reserves 30 seconds after note-off, beyond minimal's four bars.
    song.refuses(&["--revision", &rev, "--style", "minimal"]);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let plain = (**track).clone().with_passthrough(Default::default());
    let control = (*loaded.document)
        .clone()
        .with_tracks(vec![Arc::new(plain)]);
    let plain_rev = song.save(&control);
    assert_ne!(rev, plain_rev);
    assert_eq!(heard, song.report(&plain_rev, &listen));
    let control = song.report(&plain_rev, &style);
    // Revision-aware critique also pins the snapshot inside the report.
    if let Some(pin) = critique.get_mut("revision") {
        assert_eq!(pin.as_str(), Some(rev.as_str()));
        *pin = json!(plain_rev);
    }
    assert_eq!(critique, control);

    fs::write(path, bytes).unwrap();
    fs::remove_file(wav).unwrap();
    for request in [listen, style] {
        let mut flags = vec!["--revision", rev.as_str()];
        flags.extend(request);
        song.refuses(&flags);
    }
}

#[test]
fn critique_requires_the_whole_range_inside_one_arrangement() {
    let song = Song::new();
    let media = song.doc.tracks()[0].clips()[0].media();
    let part = |name| {
        let clips = (0..8)
            .map(|bar| {
                Arc::new(
                    Clip::new(ClipId::new(), media, Ticks(bar * Ticks::BAR.0), Ticks::BAR).unwrap(),
                )
            })
            .collect();
        Arc::new(Track::new(TrackId::new(), name, Rgb::new(1, 2, 3)).with_clips(clips))
    };
    let doc = song
        .doc
        .clone()
        .with_tracks(vec![part("lead"), part("bass")]);
    let rev = song.save(&doc);
    let critique = song.report(&rev, &["--style", "minimal", "--range", "1:4"]);
    assert_eq!(critique["range"]["last_bar"], 4);
    song.refuses(&["--revision", &rev, "--style", "minimal"]);
    for range in ["1:8", "5:8"] {
        song.refuses(&["--revision", &rev, "--style", "minimal", "--range", range]);
    }
    assert_eq!(
        song.report(&rev, &["--range", "5:8"])["per_bar"][0]["bar"],
        5
    );
}

#[test]
fn same_size_changed_nested_asset_including_unused_is_fatal() {
    let song = Song::new();
    let rev = song.save(&song.doc);
    for name in ["private.wav", "active.wav"] {
        let path = song.root.path().join("audio").join(name);
        let mut data = fs::read(&path).unwrap();
        let last = data.len() - 1;
        data[last] ^= 1;
        fs::write(&path, &data).unwrap();
        song.refuses(&["--revision", &rev]);
        song.refuses(&["--revision", &rev, "--style", "minimal"]);
        data[last] ^= 1;
        fs::write(&path, data).unwrap();
    }
    fs::remove_file(song.root.path().join("audio/private.wav")).unwrap();
    song.refuses(&["--revision", &rev]);
}

#[test]
fn revision_options_and_unresolved_taps_fail_closed() {
    let song = Song::new();
    let rev = song.save(&song.doc);
    song.refuses(&[]);
    song.refuses(&["--revision", &"0".repeat(64)]);
    song.refuses(&["--revision", &rev.to_ascii_uppercase()]);
    song.refuses(&["--revision", &rev[..63]]);
    for flags in [
        vec!["--revision", rev.as_str()],
        vec!["--range", "0:1"],
        vec!["--range", "1:2"],
        vec!["--range", "1:1", "--range", "1:1"],
        vec!["--track", "Absent"],
        vec!["--track", "Lead", "--style", "minimal"],
        vec!["--style", "minimal", "--style", "minimal"],
        vec!["--style", "examples/styles/minimal"],
        vec!["--style", "../minimal"],
        vec!["--style"],
        vec!["--bpm", "120"],
    ] {
        let mut args = vec!["--revision", rev.as_str()];
        args.extend(flags);
        song.refuses(&args);
    }
    let extra = Track::new(TrackId::new(), "LEAD", Rgb::new(1, 2, 3));
    let changed = song.save(&song.doc.clone().with_track(Arc::new(extra)));
    song.refuses(&["--revision", &rev]);
    song.refuses(&["--revision", &changed, "--style", "minimal"]);
}

#[test]
fn bypassed_external_slots_and_deep_media_are_refused() {
    let song = Song::new();
    let plugin = Arc::new(
        DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Clap {
                instance: PluginInstanceId::new(),
                plugin_id: "external-test".into(),
                plugin_name: "private".into(),
                state: None,
            },
        )
        .with_enabled(false),
    );
    let master = (**song.doc.master())
        .clone()
        .with_devices(vec![plugin.clone()]);
    let track = (*song.doc.tracks()[0]).clone().with_devices(vec![plugin]);
    for doc in [
        song.doc.clone().with_master(Arc::new(master)),
        song.doc.clone().with_tracks(vec![Arc::new(track)]),
    ] {
        let rev = song.save(&doc);
        song.refuses(&["--revision", &rev]);
    }
    let dir = song.root.path().join("audio");
    fs::create_dir(dir.join("deep")).unwrap();
    fs::copy(dir.join("active.wav"), dir.join("deep/valid.wav")).unwrap();
    let entry = song.doc.media().values().next().unwrap();
    for name in [
        None,
        Some("audio/deep/valid.wav"),
        Some("audio/../audio/active.wav"),
    ] {
        let updated = (**entry)
            .clone()
            .with_path_relative(name.map(str::to_owned));
        let rev = song.save(&song.doc.clone().with_media(Arc::new(updated)));
        song.refuses(&["--revision", &rev]);
    }
}

#[cfg(unix)]
#[test]
fn identical_bytes_via_linked_directory_are_refused() {
    let song = Song::new();
    let rev = song.save(&song.doc);
    let dir = song.root.path().join("audio");
    fs::rename(&dir, song.root.path().join("other")).unwrap();
    std::os::unix::fs::symlink("other", dir).unwrap();
    song.refuses(&["--revision", &rev]);
}
