//! CR-014 compatibility print: worker only, without a previous wrapper.
mod common;
use common::{Proj, clip};
use rizz_core::{Clip, ConstantTempoMap, DeviceId, Passthrough, Samples, TempoBpm, TimeMap};
use rizz_dsp::forge::matrix::TrackInput;
use rizz_engine::forge_node::{CONTROLS, ForgeNode, Hooks, Patch, Stereo};
use rizz_engine::forge_print::{Inputs, PrintHooks, PrintPlan, Span};
use serde_json::json;
use std::{fs, path::PathBuf};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("forge-print-{}", DeviceId::new()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn print_matches_shared_voice_render_and_reopens() {
    let (p, id, clips, inputs) = fixture();
    let plan = PrintPlan::prepare(&p.doc, id, &clips, 48000, &inputs, &Default::default()).unwrap();
    let tmp = Temp::new();
    let path = tmp.0.join("first.wav");
    let hash = plan.publish(&path, Patch::wobble(), &mut ()).unwrap();
    plan.verify(&path, plan.render_key(), &hash).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert_eq!(hash.as_str(), blake3::hash(&bytes).to_hex().as_str());
    let mut reader = hound::WavReader::open(&path).unwrap();
    assert_eq!(i64::from(reader.duration()), plan.span().frames);
    assert_eq!(reader.spec().sample_format, hound::SampleFormat::Float);
    let mut live = ForgeNode::prepare(
        ConstantTempoMap::new(p.doc.tempo(), 48000).unwrap(),
        Patch::wobble(),
        plan.notes(),
    )
    .unwrap();
    let mut left = vec![0.; 24000];
    let mut right = left.clone();
    live.render(&(0..24000).collect::<Vec<_>>(), &mut left, &mut right);
    assert!(left[..6000].iter().all(|&x| x == 0.));
    assert!(left[12000..].iter().any(|x| x.abs() > 0.001));
    let mut samples = reader.samples::<f32>();
    for (l, r) in left.into_iter().zip(right) {
        assert_eq!(samples.next().unwrap().unwrap().to_bits(), l.to_bits());
        assert_eq!(samples.next().unwrap().unwrap().to_bits(), r.to_bits());
    }
    assert!(samples.all(|v| v.unwrap() == 0.));

    // Reopen through a real single wrapper, not a second pattern on the print.
    use rizz_core::{MediaId, MediaRef};
    use rizz_engine::forge_score;
    let media = MediaId::new();
    let reference = MediaRef::new(
        media,
        path.to_str().unwrap(),
        hash,
        2,
        48000,
        plan.span().frames as u64,
    )
    .unwrap();
    let doc = p.doc.with_media(std::sync::Arc::new(reference));
    let wrapper = clip(media, 0, plan.span().ticks.get()).with_passthrough(Passthrough::from_json(
        json!({(forge_score::KEY):plan.score()}).to_string(),
    ));
    let track = common::track(vec![wrapper]);
    let reopened = forge_score::read(
        &doc,
        &track,
        id,
        &ConstantTempoMap::new(doc.tempo(), 48000).unwrap(),
        &mut Default::default(),
    )
    .unwrap();
    assert_eq!(reopened.clips, clips);
    assert_eq!(reopened.notes, plan.notes());
    assert_eq!(&reopened.render_key, plan.render_key());
}

struct Cutoff(f64);

// This fixture has just one known patch and one constant automation lane.
// Resolve them from the reopened document, never from a saved render key.
struct Verified;
impl rizz_persist::ParamCodec for Verified {
    fn choices(&self, _: &str, _: &str) -> Option<&'static [&'static str]> {
        None
    }
    fn accepts_forge(
        &self,
        doc: &rizz_core::Document,
        track: &rizz_core::Track,
        slot: &rizz_core::NativeInstrumentSlot,
    ) -> bool {
        let Some(wrapper) = track.clips().first() else {
            return false;
        };
        let Some(media) = doc.media().get(&wrapper.media()) else {
            return false;
        };
        let Ok(fields) = serde_json::from_str::<serde_json::Value>(
            track.passthrough().as_json().unwrap_or("{}"),
        ) else {
            return false;
        };
        let Some(hz) = fields["fixture-cutoff"].as_u64() else {
            return false;
        };
        PrintPlan::verify_track(
            doc,
            track.id(),
            slot,
            48000,
            &resolved(hz),
            media.id(),
            media.path_absolute().as_ref(),
        )
        .is_ok()
    }
}

