use super::*;
use rizz_engine::mix::Point;
use rizzdaw_cli::Staging;
use serde_json::json;

#[test]
fn remove_or_move_keyed_insert_is_one_validated_undo_step() {
    use rizz_core::DeviceSlot;
    use rizz_engine::mix::v2::{DeviceKey, Patch, Tap};

    let device = DeviceId::new();
    let source = Track::new(TrackId::new(), "Control", Rgb::new(1, 2, 3));
    let owner =
        Track::new(TrackId::new(), "Signal", Rgb::new(2, 3, 4)).with_devices(vec![Arc::new(
            DeviceSlot::new(device, DeviceKind::Builtin(BuiltinKind::Gate)),
        )]);
    let patch = Patch {
        device_keys: vec![DeviceKey {
            device,
            source: source.id(),
            tap: Tap::PreFader,
        }],
        ..Default::default()
    };
    let keyed = patch.apply(&owner).unwrap();
    let doc = (**DocumentController::empty().document())
        .clone()
        .with_tracks(vec![Arc::new(source.clone()), Arc::new(keyed)]);
    let move_to = |target, index| {
        ModelAction::Edit(EditCommand::MoveDevice {
            device,
            target: DeviceTarget::Track(target),
            index,
        })
    };
    let mut editor = DocumentController::new(Arc::new(doc));
    let read = |editor: &DocumentController| {
        Patch::read(editor.document().track(owner.id()).unwrap()).unwrap()
    };
    assert!(apply_edit(&mut editor, &move_to(source.id(), 4)).is_err());
    assert_eq!(editor.undo_len(), 0);
    assert_eq!(read(&editor), patch);
    apply_edit(&mut editor, &move_to(owner.id(), 0)).unwrap();
    assert_eq!(read(&editor), patch);
    for action in [
        move_to(source.id(), 0),
        ModelAction::Edit(EditCommand::RemoveDevice { device }),
    ] {
        let before = editor.undo_len();
        apply_edit(&mut editor, &action).unwrap();
        assert_eq!(editor.undo_len(), before + 1);
        assert!(read(&editor).device_keys.is_empty());
        assert!(
            editor
                .document()
                .track(owner.id())
                .unwrap()
                .devices()
                .is_empty()
        );
        editor.apply(ModelAction::Undo).unwrap();
        assert_eq!(read(&editor), patch);
        assert_eq!(
            editor.document().track(owner.id()).unwrap().devices()[0].id(),
            device
        );
        editor.apply(ModelAction::Redo).unwrap();
        assert!(read(&editor).device_keys.is_empty());
        editor.apply(ModelAction::Undo).unwrap();
    }
}

fn session(root: &Path) -> Session {
    Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(root)),
        ..Default::default()
    })
    .unwrap()
}

fn patch(s: &Session, index: usize) -> Patch {
    Patch::read(&s.document().tracks()[index]).unwrap()
}

