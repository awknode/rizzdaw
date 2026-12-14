use super::*;
use rizz_core::document::{Blake3Hex, Blob};
use rizz_core::{
    BuiltinKind, DeviceId, DeviceKind, DeviceSlot, MediaId, MediaRef, ParamValues, Passthrough,
    PluginInstanceId, Rgb, TrackId,
};
use rizz_engine::mix::{Patch, Role};
use rizz_ui::model::Selection;
use serde_json::json;

fn fixture(times: &[(i64, i64)]) -> DocumentController {
    let m = MediaId::new();
    let media = MediaRef::new(
        m,
        "/audio/test.wav",
        Blake3Hex::new("a".repeat(64)).unwrap(),
        2,
        44100,
        44100,
    )
    .unwrap();
    let mut t = Track::new(TrackId::new(), "Lead", Rgb::new(1, 2, 3));
    for &(start, len) in times {
        let c = Clip::new(ClipId::new(), m, Ticks(start), Ticks(len))
            .unwrap()
            .with_passthrough(Passthrough::from_json(r#"{"other":{"future":42}}"#));
        t = t.with_clip(Arc::new(c));
    }
    let doc = (**DocumentController::empty().document())
        .clone()
        .with_media(Arc::new(media))
        .with_track(Arc::new(t));
    DocumentController::new(Arc::new(doc))
}

fn select(editor: &mut DocumentController, indices: &[usize]) {
    let t = &editor.document().tracks()[0];
    let selection = Selection {
        track: Some(t.id()),
        clips: indices.iter().map(|&i| t.clips()[i].id()).collect(),
    };
    editor.apply(ModelAction::Select(selection)).unwrap();
}

#[test]
fn gain_control_matches_file_recipe_limits_and_silence_with_one_undo() {
    let mut editor = fixture(&[(0, 100), (100, 100)]);
    select(&mut editor, &[0, 1]);
    let before = editor.document().clone();
    for invalid in [-120.01, 24.01] {
        assert!(batch(&mut editor, Change::Gain(Db::new(invalid).unwrap())).is_err());
        assert_eq!(editor.undo_len(), 0);
    }
    for gain in [
        Db::new(-3.).unwrap(),
        Db::new(-120.).unwrap(),
        Db::new(24.).unwrap(),
        Db::NEG_INF,
    ] {
        batch(&mut editor, Change::Gain(gain)).unwrap();
        assert!(
            editor.document().tracks()[0]
                .clips()
                .iter()
                .all(|c| c.gain_db() == gain)
        );
        assert_eq!(editor.undo_len(), 1);
        editor.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(&before, editor.document()));
    }
}

#[test]
fn ripple_uses_union_and_keeps_gaps_one_undo() {
    let mut editor = fixture(&[(0, 100), (80, 100), (200, 30), (300, 100), (420, 30)]);
    let before = editor.document().clone();
    select(&mut editor, &[0]);
    assert!(batch(&mut editor, Change::RippleDelete).is_err());
    assert!(Arc::ptr_eq(&before, editor.document()));
    select(&mut editor, &[3, 0, 1]);
    batch(&mut editor, Change::RippleDelete).unwrap();
    assert_eq!(
        editor.doc().tracks[0]
            .clips
            .iter()
            .map(|c| c.start)
            .collect::<Vec<_>>(),
        [20, 140]
    );
    assert_eq!(editor.undo_len(), 1);
    editor.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&before, editor.document()));
    select(&mut editor, &[2]);
    batch(
        &mut editor,
        Change::Move {
            delta: 100,
            ripple: true,
        },
    )
    .unwrap();
    assert_eq!(
        editor.doc().tracks[0]
            .clips
            .iter()
            .map(|c| c.start)
            .collect::<Vec<_>>(),
        [0, 80, 300, 400, 520]
    );
    assert!(!editor.can_redo());
}

#[test]
fn slip_at_native_rate_preserves_layers_and_rejects_missing_handles() {
    let mut editor = fixture(&[(0, 960), (0, 960)]);
    select(&mut editor, &[0]);
    let old = editor.document().clone();
    batch(&mut editor, Change::Slip(960)).unwrap();
    let after = editor.document().clone();
    let clips = after.tracks()[0].clips();
    assert_eq!(clips[0].source_offset(), Samples(22050));
    assert_eq!(
        *clips[0],
        (*old.tracks()[0].clips()[0])
            .clone()
            .with_source_offset(Samples(22050))
            .unwrap()
    );
    assert_eq!(clips[1], old.tracks()[0].clips()[1]);
    assert_eq!(editor.selection().clips, [clips[0].id()]);
    for delta in [1, -961] {
        assert!(batch(&mut editor, Change::Slip(delta)).is_err());
    }
    assert!(Arc::ptr_eq(&after, editor.document()));
    editor.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&old, editor.document()));
}

#[test]
fn multi_properties_and_partial_snap_are_atomic() {
    use panel::snapped;
    let mut editor = fixture(&[(10, 500), (555, 120)]);
    select(&mut editor, &[1, 0]);
    let old = editor.document().clone();
    assert!(
        batch(
            &mut editor,
            Change::Fades(Ticks(100), Ticks(60), FadeShape::Linear)
        )
        .is_err()
    );
    assert!(Arc::ptr_eq(&old, editor.document()));
    assert_eq!(editor.undo_len(), 0);
    assert_eq!(snapped(10, 180, 240, 100, true), 180);
    assert_eq!(snapped(10, 180, 240, 100, false), 230);
    assert_eq!(snapped(10, 300, 240, 50, false), 265);
    batch(
        &mut editor,
        Change::Move {
            delta: snapped(10, 180, 240, 50, false),
            ripple: false,
        },
    )
    .unwrap();
    batch(&mut editor, Change::Gain(Db::new(-6.).unwrap())).unwrap();
    batch(
        &mut editor,
        Change::Fades(Ticks(80), Ticks(40), FadeShape::Linear),
    )
    .unwrap();
    assert_eq!(editor.undo_len(), 3);
    let clips = &editor.doc().tracks[0].clips;
    assert_eq!([clips[0].start, clips[1].start], [215, 760]);
    for c in clips {
        assert_eq!(
            (c.gain_db, c.fade_in, c.fade_out, c.fade_shape),
            (-6., 80, 40, FadeShape::Linear)
        );
    }
}