fn resolved(hz: u64) -> Inputs {
    Inputs {
        patch: json!({"version":1,"set":{}}),
        automation: json!([hz]),
        macros: json!({}),
        modulators: json!([]),
        upstream: json!([]),
    }
}

#[test]
fn verified_save_opaque_resave_and_live_tail() {
    use rizz_core::{MediaId, MediaRef, NativeInstrumentSlot};
    use rizz_engine::{VecMediaBuffer, forge_score};
    use rizz_persist::{Extensions, NoCodec, SaveOptions, open_project, save_atomic};
    use std::sync::Arc;
    let (mut p, device, clips, _) = fixture();
    let tmp = Temp::new();
    let base = common::track(vec![]);
    let owner = base.id();
    let mut prior = None;
    for hz in [800, 200] {
        let inputs = resolved(hz);
        let plan = PrintPlan::prepare(&p.doc, device, &clips, 48000, &inputs, &Default::default())
            .unwrap();
        let path = tmp.0.join(format!("{hz}.wav"));
        let hash = plan
            .publish(&path, Patch::wobble(), &mut Cutoff(hz as f64))
            .unwrap();
        if let Some((key, content)) = prior.replace((plan.render_key().clone(), hash.clone())) {
            assert_ne!(key, *plan.render_key());
            assert_ne!(content, hash);
        }
        let media = MediaId::new();
        let reference = MediaRef::new(
            media,
            path.to_str().unwrap(),
            hash,
            2,
            48000,
            plan.span().frames as u64,
        )
        .unwrap();
        let wrapper = clip(media, 0, plan.span().ticks.get()).with_passthrough(
            Passthrough::from_json(json!({(forge_score::KEY):plan.score()}).to_string()),
        );
        let slot = NativeInstrumentSlot {
            id: device,
            enabled: true,
            patch_json: inputs.patch.to_string(),
        };
        let track = base
            .clone()
            .with_clip(Arc::new(wrapper))
            .with_native_instrument(Some(slot.clone()))
            .with_passthrough(Passthrough::from_json(
                json!({"fixture-cutoff":hz}).to_string(),
            ));
        let doc = p
            .doc
            .clone()
            .with_media(Arc::new(reference))
            .with_track(Arc::new(track));
        let first = tmp.0.join(format!("{hz}.rizz"));
        let second = tmp.0.join(format!("old-{hz}.rizz"));
        let opts = SaveOptions::default();
        save_atomic(&first, &doc, &Extensions::default(), &Verified, &opts).unwrap();
        let old = open_project(&first, &NoCodec).unwrap();
        let opaque = old.document.track(owner).unwrap();
        assert!(opaque.native_instrument().is_none());
        assert_eq!(opaque.clips().len(), 1);
        save_atomic(&second, &old.document, &old.extensions, &NoCodec, &opts).unwrap();
        let mut fields: serde_json::Value =
            serde_json::from_str(opaque.passthrough().as_json().unwrap()).unwrap();
        fields["org.rizzdaw.forge"]["version"] = json!(2);
        let future_track = (**opaque)
            .clone()
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        let future = (*old.document)
            .clone()
            .with_tracks(vec![Arc::new(future_track)]);
        let future_path = tmp.0.join(format!("future-{hz}.rizz"));
        save_atomic(
            &future_path,
            &future,
            &Extensions::default(),
            &NoCodec,
            &opts,
        )
        .unwrap();
        let restored = open_project(&future_path, &Verified).unwrap().document;
        let inactive = restored.track(owner).unwrap();
        assert!(inactive.native_instrument().is_none());
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(inactive.passthrough().as_json().unwrap())
                .unwrap(),
            fields
        );
        assert_eq!(
            restored.media()[&media].content_hash(),
            doc.media()[&media].content_hash()
        );
        for file in [&first, &second] {
            let loaded = open_project(file, &Verified).unwrap().document;
            let active = loaded.track(owner).unwrap();
            assert_eq!(active.native_instrument(), Some(&slot));
            let map = ConstantTempoMap::new(loaded.tempo(), 48000).unwrap();
            let score =
                forge_score::read(&loaded, active, device, &map, &mut Default::default()).unwrap();
            assert_eq!(score.clips, clips);
            assert_eq!(score.notes, plan.notes());
            assert_eq!(score.render_key, *plan.render_key());
        }
        let verified =
            PrintPlan::verify_track(&doc, owner, &slot, 48000, &inputs, media, &path).unwrap();
        let mut node = ForgeNode::prepare(
            ConstantTempoMap::new(doc.tempo(), 48000).unwrap(),
            Patch::wobble(),
            verified.notes(),
        )
        .unwrap();
        let mut reader = hound::WavReader::open(&path).unwrap();
        let mut samples = reader.samples::<f32>();
        let frames = verified.span().frames as usize;
        let mut channels = [Vec::with_capacity(frames), Vec::with_capacity(frames)];
        let mut live = [vec![0.; frames], vec![0.; frames]];
        let [l, r] = &mut live;
        for i in (0..frames).step_by(512) {
            if i >= 12000 && !node.has_pending_tail() {
                break;
            }
            let end = (i + 512).min(frames);
            let positions: Vec<_> = (i as i64..end as i64).collect();
            node.render_with(
                &positions,
                &mut l[i..end],
                &mut r[i..end],
                &mut Cutoff(hz as f64),
            );
        }
        assert!(l[12000..].iter().any(|x| x.abs() > 0.001));
        for i in 0..frames {
            for (channel, expected) in channels.iter_mut().zip(&live) {
                let sample = samples.next().unwrap().unwrap();
                assert_eq!(sample.to_bits(), expected[i].to_bits());
                channel.push(sample);
            }
        }
        p.media
            .buffers
            .insert(media, Arc::new(VecMediaBuffer::new(channels.into())));
        p.doc = (*old.document).clone();
        let (a, b) = common::render(p.compile(512), 512, frames);
        // Ordinary tracks apply constant-power center pan after the print.
        for (actual, expected) in [a, b].iter().zip(&live) {
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(out, x)| *out == x * std::f32::consts::FRAC_1_SQRT_2),
                "old reader backing must sound exactly once"
            );
        }
        p.doc = p.doc.clone().with_tracks(vec![]);
        assert!(
            PrintPlan::verify_track(&doc, owner, &slot, 48000, &resolved(hz + 1), media, &path)
                .is_err()
        );
        assert!(
            PrintPlan::verify_track(&doc, owner, &slot, 48000, &inputs, clips[0].media(), &path)
                .is_err()
        );
        let mut wrong = slot.clone();
        wrong.id = DeviceId::new();
        assert!(
            PrintPlan::verify_track(&doc, owner, &wrong, 48000, &inputs, media, &path).is_err()
        );
        let mut bytes = fs::read(&path).unwrap();
        bytes[90000] ^= 1;
        fs::write(&path, bytes).unwrap();
        assert!(PrintPlan::verify_track(&doc, owner, &slot, 48000, &inputs, media, &path).is_err());
        assert!(
            open_project(&second, &Verified)
                .unwrap()
                .document
                .track(owner)
                .unwrap()
                .native_instrument()
                .is_none()
        );
    }
}
impl Hooks for Cutoff {
    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        inputs[0].base_plain = self.0;
    }
}
impl PrintHooks for Cutoff {
    fn tail_pending(&self) -> bool {
        false
    }
}