#[test]
fn mixer_revision_guards_multi_send_ghost_and_key_undo() {
    use rizz_core::DeviceSlot;
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = session(root.path());
    let owner = TrackId::new();
    let key = TrackId::new();
    let device = DeviceId::new();
    let color = Rgb::new(20, 30, 40);
    let track = Track::new(owner, "Pad", color)
        .with_devices(vec![Arc::new(DeviceSlot::new(
            device,
            DeviceKind::Builtin(BuiltinKind::Compressor),
        ))])
        .with_passthrough(Passthrough::from_json(
            json!({"org.example.extra":{"keep":7}}).to_string(),
        ));
    let source = Track::new(key, "Ghost", color);
    let doc = (**s.document())
        .clone()
        .with_tracks(vec![Arc::new(track), Arc::new(source)]);
    s.editor = DocumentController::new(Arc::new(doc));
    let room = s.add_return(ReturnKind::Reverb).unwrap();
    let empty = s.add_return(ReturnKind::Empty).unwrap();
    let read = |s: &Session| v2::Patch::read(s.document().track(owner).unwrap()).unwrap();
    let initial = s.undo_len();
    let first = Action::Send {
        index: 0,
        value: Some(SendSlot {
            target: room,
            db: -12.,
            pre: false,
        }),
    };
    let stale = s.mixer_strips()[0].intent(first).unwrap();
    s.apply_mixer_intent(stale).unwrap();
    assert_eq!(patch(&s, 0).send, Some(room));
    let mut before = vec![];
    for action in [
        Action::Send {
            index: 1,
            value: Some(SendSlot {
                target: empty,
                db: 3.,
                pre: true,
            }),
        },
        Action::Duck(Duck {
            source: Some(key),
            muted_trigger: true,
            amount_db: 12.,
            attack_ms: 7.,
            release_ms: 280.,
        }),
        Action::Key {
            device,
            source: Some(key),
        },
    ] {
        before.push(read(&s));
        let intent = s.mixer_strips()[0].intent(action).unwrap();
        s.apply_mixer_intent(intent).unwrap();
        assert!(s.apply_mixer_intent(intent).is_err());
    }
    let p = read(&s);
    assert_eq!(p.sends[0].target, room);
    assert_eq!(
        p.sends[1],
        v2::Send {
            target: empty,
            db: 3.,
            tap: v2::Tap::PreFader
        }
    );
    assert_eq!(p.duck_from, Some(key));
    assert_eq!(p.duck.key_tap, v2::Tap::PreFader);
    assert_eq!(
        p.device_keys,
        vec![v2::DeviceKey {
            device,
            source: key,
            tap: v2::Tap::PostFader
        }]
    );
    assert!(s.check_mix_removal(empty).is_err());
    assert!(s.check_mix_removal(key).is_err());
    let extra: serde_json::Value = serde_json::from_str(
        s.document()
            .track(owner)
            .unwrap()
            .passthrough()
            .as_json()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(extra["org.example.extra"]["keep"], 7);
    assert_eq!(s.undo_len(), initial + 4);
    let mut map = Session::map_fields(&p);
    map.position = Some([22., 35.]);
    s.set_mix_patch(owner, map).unwrap();
    let mut moved = p.clone();
    moved.position = Some([22., 35.]);
    assert_eq!(read(&s), moved);
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(read(&s), p);
    for expected in before.into_iter().rev() {
        s.apply(ModelAction::Undo).unwrap();
        assert_eq!(read(&s), expected);
    }
    s.apply(ModelAction::Undo).unwrap();
    assert!(s.apply_mixer_intent(stale).is_err());
    assert_eq!(s.undo_len(), initial);
}

#[test]
fn duck_slider_drag_makes_one_native_undo_step_on_release() {
    use egui_kittest::{Harness, kittest::Queryable};
    use rizz_ui::views::mixer::MixerView;
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = session(root.path());
    let id = TrackId::new();
    let source = TrackId::new();
    let color = Rgb::new(10, 20, 30);
    let patch = v2::Patch {
        duck_from: Some(source),
        ..Default::default()
    };
    let owner = patch.apply(&Track::new(id, "Lead", color)).unwrap();
    let doc = (**s.document()).clone().with_tracks(vec![
        Arc::new(owner),
        Arc::new(Track::new(source, "Kick", color)),
    ]);
    s.editor = DocumentController::new(Arc::new(doc));
    let read = |s: &Session| v2::Patch::read(s.document().track(id).unwrap()).unwrap();
    let before = read(&s);
    let mut h = Harness::builder()
        .with_size(egui::vec2(500., 320.))
        .with_context_setup(rizz_ui::theme::install)
        .build_ui_state(
            |ui, s: &mut Session| {
                if let Some(intent) = MixerView::routing_controls(ui, &s.mixer_strips()[0]) {
                    s.apply_mixer_intent(intent).unwrap();
                }
            },
            s,
        );
    h.run_steps(3);
    let rect = h
        .get_by_role_and_label(egui::Role::Slider, "Duck dB")
        .rect();
    let point = |x| egui::pos2(rect.left() + x * rect.width(), rect.center().y);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    let start = point(before.duck.amount_db / 24.);
    h.event(egui::Event::PointerMoved(start));
    h.event(button(start, true));
    h.run_steps(2);
    for x in [0.4, 0.6, 0.85] {
        h.event(egui::Event::PointerMoved(point(x)));
        h.run_steps(2);
        assert_eq!(h.state().undo_len(), 0);
        assert_eq!(read(h.state()), before);
    }
    h.event(button(point(0.85), false));
    h.run_steps(3);
    let s = h.state_mut();
    assert_eq!(s.undo_len(), 1);
    assert!(read(s).duck.amount_db > 16.);
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(read(s), before);
}

#[test]
fn mixer_compressor_header_key_uses_native_undo() {
    use egui_kittest::{Harness, kittest::Queryable};
    use rizz_core::DeviceSlot;
    use rizz_ui::views::devices::{DeviceCardData, DeviceChainData, DeviceChainView};
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = session(root.path());
    let device = DeviceId::new();
    let id = TrackId::new();
    let source = TrackId::new();
    let track = Track::new(id, "Lead", Rgb::new(10, 20, 30)).with_devices(vec![Arc::new(
        DeviceSlot::new(device, DeviceKind::Builtin(BuiltinKind::Compressor)),
    )]);
    let doc = (**s.document()).clone().with_tracks(vec![
        Arc::new(track),
        Arc::new(Track::new(source, "Kick", Rgb::new(30, 20, 10))),
    ]);
    s.editor = DocumentController::new(Arc::new(doc));
    let chain = DeviceChainData {
        target: DeviceTarget::Track(id),
        owner_name: Some("Lead".into()),
        sample_rate: 48000,
        devices: vec![DeviceCardData::builtin(
            device,
            BuiltinKind::Compressor,
            &[],
        )],
        available_devices: vec![],
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(820., 480.))
        .with_context_setup(rizz_ui::theme::install)
        .build_ui_state(
            move |ui, (s, view): &mut (Session, DeviceChainView)| {
                let (_, edit) = view.show_routed(ui, &chain, s.mixer_strips().first());
                if let Some(intent) = edit {
                    s.apply_mixer_intent(intent).unwrap();
                }
            },
            (s, DeviceChainView::new()),
        );
    h.run_steps(3);
    // The separate internal/external detector control is also labelled Key.
    h.get_by_role_and_label(egui::Role::Button, "Key").click();
    h.run_steps(4);
    h.get_by_label("Kick").click();
    h.run_steps(4);
    let s = &mut h.state_mut().0;
    assert_eq!(s.undo_len(), 1);
    let read = |s: &Session| {
        v2::Patch::read(s.document().track(id).unwrap())
            .unwrap()
            .device_keys
    };
    assert_eq!(
        read(s),
        [v2::DeviceKey {
            device,
            source,
            tap: v2::Tap::PostFader
        }]
    );
    s.apply(ModelAction::Undo).unwrap();
    assert!(read(s).is_empty());
}

#[test]
#[ignore = "build the normal rizz-test-plugin first"]
fn mixer_plugin_header_key_uses_native_undo_and_rejects_stale_picker() {
    use egui_kittest::{Harness, kittest::Queryable};
    use rizz_core::DeviceSlot;
    use rizz_ui::views::devices::{DeviceCardData, DeviceChainData, DeviceChainView};

    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = session(root.path());
    s.plugins.host = crate::audio::tests::host_with_fixture(root.path());
    let plugin_id = "org.rizzdaw.test-plugin";
    let instance = s.plugins.host.instantiate(plugin_id).unwrap();
    let device = DeviceId::new();
    let id = TrackId::new();
    let source = TrackId::new();
    let slot = DeviceSlot::new(
        device,
        DeviceKind::Clap {
            plugin_id: plugin_id.into(),
            plugin_name: "Test effect".into(),
            instance,
            state: None,
        },
    );
    let track = Track::new(id, "Lead", Rgb::new(10, 20, 30)).with_devices(vec![Arc::new(slot)]);
    let doc = (**s.document()).clone().with_tracks(vec![
        Arc::new(track),
        Arc::new(Track::new(source, "Kick", Rgb::new(30, 20, 10))),
    ]);
    s.plugins.remember_states(&doc);
    s.editor = DocumentController::new(Arc::new(doc));
    let chain = DeviceChainData {
        target: DeviceTarget::Track(id),
        owner_name: Some("Lead".into()),
        sample_rate: 48000,
        devices: vec![DeviceCardData {
            id: device,
            type_id: "clap".into(),
            title: "Test effect".into(),
            enabled: true,
            params: vec![],
            latency_samples: 0,
            compressor: None,
            key_peak: None,
            plugin_key_refusal: None,
        }],
        available_devices: vec![],
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(820., 480.))
        .with_context_setup(rizz_ui::theme::install)
        .build_ui_state(
            move |ui, (s, view, last): &mut (Session, DeviceChainView, Option<Intent>)| {
                let (_, edit) = view.show_routed(ui, &chain, s.mixer_strips().first());
                if let Some(intent) = edit {
                    s.apply_mixer_intent(intent).unwrap();
                    *last = Some(intent);
                }
            },
            (s, DeviceChainView::new(), None),
        );
    h.run_steps(3);
    h.get_by_role_and_label(egui::Role::Button, "Key").click();
    h.run_steps(4);
    assert_eq!(h.state().0.undo_len(), 0);
    h.get_by_label("Kick").click();
    h.run_steps(4);
    let (s, _, last) = h.state_mut();
    let stale = last.take().expect("plugin picker emitted a routing intent");
    let keys = |s: &Session| {
        v2::Patch::read(s.document().track(id).unwrap())
            .unwrap()
            .device_keys
    };
    let expected = v2::DeviceKey {
        device,
        source,
        tap: v2::Tap::PostFader,
    };
    assert_eq!(s.undo_len(), 1);
    assert_eq!(keys(s).as_slice(), std::slice::from_ref(&expected));
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(s.undo_len(), 0);
    assert!(keys(s).is_empty());
    // The same binding is valid again, but the original menu revision is not.
    assert!(s.apply_mixer_intent(stale).is_err());
    assert!(keys(s).is_empty());
    assert_eq!(s.undo_len(), 0);
    s.apply(ModelAction::Redo).unwrap();
    assert_eq!(keys(s), [expected]);
    assert_eq!(s.undo_len(), 1);
}

#[test]
fn folders_save_reopen_ungroup_without_rerouting_or_submitting_a_plan() {
    use rizz_ui::model::folders::FolderEdit;
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = session(root.path());
    let path = root.path().join("folders.rizz");
    let a = s.add_mix_bus(Role::Group).unwrap();
    let b = s.add_mix_bus(Role::Echo).unwrap();
    let c = s.add_mix_bus(Role::Group).unwrap();
    let routing = Patch {
        role: Role::Group,
        output: Some(c),
        send: Some(b),
        ..Default::default()
    };
    s.set_mix_patch(a, routing.clone()).unwrap();
    s.tick().unwrap();
    let plans = s.plan_submissions();
    let before = s.document().clone();
    let set = ModelAction::Folder(FolderEdit::Set {
        previous: None,
        name: "Parts".into(),
        tracks: vec![a, c],
    });
    s.apply(set.clone()).unwrap();
    s.apply(ModelAction::Folder(FolderEdit::Toggle("Parts".into())))
        .unwrap();
    s.tick().unwrap();
    assert_eq!(s.plan_submissions(), plans);
    assert_eq!(patch(&s, 0), routing);
    assert!(Arc::ptr_eq(&before.tracks()[1], &s.document().tracks()[1]));
    s.apply(ModelAction::Undo).unwrap();
    assert!(!s.doc().tracks[0].folded());
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&before, s.document()));
    s.apply(ModelAction::Redo).unwrap();
    s.apply(ModelAction::Redo).unwrap();
    s.save_as(&path).unwrap();
    s.finish_save().unwrap();
    s.open(&path).unwrap();
    assert_eq!(
        s.doc()
            .tracks
            .iter()
            .map(|t| (t.id, t.folded()))
            .collect::<Vec<_>>(),
        [(a, true), (b, false), (c, true)]
    );
    assert_eq!(patch(&s, 0), routing);
    assert!(s.apply(set).is_err());
    assert!(!s.is_dirty());
    s.apply(ModelAction::Folder(FolderEdit::Ungroup("Parts".into())))
        .unwrap();
    assert!(s.is_dirty());
    s.save_as(&path).unwrap();
    s.finish_save().unwrap();
    s.open(&path).unwrap();
    assert!(s.doc().tracks.iter().all(|t| t.folder.is_none()));
    assert_eq!(patch(&s, 0), routing);
}