#[test]
fn duplicate_remaps_devices_clap_steps_and_crossfade_preserving_routes_and_opaque_fields() {
    let e = fixture(&[(0, 960), (800, 960)]);
    let t = &e.document().tracks()[0];
    let mut clips = t.clips().to_vec();
    let left = clips[0].id();
    let clip_data = json!({"org.rizzdaw.crossfade.v1":left,"org.rizzdaw.link":{"version":1,"group":left},"opaque":[77]});
    clips[1] = Arc::new(
        (*clips[1])
            .clone()
            .with_passthrough(Passthrough::from_json(clip_data.to_string())),
    );
    let instance = PluginInstanceId::new();
    let blob = Blob::new(vec![3u8, 4]);
    let clap = DeviceSlot::new(
        DeviceId::new(),
        DeviceKind::Clap {
            plugin_id: "test".into(),
            plugin_name: "Test".into(),
            instance,
            state: Some(blob.clone()),
        },
    );
    let fx = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Filter))
        .with_enabled(false)
        .with_params(ParamValues::new().with("cutoff", 123.));
    let extra = json!({"future":42,"org.rizzdaw.live-params":{"version":1,"instance":instance,"points":[]},
    "org.rizzdaw.effect-lanes":{"version":1,"master":false,"lanes":[{
        "device":clap.id(),"parameter":{"plugin":{"plugin_id":"test","id":7}},
        "points":[{"tick":0,"value":0.4,"shape":"linear"}]
    }]}});
    let t = (**t)
        .clone()
        .with_solo(true)
        .with_clips(clips)
        .with_devices(vec![Arc::new(clap), Arc::new(fx)])
        .with_passthrough(Passthrough::from_json(extra.to_string()));
    let bus = Patch {
        role: Role::Group,
        ..Default::default()
    }
    .apply(&Track::new(TrackId::new(), "Bus", t.color()))
    .unwrap();
    let patch = Patch {
        output: Some(bus.id()),
        position: Some([1., 5.]),
        ..Default::default()
    };
    let old = Arc::new(
        (**e.document())
            .clone()
            .with_tracks(vec![Arc::new(patch.apply(&t).unwrap()), Arc::new(bus)]),
    );
    let mut editor = DocumentController::new(old.clone());
    select(&mut editor, &[0]);
    duplicate::track(&mut editor).unwrap();
    let copy = &editor.document().tracks()[1];
    let lanes = rizz_engine::automation::Lanes::read(copy).unwrap();
    assert_eq!(lanes.lanes[0].device, copy.devices()[0].id());
    assert_ne!(lanes.lanes[0].device, t.devices()[0].id());
    assert_eq!(editor.selection().track, Some(copy.id()));
    assert_eq!(editor.undo_len(), 1);
    assert_ne!(copy.id(), t.id());
    assert!(!copy.solo());
    assert_eq!(
        Patch::read(copy).unwrap(),
        Patch {
            position: None,
            ..patch
        }
    );
    for (a, b) in copy.clips().iter().zip(t.clips()) {
        assert_ne!(a.id(), b.id());
        assert_eq!(a.media(), b.media());
    }
    let data: serde_json::Value =
        serde_json::from_str(copy.clips()[1].passthrough().as_json().unwrap()).unwrap();
    assert_eq!(data[CROSSFADE], json!(copy.clips()[0].id()));
    assert_eq!(data["opaque"], json!([77]));
    assert!(data.get("org.rizzdaw.link").is_none());
    for (a, b) in copy.devices().iter().zip(t.devices()) {
        assert_ne!(a.id(), b.id());
        assert_eq!(a.enabled(), b.enabled());
        assert_eq!(a.params(), b.params());
    }
    let DeviceKind::Clap {
        instance: fresh,
        state,
        ..
    } = copy.devices()[0].kind()
    else {
        panic!("missing plugin")
    };
    assert_ne!(instance, *fresh);
    assert_eq!(state.as_ref(), Some(&blob));
    let data: serde_json::Value =
        serde_json::from_str(copy.passthrough().as_json().unwrap()).unwrap();
    assert_eq!(data["future"], 42);
    assert_eq!(data["org.rizzdaw.live-params"]["instance"], json!(fresh));
    editor.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&old, editor.document()));
}

#[test]
fn reopened_crossfade_removal_survives_next_save() {
    use crate::{AppOptions, AppPaths};
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(root.path())),
        ..Default::default()
    })
    .unwrap();
    let path = root.path().join("flow.rizz");
    s.editor = fixture(&[(0, 960), (800, 960)]);
    let media = s.document().tracks()[0].clips()[0].media();
    for enabled in [true, false] {
        s.editor.add_peaks(media, "audio", 44100, 44100, &[]);
        select(&mut s.editor, &[1]);
        s.arrange_action(ModelAction::Crossfade {
            clips: s.selection().clips,
            enabled,
        })
        .unwrap();
        s.save_as(&path).unwrap();
        s.finish_save().unwrap();
        s.open(&path).unwrap();
        assert_eq!(s.doc().tracks[0].clips[1].crossfade_from.is_some(), enabled);
    }
}