#[test]
fn deterministic_bytes_stale_automation_and_independent_damage() {
    let (p, id, clips, mut inputs) = fixture();
    let prepare = |inputs: &Inputs| {
        PrintPlan::prepare(&p.doc, id, &clips, 48000, inputs, &Default::default()).unwrap()
    };
    let plan = prepare(&inputs);
    let tmp = Temp::new();
    let a = tmp.0.join("a.wav");
    let b = tmp.0.join("b.wav");
    let c = tmp.0.join("c.wav");
    let hash = plan
        .publish(&a, Patch::wobble(), &mut Cutoff(800.))
        .unwrap();
    let again = prepare(&inputs)
        .publish(&b, Patch::wobble(), &mut Cutoff(800.))
        .unwrap();
    assert_eq!(again, hash);
    let mut bytes = fs::read(&a).unwrap();
    assert!(bytes == fs::read(&b).unwrap());
    inputs.automation = json!([200]);
    let changed = prepare(&inputs);
    assert!(changed.verify(&a, plan.render_key(), &hash).is_err());
    let different = changed
        .publish(&c, Patch::wobble(), &mut Cutoff(200.))
        .unwrap();
    assert_ne!(different, hash);
    changed
        .verify(&c, changed.render_key(), &different)
        .unwrap();
    assert!(plan.verify(&a, plan.render_key(), &different).is_err());
    // Change a single low bit inside a sample, preserving format and duration.
    bytes[80000] ^= 1;
    fs::write(&a, &bytes).unwrap();
    assert!(plan.verify(&a, plan.render_key(), &hash).is_err());
    bytes.truncate(bytes.len() - 8);
    fs::write(&a, &bytes).unwrap();
    assert!(plan.verify(&a, plan.render_key(), &hash).is_err());
    fs::remove_file(&a).unwrap();
    assert!(plan.verify(&a, plan.render_key(), &hash).is_err());
    assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 2);
}

