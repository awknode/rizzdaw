//! Collect and Save (R-FILE-05), media paths (R-MEDIA-02 persistence part),
//! and `.rizzpreset` round trips (R-FILE-06).

mod common;

use std::path::Path;
use std::sync::Arc;

use common::{TempDir, TestCodec, hash_hex, sample_document};
use rizz_core::document::{Blob, MediaRef};
use rizz_core::{
    BuiltinKind, Clip, ClipId, DeviceId, DeviceKind, DeviceSlot, Document, MediaId, ParamValues,
    PluginInstanceId, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
};
use rizz_persist::collect::CollectError;
use rizz_persist::paths::{
    MediaLocation, RelocateCheck, check_relocated, relocate_media, resolve_media,
    resolve_verified_media, with_relative_paths, with_verified_media_paths,
};
use rizz_persist::preset::PresetApplyError;
use rizz_persist::{
    Extensions, NoCodec, Preset, SaveOptions, collect_and_save, open_project, save_atomic,
};

fn media(id: u128, path: &Path, content: &[u8]) -> MediaRef {
    std::fs::write(path, content).unwrap();
    MediaRef::new(
        MediaId::from_u128(id),
        path.to_string_lossy().into_owned(),
        hash_hex(content),
        1,
        48_000,
        content.len() as u64,
    )
    .unwrap()
}

fn doc_with_media(refs: Vec<MediaRef>) -> Document {
    let mut doc = Document::new(ProjectMeta::new(
        ProjectId::from_u128(common::id(900)),
        "Collect",
        "2026-12-11T10:00:00Z",
        "0.1.0",
    ));
    let mut clips = Vec::new();
    for (i, m) in refs.into_iter().enumerate() {
        clips.push(Arc::new(
            Clip::new(
                ClipId::from_u128(common::id(800 + i as u128)),
                m.id(),
                Ticks(i as i64 * 960),
                Ticks(960),
            )
            .unwrap(),
        ));
        doc = doc.with_media(Arc::new(m));
    }
    doc.with_track(Arc::new(
        Track::new(TrackId::from_u128(common::id(700)), "T", Rgb::new(9, 9, 9)).with_clips(clips),
    ))
}

#[test]
fn collect_and_save_copies_and_rewrites() {
    let src = TempDir::new("src");
    let a = TempDir::new("srca");
    let b = TempDir::new("srcb");
    let proj = TempDir::new("proj");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    let m1 = media(common::id(1), &src.join("kick.wav"), b"kick-data");
    // Same file name, different content, different folders → name collision.
    let m2 = media(common::id(2), &a.join("snare.wav"), b"snare-A");
    let m3 = media(common::id(3), &b.join("snare.wav"), b"snare-B");
    // Same content as m2 under the same name → reuses the copy.
    let m4 = media(
        common::id(4),
        &src.join("sub").join("snare.wav"),
        b"snare-A",
    );
    let doc = doc_with_media(vec![m1, m2, m3, m4]);

    let project_file = proj.join("My Song.rizz");
    let (out, report) = collect_and_save(
        &doc,
        &Extensions::default(),
        &TestCodec,
        &project_file,
        None,
        &SaveOptions::default(),
    )
    .unwrap();

    let media_dir = proj.join("My Song Media");
    assert!(media_dir.is_dir());
    assert_eq!(
        common::dir_entries(&media_dir),
        vec!["kick.wav", "snare (2).wav", "snare.wav"]
    );
    assert_eq!(report.copied.len(), 3);
    assert_eq!(report.already_present.len(), 1);
    assert!(report.hash_mismatches.is_empty());
    assert_eq!(
        std::fs::read(media_dir.join("snare (2).wav")).unwrap(),
        b"snare-B"
    );

    let rel = |n: u128| {
        out.media()[&MediaId::from_u128(common::id(n))]
            .path_relative()
            .unwrap()
            .to_owned()
    };
    assert_eq!(rel(1), "My Song Media/kick.wav");
    assert_eq!(rel(2), "My Song Media/snare.wav");
    assert_eq!(rel(3), "My Song Media/snare (2).wav");
    assert_eq!(rel(4), "My Song Media/snare.wav");
    for m in out.media().values() {
        let abs = Path::new(m.path_absolute());
        assert!(abs.is_absolute(), "{abs:?}");
        assert!(abs.is_file());
    }
    // Everything else is unchanged.
    assert_eq!(out.tracks(), doc.tracks());

    // The saved project reloads with the rewritten references, and its media
    // resolve through the relative path even after the originals vanish and
    // the project folder moves.
    let loaded = open_project(&project_file, &TestCodec).unwrap();
    assert_eq!(*loaded.document, *out);
    drop((src, a, b));
    let moved = TempDir::new("moved");
    let moved_file = moved.join("My Song.rizz");
    std::fs::rename(&project_file, &moved_file).unwrap();
    std::fs::rename(&media_dir, moved.join("My Song Media")).unwrap();
    for m in loaded.document.media().values() {
        assert!(matches!(
            resolve_media(m, Some(&moved_file)),
            MediaLocation::Relative(_)
        ));
    }
}

