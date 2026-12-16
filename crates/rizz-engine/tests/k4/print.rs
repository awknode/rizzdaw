//! Project an unkeyed source before CR-014 binding. Once a key exists,
//! only verify the original score. A different source needs its own print.
use super::common::{BAR, Proj, SR, clip, track};
use super::{pattern, project_v1, resolve};
use rizz_core::{
    Clip, DeviceId, Document, MediaId, MediaRef, NativeInstrumentSlot, Passthrough, Track,
};
use rizz_engine::{
    forge_patch::RecipeBanks,
    forge_print::{BoundSource, Inputs},
    forge_score::KEY,
};
use rizz_persist::{Extensions, NoCodec, ParamCodec, SaveOptions, open_project, save_atomic};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

const LIVE: &str = "org.rizzdaw.pattern";

struct Directory(PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// This fixture has no external inputs, automation or local motion.
fn bind(slot: &NativeInstrumentSlot) -> std::io::Result<BoundSource<'_>> {
    let inputs = Inputs {
        patch: serde_json::from_str(&slot.patch_json)?,
        automation: json!([]),
        macros: json!({}),
        modulators: json!([]),
        upstream: json!([]),
    };
    BoundSource::from_catalog(slot, inputs, &mut RecipeBanks::default())
}

struct Verified;
impl ParamCodec for Verified {
    fn choices(&self, _: &str, _: &str) -> Option<&'static [&'static str]> {
        None
    }

    fn accepts_forge(&self, doc: &Document, track: &Track, slot: &NativeInstrumentSlot) -> bool {
        let [print] = track.clips() else { return false };
        let Some(media) = doc.media().get(&print.media()) else {
            return false;
        };
        bind(slot)
            .and_then(|source| {
                source.verify(
                    doc,
                    track.id(),
                    SR,
                    media.id(),
                    media.path_absolute().as_ref(),
                )
            })
            .is_ok()
    }
}

fn refuse_replacement(path: &Path, candidate: &Document) {
    let previous = fs::read(path).unwrap();
    let refusal = save_atomic(
        path,
        candidate,
        &Extensions::default(),
        &Verified,
        &SaveOptions::default(),
    )
    .unwrap_err();
    assert_eq!(refusal.step, rizz_persist::SaveStep::Serialize);
    assert_eq!(refusal.cleanup_error, None);
    assert_eq!(fs::read(path).unwrap(), previous);
}