#[test]
fn failures_leave_no_partial_files_or_clobbered_media() {
    struct Fault {
        stuck: bool,
        frames: usize,
    }
    impl Hooks for Fault {
        fn inserts(&mut self, frame: i64, mix: Stereo) -> Stereo {
            self.frames += 1;
            if !self.stuck && frame == 9000 {
                [f32::NAN; 2]
            } else {
                mix
            }
        }
    }
    impl PrintHooks for Fault {
        fn tail_pending(&self) -> bool {
            self.stuck
        }
    }
    let (p, id, clips, inputs) = fixture();
    let plan = PrintPlan::prepare(&p.doc, id, &clips, 48000, &inputs, &Default::default()).unwrap();
    let tmp = Temp::new();
    let path = tmp.0.join("new.wav");
    for stuck in [false, true] {
        let mut fault = Fault { stuck, frames: 0 };
        let mut patch = Patch::wobble();
        patch.voices.polyphony = 2;
        assert!(plan.publish(&path, patch, &mut fault).is_err());
        if stuck {
            assert_eq!(fault.frames as i64, plan.span().frames);
        } else {
            assert!(fault.frames > 9000);
        }
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 0);
    }
    fs::write(&path, b"prior verified media").unwrap();
    let error = plan.publish(&path, Patch::wobble(), &mut ()).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&path).unwrap(), b"prior verified media");
    assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
}

fn fixture() -> (Proj, DeviceId, [Clip; 2], Inputs) {
    let mut p = Proj::new();
    let media = p.add_media_native(vec![vec![]], 48000, 96000);
    let clips = [80, 110].map(|velocity| {
        let fields = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
            "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic",
            "notes":[{"start":0,"duration":480,"key":48,"velocity":velocity}]
        }}});
        clip(media, 240, 960)
            .with_source_offset(Samples(6000))
            .unwrap()
            .with_passthrough(Passthrough::from_json(fields.to_string()))
    });
    let inputs = Inputs {
        patch: json!({"version":1,"preset":"Probe"}),
        automation: json!([800]),
        macros: json!({}),
        modulators: json!([]),
        upstream: json!([1, 2]),
    };
    (p, DeviceId::new(), clips, inputs)
}

