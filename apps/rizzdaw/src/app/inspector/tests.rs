use super::*;
use egui::{Key, Role};
use egui_kittest::{Harness, kittest::Queryable};
use rizz_core::{Clip, ClipId, FadeShape, MediaId, MediaRef, Rgb, Ticks, document::Blake3Hex};
use rizz_ui::model::Selection;
use rizzdaw_cli::Staging;

#[test]
fn level_limits_distinguish_clips_from_tracks() {
    assert_eq!(db("24", 24.).unwrap().get(), 24.);
    assert!(db("6.01", 6.).is_err());
    assert!(db("NaN", 24.).is_err());
    assert_eq!(db("-inf", 6.).unwrap(), Db::NEG_INF);
    for invalid in ["-121", "24.0000001", "-1e99", "NaN", "inf"] {
        assert!(clips::clip_level(invalid).is_err(), "{invalid}");
    }
    assert_eq!(clips::clip_level("-inf").unwrap(), Db::NEG_INF);
    assert_eq!(clips::clip_level("-120").unwrap().get(), -120.);
}

fn populate(s: &mut Session) -> (TrackId, [ClipId; 2]) {
    let track = TrackId::new();
    let clips = [ClipId::new(), ClipId::new()];
    let media = MediaRef::new(
        MediaId::new(),
        "C:/piano.wav",
        Blake3Hex::new("a".repeat(64)).unwrap(),
        2,
        48_000,
        480_000,
    )
    .unwrap();
    let id = media.id();
    for cmd in [
        EditCommand::AddTrack {
            id: track,
            name: "Keys".into(),
            color: Rgb::new(120, 160, 150),
            index: None,
        },
        EditCommand::AddMedia { media },
        EditCommand::AddClip {
            track,
            clip: Clip::new(clips[0], id, Ticks(0), Ticks(3840)).unwrap(),
        },
        EditCommand::AddClip {
            track,
            clip: Clip::new(clips[1], id, Ticks(4800), Ticks(960)).unwrap(),
        },
    ] {
        s.apply(ModelAction::Edit(cmd)).unwrap();
    }
    (track, clips)
}

#[test]
fn selection_edits_are_precise_and_atomic_in_the_native_workspace() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut h = Harness::builder()
        .with_size(vec2(1280., 720.))
        .build_ui_state(
            |ui, state: &mut Option<RizzApp>| {
                let app =
                    state.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap());
                app.inspect_workspace(ui, Workspace::default());
            },
            None,
        );
    h.run_steps(3);
    let s = &mut h.state_mut().as_mut().unwrap().session;
    let (track, ids) = populate(s);
    let both = Selection {
        track: Some(track),
        clips: ids.to_vec(),
    };
    s.apply(ModelAction::Select(both.clone())).unwrap();
    let original = s.document().clone();
    let depth = s.undo_len();
    h.key_press(Key::I);
    h.run_steps(4);
    h.get_by_label("2 selected");
    macro_rules! input {
        ($label:expr, $text:expr) => {{
            h.get_by_role_and_label(Role::TextInput, $label).click();
            h.run_steps(2);
            h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
            h.run_steps(2);
            h.event(egui::Event::Text($text.into()));
            h.run_steps(2);
            h.key_press(Key::Enter);
            h.run_steps(2);
        }};
    }
    for invalid in ["-121", "24.0000001", "-1e99"] {
        input!("Gain", invalid);
        let s = &h.state().as_ref().unwrap().session;
        assert!(Arc::ptr_eq(&original, s.document()));
        assert_eq!(s.undo_len(), depth);
    }
    input!("Fade in", "970");
    let s = &h.state().as_ref().unwrap().session;
    assert!(Arc::ptr_eq(&original, s.document()));
    assert_eq!(s.undo_len(), depth);
    input!("Start", "111");
    let s = &mut h.state_mut().as_mut().unwrap().session;
    let c = s.document().tracks()[0].clips();
    assert_eq!((c[0].start(), c[1].start()), (Ticks(111), Ticks(4911)));
    assert_eq!(s.undo_len(), depth + 1);
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(s.document(), &original));
    assert_eq!(s.selection(), both);
    h.run_steps(2);
    input!("Gain", "-3.25");
    input!("Fade out", "149");
    h.get_by_role_and_label(Role::Button, "Linear").click();
    h.run_steps(3);
    let s = &mut h.state_mut().as_mut().unwrap().session;
    for clip in s.document().tracks()[0].clips() {
        assert_eq!(clip.gain_db().get(), -3.25);
        assert_eq!(clip.fade_out(), Ticks(149));
        assert_eq!(clip.fade_shape(), FadeShape::Linear);
    }
    s.apply(ModelAction::Select(Selection::single(ids[0], track)))
        .unwrap();
    h.run_steps(3);
    input!("Duration", "1920");
    input!("Trim left", "240");
    let s = &mut h.state_mut().as_mut().unwrap().session;
    let c = &s.document().tracks()[0].clips()[0];
    assert_eq!(c.start(), Ticks(240));
    assert_eq!(c.length(), Ticks(1680));
    assert_eq!(c.source_offset().get(), 6000);
    s.apply(ModelAction::Select(Selection {
        clips: vec![],
        track: Some(track),
    }))
    .unwrap();
    h.run_steps(3);
    h.get_by_label("ROUTING");
    input!("Name", "Piano");
    input!("Volume", "-2.5");
    input!("Pan", "-50");
    let s = &h.state().as_ref().unwrap().session;
    let t = &s.document().tracks()[0];
    assert_eq!(t.name(), "Piano");
    assert_eq!(t.volume_db().get(), -2.5);
    assert_eq!(t.pan(), -0.5);
    h.get_by_label("Close inspector").click();
    h.run_steps(2);
    assert!(!h.state().as_ref().unwrap().shell.layout.inspector_open);
}