#[test]
fn project_before_binding_and_refuse_an_in_place_score_rewrite() {
    let mut p = Proj::new();
    let media = p.add_media_native(vec![vec![]], SR, 96_000);
    let original = clip(media, 0, BAR);
    let source = |recipe: &Value| {
        let extra = json!({(LIVE):recipe,"fixture.vendor":{"keep":true}});
        original
            .clone()
            .with_passthrough(Passthrough::from_json(extra.to_string()))
    };
    let slot = NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled: true,
        patch_json: json!({"version":1,"set":{"osc1.table":"Basic","osc1.level":0.45}}).to_string(),
    };
    let dir = std::env::temp_dir().join(format!("k4-print-{}", MediaId::new()));
    fs::create_dir(&dir).unwrap();
    let dir = Directory(dir);
    let wav = dir.0.join("canonical.wav");
    let input = pattern(r#"{"preset":"N\u006fva","patch":{"cutoff":0}}"#);
    let unkeyed = project_v1::unexpressed(input.as_bytes(), resolve)
        .unwrap()
        .unwrap();
    let projected: Value = serde_json::from_str(&unkeyed).unwrap();
    let legacy = json!({"version":1,"instrument":"synth","midi":{
        "version":1,"tone":{"preset":"Nova","patch":{"cutoff":0}},
        "bars":1,"step":240,"root":0,"scale":"Minor",
        "notes":[{"start":0,"duration":960,"key":60,"velocity":100}]}});
    let v1 = bind(&slot)
        .unwrap()
        .preflight(&p.doc, &[source(&legacy)], SR, &Default::default())
        .unwrap();
    let (plan, hash) = bind(&slot)
        .unwrap()
        .publish(
            &p.doc,
            &[source(&projected)],
            SR,
            &Default::default(),
            &wav,
            &mut (),
        )
        .unwrap();
    assert_eq!(plan.score(), v1.score());
    assert_eq!(plan.score()["clips"][0]["passthrough"][LIVE], legacy);
    assert_eq!(plan.render_key(), v1.render_key());
    assert_eq!(plan.notes().len(), 1);
    assert_eq!((plan.notes()[0].start, plan.notes()[0].off), (0, 24_000));
    v1.verify(&wav, plan.render_key(), &hash).unwrap();
    assert!(
        hound::WavReader::open(&wav)
            .unwrap()
            .samples::<f32>()
            .take(48_000)
            .any(|s| s.unwrap().abs() > 0.001)
    );

    let backing = MediaId::new();
    let reference = MediaRef::new(
        backing,
        wav.to_str().unwrap(),
        hash.clone(),
        2,
        SR,
        plan.span().frames as u64,
    )
    .unwrap();
    let doc = p.doc.with_media(Arc::new(reference));
    let base = track(vec![]).with_native_instrument(Some(slot.clone()));
    let wrapper = clip(backing, 0, plan.span().ticks.get());
    let wrapped = |score: &Value| {
        let fields = Passthrough::from_json(json!({(KEY):score}).to_string());
        let print = wrapper.clone().with_passthrough(fields);
        doc.clone()
            .with_track(Arc::new(base.clone().with_clip(Arc::new(print))))
    };
    let valid = wrapped(plan.score());
    for name in ["saved.rizz", "saved.rizz.json"] {
        let path = dir.0.join(name);
        save_atomic(
            &path,
            &valid,
            &Extensions::default(),
            &Verified,
            &SaveOptions::default(),
        )
        .unwrap();
        let passive = open_project(&path, &NoCodec).unwrap();
        let track = passive.document.track(base.id()).unwrap();
        assert!(track.native_instrument().is_none());
        assert_eq!(track.clips()[0].media(), backing);
        let trusted = open_project(&path, &Verified).unwrap();
        assert_eq!(
            trusted
                .document
                .track(base.id())
                .unwrap()
                .native_instrument(),
            Some(&slot)
        );
        assert!(
            bind(&slot)
                .unwrap()
                .verify(&trusted.document, base.id(), SR, backing, &wav)
                .unwrap()
                .is_some()
        );
    }

    // Same source ID and old key. A well-formed future recipe or an
    // unexpressed v2 nested inside the score is not an unkeyed import.
    let mut changed = legacy.clone();
    changed["midi"]["notes"][0]["key"] = json!(67);
    for recipe in [
        json!({"version":3}),
        serde_json::from_str(&input).unwrap(),
        changed.clone(),
    ] {
        let mut stale = plan.score().clone();
        stale["clips"][0]["passthrough"][LIVE] = recipe;
        let rejected = wrapped(&stale);
        assert!(
            bind(&slot)
                .unwrap()
                .verify(&rejected, base.id(), SR, backing, &wav)
                .is_err()
        );
        for name in ["saved.rizz", "saved.rizz.json"] {
            refuse_replacement(&dir.0.join(name), &rejected);
        }
    }

    // Never overwrite the last usable backing, even when the replacement
    // has the same duration and would fit the original wrapper.
    let collision = bind(&slot).unwrap().publish(
        &doc,
        &[source(&changed)],
        SR,
        &Default::default(),
        &wav,
        &mut (),
    );
    assert!(matches!(collision, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists));
    plan.verify(&wav, plan.render_key(), &hash).unwrap();
    let other = dir.0.join("edited.wav");
    let (fresh, edited) = bind(&slot)
        .unwrap()
        .publish(
            &doc,
            &[source(&changed)],
            SR,
            &Default::default(),
            &other,
            &mut (),
        )
        .unwrap();
    assert_ne!(plan.render_key(), fresh.render_key());
    assert_ne!(hash, edited);
    fresh.verify(&other, fresh.render_key(), &edited).unwrap();
    assert!(fresh.verify(&wav, fresh.render_key(), &edited).is_err());
    assert!(fresh.verify(&other, plan.render_key(), &edited).is_err());
    assert_eq!(fresh.notes()[0].key, 67);
    assert_eq!(
        fresh.score()["clips"][0]["id"],
        plan.score()["clips"][0]["id"]
    );
    let replacement = MediaId::new();
    let reference = MediaRef::new(
        replacement,
        other.to_str().unwrap(),
        edited.clone(),
        2,
        SR,
        fresh.span().frames as u64,
    )
    .unwrap();
    let fields = json!({(KEY): fresh.score()});
    let print = Clip::new(
        wrapper.id(),
        replacement,
        wrapper.start(),
        fresh.span().ticks,
    )
    .unwrap()
    .with_passthrough(Passthrough::from_json(fields.to_string()));
    let candidate = doc
        .clone()
        .without_media(backing)
        .with_media(Arc::new(reference))
        .with_track(Arc::new(base.clone().with_clip(Arc::new(print))));

    // Lose the *new* file after the worker verified it. Both saved projects
    // must still lift their original slot. Retry only with the real file.
    let parked = dir.0.join("parked.wav");
    fs::rename(&other, &parked).unwrap();
    for name in ["saved.rizz", "saved.rizz.json"] {
        let path = dir.0.join(name);
        refuse_replacement(&path, &candidate);
        let old = open_project(&path, &Verified).unwrap();
        let prior = old.document.track(base.id()).unwrap();
        assert_eq!(prior.native_instrument(), Some(&slot));
        assert_eq!(prior.clips()[0].media(), backing);
        assert_eq!(old.document.media()[&backing].content_hash(), &hash);
    }
    fs::rename(&parked, &other).unwrap();
    for name in ["saved.rizz", "saved.rizz.json"] {
        let path = dir.0.join(name);
        save_atomic(
            &path,
            &candidate,
            &Extensions::default(),
            &Verified,
            &SaveOptions::default(),
        )
        .unwrap();
        let passive = open_project(&path, &NoCodec).unwrap();
        let ordinary = passive.document.track(base.id()).unwrap();
        assert!(ordinary.native_instrument().is_none());
        assert_eq!(ordinary.clips()[0].media(), replacement);
        assert_eq!(
            passive.document.media()[&replacement].content_hash(),
            &edited
        );
        let trusted = open_project(&path, &Verified).unwrap();
        let track = trusted.document.track(base.id()).unwrap();
        assert_eq!(track.native_instrument(), Some(&slot));
        assert_eq!(track.clips()[0].id(), wrapper.id());
        assert_eq!(track.clips()[0].media(), replacement);
        let saved: Value =
            serde_json::from_str(track.clips()[0].passthrough().as_json().unwrap()).unwrap();
        assert_eq!(saved, fields);
        assert_eq!(saved[KEY]["clips"][0]["passthrough"][LIVE], changed);
        assert_eq!(
            saved[KEY]["clips"][0]["passthrough"]["fixture.vendor"]["keep"],
            true
        );
    }
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 4);
    plan.verify(&wav, plan.render_key(), &hash).unwrap();
}