#[test]
fn seeded_velocity_reprint_tracks_seed_and_order_but_not_project_key() {
    use rizz_core::NativeInstrumentSlot;
    use rizz_engine::forge_patch::RecipeBanks;
    use rizz_engine::forge_print::BoundSource;
    use rizz_engine::midi_fx::{Chain, Curve, Effect};
    use rizz_engine::music::scale::{ProjectKey, Scale};

    let (mut p, id, clips, mut inputs) = fixture();
    inputs.patch = json!({"version":1,"set":{}});
    let slot = NativeInstrumentSlot {
        id,
        enabled: true,
        patch_json: inputs.patch.to_string(),
    };
    let owner = common::track(vec![]).with_native_instrument(Some(slot.clone()));
    p.add_track(owner.clone());
    let temp = Temp::new();
    let print = |seed, reverse, scale, name: &str| {
        let mut effects = vec![
            Effect::Velocity {
                curve: Curve::Soft,
                min: 1,
                max: 127,
                random: 24,
                seed,
            },
            Effect::Ratchet {
                division: "1/32".into(),
                count: 4,
                ramp: -30,
            },
        ];
        if reverse {
            effects.reverse();
        }
        let chain = Chain::new(effects).unwrap();
        let lane = Chain::from_value(chain.to_value())
            .unwrap()
            .apply(&owner)
            .unwrap();
        let doc = ProjectKey::new(0, scale)
            .unwrap()
            .apply(&p.doc)
            .unwrap()
            .with_tracks(vec![std::sync::Arc::new(lane)]);
        let bound =
            BoundSource::from_catalog(&slot, inputs.clone(), &mut RecipeBanks::default()).unwrap();
        let path = temp.0.join(name);
        let (plan, hash) = bound
            .publish(&doc, &clips, 48000, &Default::default(), &path, &mut ())
            .unwrap();
        plan.verify(&path, plan.render_key(), &hash).unwrap();
        // Both source clips are trimmed by 240 ticks. Only the last two
        // 120-tick attacks per clip can reach the print, with no tail gate.
        let mut gates = plan
            .notes()
            .iter()
            .map(|n| (n.start, n.off))
            .collect::<Vec<_>>();
        gates.sort_unstable();
        assert_eq!(
            gates,
            [(6000, 9000), (6000, 9000), (9000, 12000), (9000, 12000)]
        );
        (plan, fs::read(path).unwrap())
    };
    let (first, bytes) = print(17, false, Scale::Major, "first.wav");
    let (repeat, copy) = print(17, false, Scale::NaturalMinor, "minor.wav");
    assert_eq!(first.render_key(), repeat.render_key());
    assert_eq!(bytes, copy);
    for (changed, audio) in [
        print(18, false, Scale::Major, "reseed.wav"),
        print(17, true, Scale::Major, "reorder.wav"),
    ] {
        assert_ne!(first.render_key(), changed.render_key());
        assert_ne!(bytes, audio);
        assert_eq!(first.score()["clips"], changed.score()["clips"]);
    }
}