#[test]
fn atomic_history_rebuilds_on_metadata_and_rejects_bad_edits() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = session(root.path());
    let group = s.add_mix_bus(Role::Group).unwrap();
    assert_eq!(s.selection().track, Some(group));
    assert_eq!(patch(&s, 0).role, Role::Group);
    assert_eq!(s.undo_len(), 1);
    s.apply(ModelAction::Undo).unwrap();
    assert!(s.doc().tracks.is_empty());
    assert!(!s.is_dirty());
    s.apply(ModelAction::Redo).unwrap();
    let echo = s.add_mix_bus(Role::Echo).unwrap();
    s.tick().unwrap();
    let count = s.plan_submissions();
    let p = Patch {
        role: Role::Group,
        send: Some(echo),
        position: Some([10., 12.]),
        volume: vec![Point {
            tick: 120,
            value: -6.,
        }],
        ..Default::default()
    };
    s.set_mix_patch(group, p.clone()).unwrap();
    s.tick().unwrap();
    assert_eq!(s.plan_submissions(), count + 1);
    let doc = s.document().clone();
    s.set_mix_patch(group, p.clone()).unwrap();
    assert!(
        s.set_mix_patch(
            echo,
            Patch {
                role: Role::Echo,
                output: Some(group),
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        s.apply(ModelAction::Edit(EditCommand::RemoveTrack { track: echo }))
            .is_err()
    );
    assert!(
        s.set_mix_patch(
            group,
            Patch {
                send_db: 1.,
                ..p.clone()
            }
        )
        .is_err()
    );
    assert_eq!(s.undo_len(), 3);
    assert!(Arc::ptr_eq(s.document(), &doc));
    s.set_mix_patch(
        echo,
        Patch {
            position: Some([-20., 255.]),
            ..patch(&s, 1)
        },
    )
    .unwrap();
    s.reset_mix_positions().unwrap();
    assert_eq!(
        patch(&s, 0),
        Patch {
            position: None,
            ..p.clone()
        }
    );
    assert_eq!(patch(&s, 1).position, None);
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(patch(&s, 0), p);
    assert_eq!(patch(&s, 1).position, Some([-20., 255.]));
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(s.document(), &doc));
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(patch(&s, 0).send, None);
    s.apply(ModelAction::Redo).unwrap();
    assert!(Arc::ptr_eq(s.document(), &doc));
}