#[test]
fn collect_twice_is_idempotent() {
    let src = TempDir::new("src2");
    let proj = TempDir::new("proj2");
    let doc = doc_with_media(vec![media(common::id(1), &src.join("a.wav"), b"aaa")]);
    let pf = proj.join("P.rizz");
    let (out, _) = collect_and_save(
        &doc,
        &Extensions::default(),
        &NoCodec,
        &pf,
        None,
        &SaveOptions::default(),
    )
    .unwrap();
    let (out2, report2) = collect_and_save(
        &out,
        &Extensions::default(),
        &NoCodec,
        &pf,
        Some(&pf),
        &SaveOptions::default(),
    )
    .unwrap();
    assert!(report2.copied.is_empty());
    assert_eq!(report2.already_present.len(), 1);
    assert_eq!(common::dir_entries(&proj.join("P Media")), vec!["a.wav"]);
    assert_eq!(
        out2.media().values().next().unwrap().path_relative(),
        Some("P Media/a.wav")
    );
}

#[test]
fn collect_with_missing_media_writes_nothing() {
    let src = TempDir::new("src3");
    let proj = TempDir::new("proj3");
    let m = media(common::id(1), &src.join("gone.wav"), b"x");
    std::fs::remove_file(src.join("gone.wav")).unwrap();
    let doc = doc_with_media(vec![m]);
    let err = collect_and_save(
        &doc,
        &Extensions::default(),
        &NoCodec,
        &proj.join("P.rizz"),
        None,
        &SaveOptions::default(),
    )
    .unwrap_err();
    assert!(matches!(err, CollectError::MissingMedia { .. }));
    assert!(common::dir_entries(proj.path()).is_empty());
}

#[test]
fn collect_rejects_hash_mismatch_before_any_copy_or_replacement() {
    let src = TempDir::new("src4");
    let proj = TempDir::new("proj4");
    let m = media(common::id(2), &src.join("a.wav"), b"original");
    std::fs::write(src.join("a.wav"), b"changed!").unwrap();
    let doc = doc_with_media(vec![
        media(common::id(1), &src.join("good.wav"), b"valid"),
        m,
    ]);
    let target = proj.join("P.rizz");
    save_atomic(
        &target,
        &sample_document(),
        &Extensions::default(),
        &TestCodec,
        &SaveOptions::default(),
    )
    .unwrap();
    let old = std::fs::read(&target).unwrap();
    let err = collect_and_save(
        &doc,
        &Extensions::default(),
        &NoCodec,
        &target,
        None,
        &SaveOptions::default(),
    )
    .unwrap_err();
    assert!(
        matches!(err, CollectError::HashMismatch { id, .. } if id == MediaId::from_u128(common::id(2)))
    );
    assert!(err.to_string().contains("a.wav"));
    assert_eq!(std::fs::read(&target).unwrap(), old);
    assert_eq!(common::dir_entries(proj.path()), ["P.rizz"]);
    assert_eq!(std::fs::read(src.join("a.wav")).unwrap(), b"changed!");
}