#[test]
fn forge_print_keys_midi_fx_and_project_scale_but_keeps_original_score() {
    use rizz_core::{MediaId, MediaRef, NativeInstrumentSlot};
    use rizz_engine::forge_patch::RecipeBanks;
    use rizz_engine::forge_print::BoundSource;
    use rizz_engine::midi_fx::{Chain, Effect};
    use rizz_engine::music::scale::{ProjectKey, Scale};
    use std::sync::Arc;
    let (mut p, id, clips, mut inputs) = fixture();
    inputs.patch = json!({"version":1,"set":{}});
    let slot = NativeInstrumentSlot {
        id,
        enabled: true,
        patch_json: inputs.patch.to_string(),
    };
    let owner = common::track(vec![]).with_native_instrument(Some(slot.clone()));
    p.add_track(owner.clone());
    let bind =
        || BoundSource::from_catalog(&slot, inputs.clone(), &mut RecipeBanks::default()).unwrap();
    let prepare = |doc: &rizz_core::Document| {
        bind()
            .preflight(doc, &clips, 48000, &Default::default())
            .unwrap()
    };
    let dry = prepare(&p.doc);
    p.replace_track(Chain::default().apply(&owner).unwrap());
    assert_eq!(prepare(&p.doc).render_key(), dry.render_key());
    let chord = Chain::new(vec![Effect::Chord { intervals: vec![2] }]).unwrap();
    let lane = chord.apply(&owner).unwrap();
    p.replace_track(lane.clone());
    let chromatic = prepare(&p.doc);
    assert_ne!(chromatic.render_key(), dry.render_key());
    let major = ProjectKey::new(0, Scale::Major)
        .unwrap()
        .apply(&p.doc)
        .unwrap();
    let plan = prepare(&major);
    assert_ne!(plan.render_key(), chromatic.render_key());
    assert_eq!(plan.score()["clips"], dry.score()["clips"]);
    // Two source clips, both front-trimmed by a quarter beat at 48 kHz.
    assert_eq!(
        plan.notes()
            .iter()
            .map(|n| (n.start, n.off, n.key))
            .collect::<Vec<_>>(),
        vec![
            (6000, 12000, 48),
            (6000, 12000, 52),
            (6000, 12000, 48),
            (6000, 12000, 52)
        ]
    );
    let temp = Temp::new();
    let path = temp.0.join("chord.wav");
    let (printed, hash) = bind()
        .publish(&major, &clips, 48000, &Default::default(), &path, &mut ())
        .unwrap();
    assert_eq!(plan.render_key(), printed.render_key());
    // A baked third with no chain must produce the exact same stereo WAV.
    let baked = clips.clone().map(|clip| {
        let mut fields: serde_json::Value =
            serde_json::from_str(clip.passthrough().as_json().unwrap()).unwrap();
        let notes = fields["org.rizzdaw.pattern"]["midi"]["notes"]
            .as_array_mut()
            .unwrap();
        let mut third = notes[0].clone();
        third["key"] = json!(52);
        notes.push(third);
        clip.with_passthrough(Passthrough::from_json(fields.to_string()))
    });
    let plain = major.clone().with_tracks(vec![Arc::new(owner.clone())]);
    let (_, baked_hash) = bind()
        .publish(
            &plain,
            &baked,
            48000,
            &Default::default(),
            &temp.0.join("baked.wav"),
            &mut (),
        )
        .unwrap();
    assert_eq!(hash, baked_hash);
    let media = MediaId::new();
    let reference = MediaRef::new(
        media,
        path.to_str().unwrap(),
        hash,
        2,
        48000,
        plan.span().frames as u64,
    )
    .unwrap();
    let wrapper = clip(media, 0, plan.span().ticks.get()).with_passthrough(Passthrough::from_json(
        json!({(rizz_engine::forge_score::KEY):plan.score()}).to_string(),
    ));
    let live = lane.with_clips(vec![Arc::new(wrapper)]);
    let reopened = major
        .with_media(Arc::new(reference))
        .with_tracks(vec![Arc::new(live.clone())]);
    let verify = |doc: &rizz_core::Document| bind().verify(doc, owner.id(), 48000, media, &path);
    assert!(verify(&reopened).unwrap().is_some());
    let changed = ProjectKey::new(0, Scale::NaturalMinor)
        .unwrap()
        .apply(&reopened)
        .unwrap();
    assert!(verify(&changed).is_err());
    let cleared = Chain::default().apply(&live).unwrap();
    assert!(verify(&reopened.with_tracks(vec![Arc::new(cleared)])).is_err());
}

