use super::*;
use crate::{AppOptions, AppPaths};
use rizz_core::{
    Clip, ClipId, Document, MediaId, MediaRef, ProjectId, ProjectMeta, Rgb, Ticks, Track,
    document::Blake3Hex,
};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, OfflineRenderer,
};
use rizz_ui::model::ModelAction;
use rizzdaw_cli::Staging;
use serde_json::{Value, json};
use std::sync::Arc;

#[test]
fn presets_are_strict_native_only_and_portable() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    for i in 0..factory::NAMES.len() {
        let rack = factory::example(i);
        let path = root.path().join(format!("{i}.json"));
        save(&path, &rack).unwrap();
        assert!(save(&path, &rack).is_err());
        assert_eq!(load(&path).unwrap(), rack);
        let mut raw = serde_json::to_value(&rack).unwrap();
        raw["chains"][0]["plugin_path"] = json!("unknown");
        std::fs::write(&path, raw.to_string()).unwrap();
        assert!(load(&path).is_err());
    }
    let mut rack = factory::example(0);
    rack.chains[0].velocities = [0, 127];
    assert!(rack.validate().is_err());
    rack.chains[0].velocities = [1, 127];
    rack.chains[0].stages[0]
        .params
        .get_mut("freq_hz")
        .unwrap()
        .mapping = Some((8, 300., 18000.));
    assert!(rack.validate().is_err());
}

#[test]
fn browser_midi_refuses_orphan_forge_mapping_and_bypassed_rack() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(root.path())),
        ..Default::default()
    })
    .unwrap();
    let mut rack = factory::example(2);
    rack.bypass = true;
    let roll = crate::midi::MidiStudio::default();
    for data in [
        json!({(rizz_engine::forge_node::lanes::RACK_KEY): {}}),
        json!({(MusicRack::KEY): rack}),
    ] {
        let id = TrackId::new();
        s.commit_mix(
            "Fixture",
            Some((id, "Keys".into(), Rgb::new(1, 2, 3))),
            None,
            |t| Ok((t.id() == id).then(|| Passthrough::from_json(data.to_string()))),
        )
        .unwrap();
        let before = s.document().clone();
        let selection = s.selection();
        let depth = s.undo_len();
        let result =
            crate::studio::pattern::Edit::browser(&s, Ticks(960), &roll, Some(id), &Arc::new(()));
        assert!(matches!(result, Err(e) if e.contains("without a rack or Forge")));
        assert!(!s.media.importing());
        assert!(Arc::ptr_eq(s.document(), &before));
        assert_eq!(s.selection(), selection);
        assert_eq!(s.undo_len(), depth);
    }
}

#[test]
fn one_edit_undo_redo_reopen_and_clear_keep_siblings() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(root.path())),
        ..Default::default()
    })
    .unwrap();
    let id = TrackId::new();
    let other = json!({"future": {"opaque": [42, "a"]}});
    s.commit_mix(
        "Track",
        Some((id, "Test".into(), Rgb::new(1, 2, 3))),
        None,
        |_| Ok(Some(Passthrough::from_json(other.to_string()))),
    )
    .unwrap();
    let old = s.document().clone();
    let rack = factory::example(2);
    let undo = s.undo_len();
    s.commit_rack(id, Some(&rack)).unwrap();
    assert_eq!(s.undo_len(), undo + 1);
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&old, s.document()));
    s.apply(ModelAction::Redo).unwrap();
    let path = root.path().join("rack.rizz");
    s.save_as(&path).unwrap();
    s.finish_save().unwrap();
    s.open(&path).unwrap();
    assert_eq!(
        MusicRack::read(s.document().track(id).unwrap()).unwrap(),
        Some(rack)
    );
    s.commit_rack(id, None).unwrap();
    s.save_as(&path).unwrap();
    s.finish_save().unwrap();
    s.open(&path).unwrap();
    let fields: Value = serde_json::from_str(
        s.document()
            .track(id)
            .unwrap()
            .passthrough()
            .as_json()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(fields["future"], other["future"]);
    assert!(fields.get(MusicRack::KEY).is_none());
}

struct NoMedia;
impl MediaProvider for NoMedia {
    fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
        None
    }
}