#[test]
fn moved_relative_media_wins_over_changed_absolute_on_save_and_save_as() {
    let old = TempDir::new("before");
    let moved = TempDir::new("after");
    let export = TempDir::new("export");
    let original = old.join("a.wav");
    let reference =
        media(common::id(1), &original, b"original").with_path_relative(Some("a.wav".into()));
    let id = reference.id();
    let doc = doc_with_media(vec![reference]);
    let source = moved.join("Song.rizz");
    let ext = Extensions::default();
    let opts = SaveOptions::default();
    save_atomic(&old.join("Song.rizz"), &doc, &ext, &NoCodec, &opts).unwrap();
    std::fs::rename(old.join("Song.rizz"), &source).unwrap();
    std::fs::rename(&original, moved.join("a.wav")).unwrap();
    std::fs::write(&original, b"different").unwrap();
    let loaded = open_project(&source, &NoCodec).unwrap();
    let verified = with_verified_media_paths(&loaded.document, Some(&source));
    for target in [source.clone(), export.join("Copy.rizz")] {
        let updated = with_relative_paths(&verified, &target);
        save_atomic(&target, &updated, &loaded.extensions, &NoCodec, &opts).unwrap();
        let roundtrip = open_project(&target, &NoCodec).unwrap();
        let m = &roundtrip.document.media()[&id];
        assert_eq!(Path::new(m.path_absolute()), moved.join("a.wav"));
        assert!(matches!(
            resolve_verified_media(m, Some(&target)),
            Ok(MediaLocation::Relative(_))
        ));
    }
    // Inverse: if the relative file changed, Collect must verify and use the absolute fallback.
    std::fs::write(&original, b"original").unwrap();
    std::fs::write(moved.join("a.wav"), b"other").unwrap();
    let (out, _) = collect_and_save(
        &doc,
        &ext,
        &NoCodec,
        &export.join("Copy.rizz"),
        Some(&source),
        &opts,
    )
    .unwrap();
    assert_eq!(
        std::fs::read(out.media()[&id].path_absolute()).unwrap(),
        b"original"
    );
}