#[test]
fn same_table_name_with_changed_frames_cannot_reuse_a_print() {
    use rizz_core::{MediaId, MediaRef, NativeInstrumentSlot};
    use rizz_engine::forge_patch::RecipeBanks;
    use rizz_engine::forge_print::BoundSource;
    use std::sync::Arc;

    let (p, id, clips, _) = fixture();
    let inputs = Inputs {
        patch: json!({"version":1,"set":{"osc1.table":"Underpass Choir","filter1.mode":"off"}}),
        automation: json!([]),
        macros: json!({}),
        modulators: json!([]),
        upstream: json!([]),
    };
    let mut slot = NativeInstrumentSlot {
        id,
        enabled: true,
        patch_json: inputs.patch.to_string(),
    };
    let tmp = Temp::new();
    let path = tmp.0.join("table.wav");
    let (plan, hash) =
        BoundSource::from_catalog(&slot, inputs.clone(), &mut RecipeBanks::default())
            .unwrap()
            .publish(&p.doc, &clips, 48000, &Default::default(), &path, &mut ())
            .unwrap();
    let media = MediaId::new();
    let reference = MediaRef::new(
        media,
        path.to_str().unwrap(),
        hash,
        2,
        48000,
        plan.span().frames as u64,
    )
    .unwrap();
    let wrapper = clip(media, 0, plan.span().ticks.get()).with_passthrough(Passthrough::from_json(
        json!({(rizz_engine::forge_score::KEY):plan.score()}).to_string(),
    ));
    let base = common::track(vec![wrapper]);
    let owner = base.id();
    let doc = p.doc.with_media(Arc::new(reference));
    let mut banks = RecipeBanks::default();
    for enabled in [true, false] {
        slot.enabled = enabled;
        let track = base.clone().with_native_instrument(Some(slot.clone()));
        let doc = doc.clone().with_track(Arc::new(track));
        let verified = BoundSource::from_catalog(&slot, inputs.clone(), &mut banks)
            .unwrap()
            .verify(&doc, owner, 48000, media, &path)
            .unwrap();
        assert_eq!(verified.is_some(), enabled);
        // Simulate a future catalog replacing only the contents of the named
        // bank. The saved JSON, default second table and WAV stay unchanged.
        let changed = BoundSource::bind(&slot, inputs.clone(), |id| {
            banks.resolve(if id == "Underpass Choir" {
                "Velvet Mouth"
            } else {
                id
            })
        })
        .unwrap();
        assert!(changed.verify(&doc, owner, 48000, media, &path).is_err());
    }
    slot.patch_json = json!({"version":1,"set":{}}).to_string();
    assert!(BoundSource::from_catalog(&slot, inputs, &mut banks).is_err());
}

#[test]
fn local_motion_keys_owner_and_structural_edits_even_at_zero_depth() {
    use rizz_engine::{forge_patch::RecipeBanks, forge_print::BoundSource, modulators::KEY};
    let (p, id, clips, _) = fixture();
    let patch = json!({"version":1,"set":{"osc1.table":"Basic"}});
    let slot = rizz_core::NativeInstrumentSlot {
        id,
        enabled: true,
        patch_json: patch.to_string(),
    };
    let tmp = Temp::new();
    let mut banks = RecipeBanks::default();
    let mut print = |owner: rizz_core::Track, sync: &str, name: &str| {
        let fields = json!({(KEY):{"version":1,"modulators":[{"slot":0,"source":{"type":"random","sync":sync,"mode":"smooth"},"targets":[{"param":"forge.osc1.pos","polarity":"bipolar","depth":0}]}]}});
        let owner = owner.with_passthrough(Passthrough::from_json(fields.to_string()));
        let inputs = Inputs {
            patch: patch.clone(),
            automation: json!([]),
            macros: json!({}),
            modulators: json!([]),
            upstream: json!([]),
        };
        let doc = p.doc.clone().with_tracks(vec![owner.clone().into()]);
        let (plan, hash) = BoundSource::from_catalog(&slot, inputs, &mut banks)
            .unwrap()
            .with_local_modulation(&owner)
            .unwrap()
            .publish(
                &doc,
                &clips,
                48000,
                &Default::default(),
                &tmp.0.join(name),
                &mut (),
            )
            .unwrap();
        (plan.render_key().clone(), hash)
    };
    let owner = common::track(vec![]);
    let initial = print(owner.clone(), "1/4", "original.wav");
    for edited in [
        print(owner, "1/8", "sync.wav"),
        print(common::track(vec![]), "1/4", "seed.wav"),
    ] {
        assert_eq!(initial.1, edited.1);
        assert_ne!(initial.0, edited.0);
    }
}