fn voice_doc(rack: &MusicRack, key: u8, velocity: u8) -> Document {
    let media_id = MediaId::new();
    let media = MediaRef::new(
        media_id,
        "pattern.wav",
        Blake3Hex::new("0".repeat(64)).unwrap(),
        2,
        48000,
        96000,
    )
    .unwrap();
    let pattern = json!({"org.rizzdaw.pattern":{"instrument":"synth","version":1,"midi":{
        "version":1, "root":0, "bars":1, "step":240, "scale":"Major", "tone":"Silk",
        "notes":[{"key":key,"velocity":velocity,"start":0,"duration":480}]
    }}});
    let clip = Clip::new(ClipId::new(), media_id, Ticks::ZERO, Ticks(3840))
        .unwrap()
        .with_passthrough(Passthrough::from_json(pattern.to_string()));
    let track = Track::new(TrackId::new(), "Voice", Rgb::new(2, 3, 4))
        .with_clip(Arc::new(clip))
        .with_passthrough(Passthrough::from_json(
            json!({(MusicRack::KEY):rack}).to_string(),
        ));
    Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Rack",
        "2026-01-01T00:00:00Z",
        "0.8.3",
    ))
    .with_media(Arc::new(media))
    .with_track(Arc::new(track))
}

#[test]
fn rack_macro_travel_uses_bound_routes_once_per_owner() {
    let mut rack = factory::example(0);
    rack.macros[0] = 0.75;
    let doc = voice_doc(&rack, 60, 100);
    let track = doc.tracks()[0].as_ref();
    let id = track.id();
    let mut fields: Value = serde_json::from_str(track.passthrough().as_json().unwrap()).unwrap();
    let source = |slot, depth, polarity| json!({"slot":slot,"source":{"type":"lfo","shape":"square","sync":"1/4","retrigger":"transport"},"targets":[{"param":"rack.macro.1","depth":depth,"polarity":polarity}]});
    fields[rizz_engine::modulators::KEY] =
        json!({"version":1,"modulators":[source(1,0.375,"bipolar"),source(2,-0.125,"unipolar")]});
    let routed = track
        .clone()
        .with_passthrough(Passthrough::from_json(fields.to_string()));
    let doc = doc.with_tracks(vec![Arc::new(routed)]);
    let plan = rizz_engine::compile(
        &doc,
        &NoMedia,
        &DspProcessorFactory::new(),
        &NoPlugins,
        EngineConfig::new(48000, 256),
    )
    .unwrap();
    let ranges = plan.rack_macro_ranges(id);
    assert_eq!(ranges[0], Some([0.25, 0.75, 1.]));
    assert!(ranges[1..].iter().all(Option::is_none));
    assert_eq!(plan.rack_macro_ranges(TrackId::new()), [None; 8]);
}

fn render(rack: &MusicRack, key: u8, velocity: u8, block: usize) -> Vec<f32> {
    let doc = voice_doc(rack, key, velocity);
    let plan = rizz_engine::compile(
        &doc,
        &NoMedia,
        &DspProcessorFactory::new(),
        &NoPlugins,
        EngineConfig::new(48000, block),
    )
    .unwrap();
    assert_eq!(
        plan.track_ids().count(),
        if rack.bypass {
            1
        } else {
            rack.chains.len() + 1
        }
    );
    OfflineRenderer::new(Arc::new(plan), block)
        .unwrap()
        .render(4096)
        .0
}

#[test]
fn audible_inclusive_splits_parallel_sum_and_block_invariance() {
    let mut rack = factory::example(3);
    rack.instrument = true;
    rack.chains[0].keys = [60, 61];
    rack.chains[0].velocities = [89, 90];
    let single = render(&rack, 60, 89, 64);
    assert!(single.iter().any(|s| s.abs() > 0.01));
    assert!(render(&rack, 61, 90, 64).iter().any(|s| s.abs() > 0.01));
    for (k, v) in [(59, 89), (62, 90), (60, 88), (60, 91)] {
        assert!(render(&rack, k, v, 64).iter().all(|&x| x == 0.));
    }
    rack.chains.push(rack.chains[0].clone());
    let doubled = render(&rack, 60, 89, 64);
    assert_eq!(doubled, render(&rack, 60, 89, 256));
    assert!(
        single
            .iter()
            .zip(doubled)
            .all(|(&a, b)| (a * 2. - b).abs() < 1e-6)
    );
    rack.bypass = true;
    assert!(render(&rack, 59, 89, 64).iter().any(|s| s.abs() > 0.01));
}

#[test]
fn macro_fanout_inverts_levels_and_changes_rendered_audio() {
    let mut rack = factory::example(2);
    let gains = |rack: &MusicRack| -> Vec<f32> {
        rack.chains
            .iter()
            .map(|c| {
                let stage = c.stages.last().unwrap();
                let desc = stage.descriptors().find(|d| d.key == "gain_db").unwrap();
                stage.params["gain_db"].resolve(desc, &rack.macros)
            })
            .collect()
    };
    rack.macros[3] = 0.;
    assert_eq!(gains(&rack), [0., -18.]);
    let close = render(&rack, 69, 127, 128);
    rack.macros[3] = 1.;
    assert_eq!(gains(&rack), [-10., 0.]);
    let far = render(&rack, 69, 127, 128);
    assert!(close.iter().zip(far).any(|(a, b)| (a - b).abs() > 0.001));
}