#[test]
fn save_reopen_and_clear_preserve_foreign_fields() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = session(root.path());
    let path = root.path().join("mix.rizz");
    let id = TrackId::new();
    let track = Track::new(id, "Vocals", Rgb { r: 0, g: 0, b: 0 });
    let doc = Arc::new(
        (*project::untitled())
            .clone()
            .with_tracks(vec![Arc::new(track)]),
    );
    let foreign = json!({"reserved": [true, u64::MAX, null]});
    let mut ext = Extensions::default();
    ext.tracks
        .entry(id)
        .or_default()
        .insert("future".into(), foreign.clone());
    s.reset(doc, ext, None, false, false).unwrap();
    s.set_studio_data(json!({"song": 3})).unwrap();
    let group = s.add_mix_bus(Role::Group).unwrap();
    let p = Patch {
        output: Some(group),
        pan: vec![Point {
            tick: 960,
            value: -0.3,
        }],
        ..Default::default()
    };
    s.set_mix_patch(id, p.clone()).unwrap();
    s.save_as(&path).unwrap();
    assert!(s.add_mix_bus(Role::Room).is_err());
    s.finish_save().unwrap();
    s.open(&path).unwrap();
    assert_eq!(patch(&s, 0), p);
    assert_eq!(patch(&s, 1).role, Role::Group);
    let before = s.document().clone();
    for bad in ["   ", "a\nb", &"é".repeat(129)] {
        assert!(s.rename_mix_track(id, bad).is_err());
    }
    assert!(s.rename_mix_track(TrackId::new(), "Missing").is_err());
    s.rename_mix_track(id, "  Vocals  ").unwrap();
    assert!(Arc::ptr_eq(&before, s.document()));
    s.rename_mix_track(id, "  Lead voix  ").unwrap();
    assert_eq!(s.undo_len(), 1);
    assert_eq!(s.doc().tracks[0].name, "Lead voix");
    assert_eq!(patch(&s, 0), p);
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&before, s.document()));
    s.apply(ModelAction::Redo).unwrap();
    s.rename_mix_track(group, "Ensemble").unwrap();
    s.set_mix_patch(id, Patch::default()).unwrap();
    s.save_as(&path).unwrap();
    s.finish_save().unwrap();
    s.open(&path).unwrap();
    assert_eq!(patch(&s, 0), Patch::default());
    assert_eq!(s.doc().tracks[0].name, "Lead voix");
    assert_eq!(s.doc().tracks[1].name, "Ensemble");
    assert_eq!(s.doc().tracks[1].id, group);
    assert_eq!(s.extensions.tracks[&id]["future"], foreign);
    assert_eq!(s.studio_data(), Some(&json!({"song": 3})));
    s.apply(ModelAction::BeginGesture("Drag".into())).unwrap();
    assert!(s.rename_mix_track(id, "Busy").is_err());
    assert!(s.set_mix_patch(id, p.clone()).is_err());
    s.apply(ModelAction::EndGesture).unwrap();
    s.read_only = true;
    assert!(s.rename_mix_track(id, "Locked").is_err());
    assert!(s.set_mix_patch(id, p).is_err());
    assert!(s.reset_mix_positions().is_err());
    assert!(s.add_mix_bus(Role::Group).is_err());
    assert!(!s.is_dirty());
}