#[test]
fn ordered_key_and_source_validation() {
    let (p, id, clips, mut inputs) = fixture();
    let plan = |clips: &[Clip], inputs: &Inputs| {
        PrintPlan::prepare(&p.doc, id, clips, 48000, inputs, &Default::default())
    };
    let first = plan(&clips, &inputs).unwrap();
    assert_eq!(first.span().frames, 12000 + 30 * 48000);
    assert_eq!(
        first
            .notes()
            .iter()
            .map(|n| (n.lane, n.start, n.off, n.velocity))
            .collect::<Vec<_>>(),
        [(0, 6000, 12000, 80), (1, 6000, 12000, 110)]
    );
    assert!(plan(&[clips[0].clone(), clips[0].clone()], &inputs).is_err());
    assert!(
        PrintPlan::prepare(&p.doc, id, &clips, 48000, &inputs, &[clips[0].id()].into()).is_err()
    );
    let mut reversed = clips.clone();
    reversed.reverse();
    assert_ne!(
        first.render_key(),
        plan(&reversed, &inputs).unwrap().render_key()
    );
    inputs.patch = json!({"preset":"Probe","version":1});
    assert_eq!(
        first.render_key(),
        plan(&clips, &inputs).unwrap().render_key()
    );
    for change in [
        |x: &mut Inputs| x.patch["preset"] = json!("Other"),
        |x: &mut Inputs| x.automation = json!([200]),
        |x: &mut Inputs| x.macros = json!({"m1":1}),
        |x: &mut Inputs| x.modulators = json!([1]),
        |x: &mut Inputs| x.upstream = json!([2, 1]),
    ] {
        let mut other = inputs.clone();
        change(&mut other);
        assert_ne!(
            first.render_key(),
            plan(&clips, &other).unwrap().render_key()
        );
    }
    assert_ne!(
        first.render_key(),
        PrintPlan::prepare(&p.doc, id, &clips, 44100, &inputs, &Default::default())
            .unwrap()
            .render_key()
    );
    let changed = p.doc.clone().with_tempo(TempoBpm::new(140.).unwrap());
    assert_ne!(
        first.render_key(),
        PrintPlan::prepare(&changed, id, &clips, 48000, &inputs, &Default::default())
            .unwrap()
            .render_key()
    );
}

#[test]
fn tick_ceiling_and_preflight_limits() {
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let span = Span::preflight(&map, 1).unwrap();
    assert_eq!(span.frames, 1440025);
    assert_eq!(map.ticks_to_samples(span.ticks).get(), 1440025);
    assert!(Span::preflight(&map, 3570 * 48000).is_ok());
    assert!(Span::preflight(&map, 3570 * 48000 + 1).is_err());
    assert!(Span::preflight(&map, i64::MAX).is_err());
    let fast = ConstantTempoMap::new(TempoBpm::DEFAULT, 192000).unwrap();
    assert!(Span::preflight(&fast, 1400 * 192000).is_err());
}