#[test]
fn final_media_check_catches_changed_copy_and_reused_file() {
    // ParamCodec is invoked while serializing the project, after copying.
    struct ChangeCopy(std::path::PathBuf);
    impl rizz_persist::ParamCodec for ChangeCopy {
        fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
            std::fs::write(&self.0, b"changed after copy").unwrap();
            rizz_persist::ParamCodec::choices(&TestCodec, ty, key)
        }
    }
    let src = TempDir::new("copy-src");
    let proj = TempDir::new("copy-proj");
    let mut doc = sample_document();
    for m in sample_document().media().values() {
        let (filename, bytes) = if m.channels() == 2 {
            ("kick.wav", b"kick".as_slice())
        } else {
            ("pad.flac", b"pad".as_slice())
        };
        let p = src.join(filename);
        std::fs::write(&p, bytes).unwrap();
        doc = relocate_media(&doc, m.id(), &p, None);
    }
    let target = proj.join("Song.rizz");
    std::fs::write(&target, b"existing").unwrap();
    let copy = proj.join("Song Media/kick.wav");
    for reuse in [false, true] {
        if reuse {
            std::fs::write(&copy, b"kick").unwrap();
        }
        let error = collect_and_save(
            &doc,
            &Extensions::default(),
            &ChangeCopy(copy.clone()),
            &target,
            None,
            &SaveOptions::default(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("hash mismatch"), "{error}");
        assert_eq!(std::fs::read(&target).unwrap(), b"existing");
        assert_eq!(
            common::dir_entries(proj.path()),
            ["Song Media", "Song.rizz"]
        );
        assert_eq!(std::fs::read(src.join("kick.wav")).unwrap(), b"kick");
    }

    // A competing write can also finish while Collect waits for the
    // destination lock. Change the file at the guard's handoff point.
    std::fs::write(&copy, b"kick").unwrap();
    let error = rizz_persist::collect::collect_and_save_guarded(
        &doc,
        &Extensions::default(),
        &TestCodec,
        &target,
        None,
        &SaveOptions::default(),
        |_| {
            std::fs::write(&copy, b"changed during lock acquisition").unwrap();
            true
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("hash mismatch"), "{error}");
    assert_eq!(std::fs::read(&target).unwrap(), b"existing");
    assert_eq!(
        common::dir_entries(proj.path()),
        ["Song Media", "Song.rizz"]
    );
}

/// R-MEDIA-02 persistence part: move a file, reload, locate it (hash check).
#[test]
fn relocate_missing_media() {
    let src = TempDir::new("reloc");
    let proj = TempDir::new("relocproj");
    let doc = doc_with_media(vec![media(common::id(1), &src.join("a.wav"), b"abc")]);
    let pf = proj.join("R.rizz");
    let doc = with_relative_paths(&doc, &pf);
    save_atomic(
        &pf,
        &doc,
        &Extensions::default(),
        &NoCodec,
        &SaveOptions::default(),
    )
    .unwrap();

    let new_place = src.join("moved.wav");
    std::fs::rename(src.join("a.wav"), &new_place).unwrap();
    let loaded = open_project(&pf, &NoCodec).unwrap();
    let m = loaded.document.media().values().next().unwrap().clone();
    assert_eq!(resolve_media(&m, Some(&pf)), MediaLocation::Missing);
    assert_eq!(
        check_relocated(&m, &new_place).unwrap(),
        RelocateCheck::Match
    );
    std::fs::write(src.join("other.wav"), b"zzz").unwrap();
    assert!(matches!(
        check_relocated(&m, &src.join("other.wav")).unwrap(),
        RelocateCheck::Mismatch { .. }
    ));
    let fixed = relocate_media(&loaded.document, m.id(), &new_place, Some(&pf));
    let fm = fixed.media().values().next().unwrap();
    assert_eq!(fm.path_absolute(), new_place.to_string_lossy());
    assert!(matches!(
        resolve_media(fm, Some(&pf)),
        MediaLocation::Relative(_)
    ));
}

// ---------------------------------------------------------------------------
// Presets (§5.3, R-FILE-06)
// ---------------------------------------------------------------------------

#[test]
fn builtin_preset_round_trip() {
    let dir = TempDir::new("preset");
    let slot = DeviceSlot::new(
        DeviceId::from_u128(1),
        DeviceKind::Builtin(BuiltinKind::Filter),
    )
    .with_params(ParamValues::new().with("mode", 3.0).with("freq_hz", 440.0));
    let preset = Preset::from_device(&slot, "Notch 440");
    let path = dir.join("notch.rizzpreset");
    preset.write_file(&path, &TestCodec).unwrap();

    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(v["rizz"], "preset");
    assert_eq!(v["schema_version"], 1);
    assert_eq!(v["device_type"], "builtin.filter");
    assert_eq!(v["name"], "Notch 440");
    assert_eq!(v["params"]["mode"], "notch");
    assert!(v.get("plugin_id").is_none());
    assert!(v.get("state_b64").is_none());

    let (back, warnings) = Preset::read_file(&path, &TestCodec).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(back, preset);

    // Apply to another filter: params replaced, id/enabled kept.
    let target = DeviceSlot::new(
        DeviceId::from_u128(2),
        DeviceKind::Builtin(BuiltinKind::Filter),
    )
    .with_enabled(false);
    let applied = back.apply_to(&target).unwrap();
    assert_eq!(applied.id(), DeviceId::from_u128(2));
    assert!(!applied.enabled());
    assert_eq!(applied.params(), slot.params());
    // Wrong device type is refused.
    let comp = DeviceSlot::new(
        DeviceId::from_u128(3),
        DeviceKind::Builtin(BuiltinKind::Compressor),
    );
    assert!(matches!(
        back.apply_to(&comp),
        Err(PresetApplyError::Mismatch { .. })
    ));
}

#[test]
fn clap_preset_round_trip() {
    let slot = DeviceSlot::new(
        DeviceId::from_u128(1),
        DeviceKind::Clap {
            plugin_id: "com.example.gain".into(),
            plugin_name: "Example Gain".into(),
            instance: PluginInstanceId::from_u128(5),
            state: Some(Blob::new(vec![9u8, 8, 7])),
        },
    );
    let preset = Preset::from_device(&slot, "Loud");
    let bytes = preset.to_json(&NoCodec).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["device_type"], "clap");
    assert_eq!(v["plugin_id"], "com.example.gain");
    assert_eq!(v["state_b64"], "CQgH");
    let (back, _) = Preset::from_json(&bytes, &NoCodec).unwrap();
    assert_eq!(back, preset);

    let other_instance = DeviceSlot::new(
        DeviceId::from_u128(2),
        DeviceKind::Clap {
            plugin_id: "com.example.gain".into(),
            plugin_name: "Example Gain".into(),
            instance: PluginInstanceId::from_u128(6),
            state: None,
        },
    );
    let applied = back.apply_to(&other_instance).unwrap();
    let DeviceKind::Clap {
        instance, state, ..
    } = applied.kind()
    else {
        panic!()
    };
    assert_eq!(*instance, PluginInstanceId::from_u128(6));
    assert_eq!(state.as_ref().unwrap().as_bytes(), &[9, 8, 7]);

    let different_plugin = DeviceSlot::new(
        DeviceId::from_u128(3),
        DeviceKind::Clap {
            plugin_id: "com.other".into(),
            plugin_name: String::new(),
            instance: PluginInstanceId::from_u128(7),
            state: None,
        },
    );
    assert!(back.apply_to(&different_plugin).is_err());
}

#[test]
fn preset_unknown_fields_and_errors() {
    let text = br#"{"rizz":"preset","schema_version":1,"device_type":"builtin.compressor",
        "name":"Glue","params":{"ratio":2.0,"knee":"soft"},"author":"me"}"#;
    let (p, warnings) = Preset::from_json(text, &NoCodec).unwrap();
    assert_eq!(warnings.len(), 1);
    assert_eq!(p.params.as_ref().unwrap().get("ratio"), Some(2.0));
    let out: serde_json::Value = serde_json::from_slice(&p.to_json(&NoCodec).unwrap()).unwrap();
    assert_eq!(out["author"], "me");
    assert_eq!(out["params"]["knee"], "soft");

    for bad in [
        &br#"{"rizz":"project","schema_version":1,"device_type":"clap","name":"x"}"#[..],
        br#"{"rizz":"preset","schema_version":9,"device_type":"builtin.filter","name":"x"}"#,
        br#"{"rizz":"preset","schema_version":1,"device_type":"builtin.future_effect","name":"x"}"#,
        br#"{"rizz":"preset","schema_version":1,"device_type":"clap","name":"x"}"#,
        b"nope",
    ] {
        assert!(Preset::from_json(bad, &NoCodec).is_err());
    }
}

#[test]
fn sample_document_relative_paths() {
    let doc = sample_document();
    let pf = if cfg!(windows) {
        Path::new(r"C:\audio\proj\song.rizz")
    } else {
        Path::new("/audio/proj/song.rizz")
    };
    let out = with_relative_paths(&doc, pf);
    for m in out.media().values() {
        if cfg!(windows) {
            assert!(m.path_relative().unwrap().starts_with("../"));
        }
    }
}
