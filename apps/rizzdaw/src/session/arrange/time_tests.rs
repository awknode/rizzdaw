use super::time::{self, TimeOp};
use super::*;
use rizz_core::document::Blake3Hex;
use rizz_core::{
    BuiltinKind, DeviceId, MediaId, MediaRef, Passthrough, PluginInstanceId, Rgb, TrackId,
};
use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
use rizz_engine::mix::{Patch, Point as MixPoint};
use rizz_engine::{modulators, rack::macro_lanes};
use serde_json::{Value, json};

fn make_editor(clips: &[(i64, i64)], cues: bool) -> DocumentController {
    let media_id = MediaId::new();
    let media = MediaRef::new(
        media_id,
        "/audio/test.wav",
        Blake3Hex::new("a".repeat(64)).unwrap(),
        2,
        44100,
        44100 * 60,
    )
    .unwrap();
    let mut track = Track::new(TrackId::new(), "Lead", Rgb::new(1, 2, 3));
    for &(start, len) in clips {
        let clip = Clip::new(ClipId::new(), media_id, Ticks(start), Ticks(len))
            .unwrap()
            .with_passthrough(Passthrough::from_json(r#"{"opaque":42}"#));
        track = track.with_clip(Arc::new(clip));
    }
    let instance = PluginInstanceId::new();
    let live = json!({
        "future": {"keep": [7, 8]},
        "org.rizzdaw.live-params": {"version": 1, "instance": instance, "points": [
            {"tick": 960, "id": 1, "value": 0.25},
            {"tick": 3840, "id": 1, "value": 0.5},
            {"tick": 7000, "id": 1, "value": 0.75},
            {"tick": 9000, "id": 1, "value": 0.9}
        ]}
    });
    track = track.with_passthrough(Passthrough::from_json(live.to_string()));
    let mut lanes = Lanes::default();
    lanes.lanes.push(Lane {
        device: DeviceId::new(),
        parameter: Parameter::Builtin {
            kind: BuiltinKind::GainPan,
            key: "gain_db".into(),
        },
        points: vec![
            Point {
                tick: 960,
                value: -6.,
                shape: Shape::Linear,
            },
            Point {
                tick: 3840,
                value: -3.,
                shape: Shape::Linear,
            },
            Point {
                tick: 7000,
                value: 0.,
                shape: Shape::Step,
            },
        ],
    });
    let lane_data = lanes.apply(&track).unwrap();
    track = track.with_passthrough(lane_data);
    let patch = Patch {
        volume: vec![
            MixPoint {
                tick: 0,
                value: -3.,
            },
            MixPoint {
                tick: 3840,
                value: 0.,
            },
        ],
        pan: vec![MixPoint {
            tick: 7000,
            value: 0.5,
        }],
        cutoff: vec![MixPoint {
            tick: 960,
            value: 1000.,
        }],
        ..Default::default()
    };
    let track = patch.apply(&track).unwrap();
    let mut doc = (**DocumentController::empty().document()).clone();
    doc = doc
        .with_media(Arc::new(media))
        .with_track(Arc::new(track))
        .with_loop(Some((Ticks(0), Ticks(7680))), true)
        .unwrap();
    let envelope = if cues {
        json!({
            "future": {"keep": true},
            "org.other": 9,
            "extensions": {
                "org.example.future": {"x": 1},
                "org.rizzdaw.sections": {"version": 1, "cues": [
                    {"label": "M1", "color": 0, "start_ticks": 960},
                    {"label": "M2", "color": 0, "start_ticks": 3840},
                    {"label": "A", "color": 1, "start_ticks": 3000, "end_ticks": 5000},
                    {"label": "B", "color": 2, "start_ticks": 6000, "end_ticks": 7680}
                ]}
            }
        })
    } else {
        json!({"future": {"keep": true}, "org.other": 9})
    };
    DocumentController::new(Arc::new(
        doc.with_passthrough(Passthrough::from_json(envelope.to_string())),
    ))
}

fn spans(editor: &DocumentController) -> Vec<(i64, i64)> {
    let track = &editor.document().tracks()[0];
    track
        .clips()
        .iter()
        .map(|c| (c.start().get(), c.length().get()))
        .collect()
}

fn json_of(text: Option<&str>) -> Value {
    serde_json::from_str(text.unwrap_or("{}")).unwrap()
}

fn live_ticks(editor: &DocumentController) -> Vec<i64> {
    let track = &editor.document().tracks()[0];
    json_of(track.passthrough().as_json())["org.rizzdaw.live-params"]["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["tick"].as_i64().unwrap())
        .collect()
}

fn cue_spans(editor: &DocumentController) -> Vec<(i64, Option<i64>)> {
    let doc = json_of(editor.document().passthrough().as_json());
    let mut cues: Vec<_> = doc["extensions"]["org.rizzdaw.sections"]["cues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["start_ticks"].as_i64().unwrap(), c["end_ticks"].as_i64()))
        .collect();
    cues.sort();
    cues
}

#[test]
fn insert_bar_splits_crossing_clip_and_moves_every_anchor() {
    let mut editor = make_editor(&[(0, 960), (2000, 4000), (3840, 960), (6000, 1680)], true);
    time::apply(
        &mut editor,
        TimeOp::Insert {
            at: 3840,
            len: 3840,
        },
    )
    .unwrap();
    assert_eq!(
        spans(&editor),
        vec![
            (0, 960),
            (2000, 1840),
            (7680, 2160),
            (7680, 960),
            (9840, 1680)
        ]
    );
    let track = &editor.document().tracks()[0];
    let map = ConstantTempoMap::new(editor.document().tempo(), 44100).unwrap();
    let right = track
        .clips()
        .iter()
        .find(|c| c.start().get() == 7680 && c.length().get() == 2160)
        .unwrap();
    assert_eq!(right.source_offset(), map.ticks_to_samples(Ticks(1840)));
    assert!(
        track
            .clips()
            .iter()
            .all(|c| c.passthrough().as_json().unwrap().contains("opaque"))
    );
    let lanes = Lanes::read(track).unwrap();
    assert_eq!(
        lanes.lanes[0]
            .points
            .iter()
            .map(|p| p.tick)
            .collect::<Vec<_>>(),
        [960, 7680, 10840]
    );
    let patch = Patch::read(track).unwrap();
    assert_eq!(
        patch.volume.iter().map(|p| p.tick).collect::<Vec<_>>(),
        [0, 7680]
    );
    assert_eq!(
        patch.pan.iter().map(|p| p.tick).collect::<Vec<_>>(),
        [10840]
    );
    assert_eq!(
        patch.cutoff.iter().map(|p| p.tick).collect::<Vec<_>>(),
        [960]
    );
    assert_eq!(live_ticks(&editor), [960, 7680, 10840, 12840]);
    assert_eq!(
        editor.document().loop_range(),
        Some((Ticks(0), Ticks(11520)))
    );
    assert_eq!(
        cue_spans(&editor),
        vec![
            (960, None),
            (3000, Some(8840)),
            (7680, None),
            (9840, Some(11520))
        ]
    );
    let doc = json_of(editor.document().passthrough().as_json());
    assert_eq!(doc["future"], json!({"keep": true}));
    assert_eq!(doc["org.other"], json!(9));
    assert_eq!(doc["extensions"]["org.example.future"], json!({"x": 1}));
    let track = &editor.document().tracks()[0];
    let meta = json_of(track.passthrough().as_json());
    assert_eq!(meta["future"], json!({"keep": [7, 8]}));
}

#[test]
fn v2_track_and_legacy_track_share_history_without_touching_return_or_key_routes() {
    use rizz_core::{DeviceKind, DeviceSlot};
    use rizz_engine::mix::v2::{self, DeviceKey, Role, Send, Tap};

    let base = make_editor(&[(0, 10000)], true);
    let track = |name| Track::new(TrackId::new(), name, Rgb::new(1, 2, 3));
    let bus = |name| {
        v2::Patch {
            role: Role::Return,
            ..Default::default()
        }
        .apply(&track(name))
        .unwrap()
    };
    let (a, b) = (bus("Room"), bus("Plate"));
    let gate = DeviceId::new();
    let owner = track("Bass").with_devices(vec![Arc::new(DeviceSlot::new(
        gate,
        DeviceKind::Builtin(BuiltinKind::Gate),
    ))]);
    let lead = &base.document().tracks()[0];
    let patch = v2::Patch {
        sends: vec![
            Send {
                target: a.id(),
                db: -5.,
                tap: Tap::PreFader,
            },
            Send {
                target: b.id(),
                db: -10.,
                tap: Tap::PostFader,
            },
        ],
        device_keys: vec![DeviceKey {
            device: gate,
            source: lead.id(),
            tap: Tap::PreFader,
        }],
        volume: vec![MixPoint {
            tick: 3840,
            value: -9.,
        }],
        pan: vec![MixPoint {
            tick: 7679,
            value: 0.25,
        }],
        cutoff: vec![MixPoint {
            tick: 7680,
            value: 900.,
        }],
        ..Default::default()
    };
    let before = Arc::new((**base.document()).clone().with_tracks(vec![
        lead.clone(),
        Arc::new(patch.apply(&owner).unwrap()),
        a.into(),
        b.into(),
    ]));
    rizz_engine::mix::validate_graph(&before).unwrap();
    for (op, volume, pan, cutoff) in [
        (
            TimeOp::Insert {
                at: 3840,
                len: 3840,
            },
            vec![7680],
            vec![11519],
            11520,
        ),
        (
            TimeOp::Delete {
                at: 3840,
                len: 3840,
            },
            vec![],
            vec![],
            3840,
        ),
        (
            TimeOp::Duplicate {
                start: 3840,
                end: 7680,
            },
            vec![3840, 7680],
            vec![7679, 11519],
            11520,
        ),
    ] {
        let mut editor = DocumentController::new(before.clone());
        time::apply(&mut editor, op).unwrap();
        let after = editor.document().clone();
        rizz_engine::mix::validate_graph(&after).unwrap();
        let mut expected = patch.clone();
        expected.volume = volume
            .into_iter()
            .map(|tick| MixPoint { tick, value: -9. })
            .collect();
        expected.pan = pan
            .into_iter()
            .map(|tick| MixPoint { tick, value: 0.25 })
            .collect();
        expected.cutoff[0].tick = cutoff;
        assert_eq!(v2::Patch::read(&after.tracks()[1]).unwrap(), expected);
        assert_ne!(
            Patch::read(&after.tracks()[0]).unwrap(),
            Patch::read(lead).unwrap()
        );
        assert_eq!(&after.tracks()[2..], &before.tracks()[2..]);
        assert_eq!(editor.undo_len(), 1);
        editor.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(editor.document(), &before));
        editor.apply(ModelAction::Redo).unwrap();
        assert!(Arc::ptr_eq(editor.document(), &after));
    }
}

#[test]
fn multi_cue_edits_and_clips_share_one_undo_and_redo() {
    for op in [
        TimeOp::Insert {
            at: 3840,
            len: 3840,
        },
        TimeOp::Delete {
            at: 3840,
            len: 3840,
        },
        TimeOp::Duplicate {
            start: 3840,
            end: 7680,
        },
    ] {
        let mut editor = make_editor(&[(0, 10000), (8000, 400)], true);
        let before = Arc::clone(editor.document());
        let old_cues = cue_spans(&editor);
        let old_clips = spans(&editor);
        time::apply(&mut editor, op).unwrap();
        let after = Arc::clone(editor.document());
        assert_ne!(cue_spans(&editor), old_cues);
        assert_ne!(spans(&editor), old_clips);
        assert_eq!(editor.undo_len(), 1);
        editor.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(&before, editor.document()));
        assert_eq!(editor.undo_len(), 0);
        // A late failure after staging the loop and a real lane replacement
        // must preserve the redo branch and leave no queued updates.
        let generation = editor.edit_generation();
        let id = before.tracks()[0].id();
        for other in [id, TrackId::new()] {
            let data = Passthrough::from_json("{}");
            assert!(
                editor
                    .commit_timeline(
                        "Rejected",
                        &[Edit::SetLoop {
                            range: None,
                            enabled: false
                        }],
                        vec![(id, data.clone()), (other, data)],
                        None
                    )
                    .is_err()
            );
            assert_eq!(editor.edit_generation(), generation);
            assert!(Arc::ptr_eq(&before, editor.document()));
            assert_eq!(editor.undo_len(), 0);
        }
        editor.apply(ModelAction::Redo).unwrap();
        assert!(Arc::ptr_eq(&after, editor.document()));
        assert_eq!(editor.undo_len(), 1);
    }
}

#[test]
fn invalid_final_sheet_cannot_commit_an_earlier_loop_change() {
    let mut editor = make_editor(&[(0, 960)], true);
    let before = Arc::clone(editor.document());
    let generation = editor.edit_generation();
    let duplicate = rizz_ui::model::sections::Cue {
        label: "Repeated marker".into(),
        color: 0,
        start_ticks: 123,
        end_ticks: None,
    };
    let result = editor.commit_timeline(
        "Invalid sheet",
        &[Edit::SetLoop {
            range: None,
            enabled: false,
        }],
        vec![],
        Some(vec![duplicate.clone(), duplicate]),
    );
    assert!(result.is_err());
    assert!(Arc::ptr_eq(&before, editor.document()));
    assert_eq!(editor.edit_generation(), generation);
    assert_eq!(editor.undo_len(), 0);
}

#[test]
fn clip_and_automation_edit_is_one_undo_without_project_cues() {
    let mut editor = make_editor(&[(0, 960), (2000, 4000), (3840, 960)], false);
    let before = editor.document().clone();
    time::apply(
        &mut editor,
        TimeOp::Insert {
            at: 3840,
            len: 3840,
        },
    )
    .unwrap();
    assert_eq!(editor.undo_len(), 1);
    editor.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&before, editor.document()));
    editor.apply(ModelAction::Redo).unwrap();
    assert_eq!(editor.undo_len(), 1);
    assert_eq!(
        spans(&editor),
        vec![(0, 960), (2000, 1840), (7680, 2160), (7680, 960)]
    );
}

#[test]
fn delete_bar_splits_crossing_clip_and_removes_covered_anchors() {
    let mut editor = make_editor(&[(0, 10000), (8000, 400)], true);
    time::apply(
        &mut editor,
        TimeOp::Delete {
            at: 3840,
            len: 3840,
        },
    )
    .unwrap();
    assert_eq!(spans(&editor), vec![(0, 3840), (3840, 2320), (4160, 400)]);
    let track = &editor.document().tracks()[0];
    let map = ConstantTempoMap::new(editor.document().tempo(), 44100).unwrap();
    let right = track
        .clips()
        .iter()
        .find(|c| c.start().get() == 3840 && c.length().get() == 2320)
        .unwrap();
    assert_eq!(right.source_offset(), map.ticks_to_samples(Ticks(7680)));
    let lanes = Lanes::read(track).unwrap();
    assert_eq!(
        lanes.lanes[0]
            .points
            .iter()
            .map(|p| p.tick)
            .collect::<Vec<_>>(),
        [960]
    );
    let patch = Patch::read(track).unwrap();
    assert_eq!(patch.volume.iter().map(|p| p.tick).collect::<Vec<_>>(), [0]);
    assert!(patch.pan.is_empty());
    assert_eq!(
        patch.cutoff.iter().map(|p| p.tick).collect::<Vec<_>>(),
        [960]
    );
    assert_eq!(live_ticks(&editor), [960, 5160]);
    assert_eq!(
        editor.document().loop_range(),
        Some((Ticks(0), Ticks(3840)))
    );
    assert_eq!(cue_spans(&editor), vec![(960, None), (3000, Some(3840))]);
    let meta = json_of(track.passthrough().as_json());
    assert_eq!(meta["future"], json!({"keep": [7, 8]}));
}

#[test]
fn duplicate_section_copies_clips_cues_and_automation_with_fresh_ids() {
    let mut editor = make_editor(
        &[(4000, 1000), (7000, 2000), (1000, 500), (8000, 500)],
        true,
    );
    let old_ids: Vec<_> = editor.document().tracks()[0]
        .clips()
        .iter()
        .map(|c| c.id())
        .collect();
    time::apply(
        &mut editor,
        TimeOp::Duplicate {
            start: 3840,
            end: 7680,
        },
    )
    .unwrap();
    assert_eq!(
        spans(&editor),
        vec![
            (1000, 500),
            (4000, 1000),
            (7000, 680),
            (7840, 1000),
            (10840, 680),
            (11520, 1320),
            (11840, 500)
        ]
    );
    let clips = &editor.document().tracks()[0].clips();
    assert_eq!(clips[0].id(), old_ids[0]);
    assert_eq!(clips[1].id(), old_ids[1]);
    assert_eq!(clips[2].id(), old_ids[2]);
    assert_eq!(clips[6].id(), old_ids[3]);
    assert!(!old_ids.contains(&clips[3].id()));
    assert!(!old_ids.contains(&clips[4].id()));
    assert!(!old_ids.contains(&clips[5].id()));
    assert!(
        clips
            .iter()
            .all(|c| c.passthrough().as_json().unwrap().contains("opaque"))
    );
    let track = &editor.document().tracks()[0];
    let lanes = Lanes::read(track).unwrap();
    assert_eq!(
        lanes.lanes[0]
            .points
            .iter()
            .map(|p| p.tick)
            .collect::<Vec<_>>(),
        [960, 3840, 7000, 7680, 10840]
    );
    let patch = Patch::read(track).unwrap();
    assert_eq!(
        patch.volume.iter().map(|p| p.tick).collect::<Vec<_>>(),
        [0, 3840, 7680]
    );
    assert_eq!(
        patch.pan.iter().map(|p| p.tick).collect::<Vec<_>>(),
        [7000, 10840]
    );
    assert_eq!(live_ticks(&editor), [960, 3840, 7000, 7680, 10840, 12840]);
    assert_eq!(
        editor.document().loop_range(),
        Some((Ticks(0), Ticks(7680)))
    );
    assert_eq!(
        cue_spans(&editor),
        vec![
            (960, None),
            (3000, Some(5000)),
            (3840, None),
            (6000, Some(7680)),
            (7680, None),
            (9840, Some(11520))
        ]
    );
    let doc = json_of(editor.document().passthrough().as_json());
    assert_eq!(doc["extensions"]["org.example.future"], json!({"x": 1}));
    assert_eq!(doc["future"], json!({"keep": true}));
}

#[test]
fn duplicate_section_reopens_snapped_note_ends_and_automation_after_one_undo() {
    use crate::project::DspCodec;
    use rizz_engine::music::pattern::{Note, Pattern};
    use rizz_persist::{Extensions, SaveOptions, open_project, save_atomic};

    // The last onset ties forward to 3600; its gate must stop at the loop seam.
    let note = |start, duration, key| Note {
        start,
        duration,
        key,
        velocity: 100,
    };
    let mut pattern = Pattern {
        bars: 1,
        step: 240,
        notes: vec![note(1, 240, 60), note(3480, 360, 67)],
        ..Default::default()
    };
    pattern.quantize();
    let fields = json!({"org.rizzdaw.pattern": {
        "version": 1, "instrument": "synth", "midi": pattern
    }});
    let base = make_editor(&[(3840, 3840)], false);
    let source = &base.document().tracks()[0];
    let clip = (*source.clips()[0])
        .clone()
        .with_passthrough(Passthrough::from_json(fields.to_string()));
    let point = |tick, value| MixPoint { tick, value };
    let patch = Patch {
        volume: vec![point(3840, -6.), point(7679, -3.), point(7680, -9.)],
        ..Default::default()
    };
    let track = patch
        .apply(source)
        .unwrap()
        .with_clips(vec![Arc::new(clip)]);
    // Replace make_editor's synthetic top-level fields with a persistable section.
    let sheet = json!({"extensions": {"org.rizzdaw.sections": {"version": 1, "cues": [
        {"label": "A", "color": 1, "start_ticks": 3840, "end_ticks": 7680}
    ]}}});
    let before = Arc::new(
        (**base.document())
            .clone()
            .with_passthrough(Passthrough::from_json(sheet.to_string()))
            .with_tracks(vec![Arc::new(track)]),
    );
    let mut editor = DocumentController::new(before.clone());
    time::apply(
        &mut editor,
        TimeOp::Duplicate {
            start: 3840,
            end: 7680,
        },
    )
    .unwrap();
    assert_eq!(editor.undo_len(), 1);
    let after = editor.document().clone();
    editor.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(editor.document(), &before));
    editor.apply(ModelAction::Redo).unwrap();
    assert!(Arc::ptr_eq(editor.document(), &after));

    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let path = root.path().join("section.rizz");
    save_atomic(
        &path,
        editor.document(),
        &Extensions::default(),
        &DspCodec,
        &SaveOptions::default(),
    )
    .unwrap();
    let reopened = open_project(&path, &DspCodec).unwrap();
    for doc in [&after, &reopened.document] {
        assert!(doc.loop_enabled());
        assert_eq!(doc.loop_range(), Some((Ticks(0), Ticks(7680))));
        let track = &doc.tracks()[0];
        let clips = track.clips();
        assert_eq!(clips.len(), 2);
        assert_ne!(clips[0].id(), clips[1].id());
        let mut events = Vec::new();
        for clip in clips {
            assert_eq!(clip.source_offset(), Samples(0));
            assert_eq!(clip.length(), Ticks(3840));
            let fields = json_of(clip.passthrough().as_json());
            let pattern = Pattern::decode(&fields["org.rizzdaw.pattern"]["midi"]).unwrap();
            for note in pattern.notes {
                let on = clip.start().get() + i64::from(note.start);
                events.push((on, on + i64::from(note.duration), note.key));
            }
        }
        assert_eq!(
            events,
            [
                (3840, 4080, 60),
                (7440, 7680, 67),
                (7680, 7920, 60),
                (11280, 11520, 67)
            ]
        );
        // The point at the exclusive end moves once; it isn't copied into the seam.
        assert_eq!(
            Patch::read(track).unwrap().volume,
            [
                point(3840, -6.),
                point(7679, -3.),
                point(7680, -6.),
                point(11519, -3.),
                point(11520, -9.)
            ]
        );
    }
}

#[test]
fn rendered_delete_inside_fades_keeps_outer_shapes_and_native_offset() {
    use rizz_engine::{
        DspProcessorFactory, EngineConfig, NoPlugins, OfflineRenderer,
        adapters::{MediaBuffer, MediaProvider},
        compile,
    };
    struct Dc(Vec<f32>);
    impl MediaBuffer for Dc {
        fn channel_count(&self) -> usize {
            2
        }
        fn frames(&self) -> usize {
            self.0.len()
        }
        fn channel(&self, _: usize) -> &[f32] {
            &self.0
        }
    }
    struct Media;
    impl MediaProvider for Media {
        fn decoded(&self, _: &MediaRef, rate: u32) -> Option<Arc<dyn MediaBuffer>> {
            assert_eq!(rate, 44100);
            Some(Arc::new(Dc(vec![0.5; 100000])))
        }
    }
    // At 120 bpm/44.1 kHz, 161 ticks = 3697.96875 frames. Delete one
    // bar from the middle, cutting through both 320-tick outer fades.
    let base = make_editor(&[(0, 4162)], false);
    let doc = base.document();
    let t = &doc.tracks()[0];
    for (shape, midpoint) in [
        (FadeShape::Linear, 0.5),
        (FadeShape::EqualPower, std::f32::consts::FRAC_1_SQRT_2),
    ] {
        let c = (*t.clips()[0])
            .clone()
            .with_source_offset(Samples(7))
            .unwrap()
            .with_fades(Ticks(320), Ticks(320), shape)
            .unwrap();
        let track = Track::new(t.id(), "DC", Rgb::new(1, 2, 3)).with_clip(Arc::new(c));
        let before = Arc::new(
            (**doc)
                .clone()
                .with_tracks(vec![track.into()])
                .with_loop(None, false)
                .unwrap(),
        );
        let mut editor = DocumentController::new(before.clone());
        time::apply(&mut editor, TimeOp::Delete { at: 161, len: 3840 }).unwrap();
        let clips = editor.document().tracks()[0].clips();
        assert_eq!(clips[1].source_offset(), Samples(91905));
        assert_eq!(
            (clips[0].fade_out(), clips[1].fade_in()),
            (Ticks(0), Ticks(0))
        );
        let plan = compile(
            editor.document(),
            &Media,
            &DspProcessorFactory,
            &NoPlugins,
            EngineConfig::new(44100, 480),
        )
        .unwrap();
        let mut renderer = OfflineRenderer::new(Arc::new(plan), 480).unwrap();
        let (l, r) = renderer.render(7400);
        for channel in [l, r] {
            let full = channel[3698];
            assert!(full > 0.1);
            assert_eq!(channel[0], 0.);
            for frame in [1849, 5547] {
                assert!((channel[frame] / full - midpoint).abs() < 1e-4);
            }
            assert!((channel[3697] / full - 1.).abs() < 0.001);
            assert!(channel[7395].abs() < 0.001);
            assert_eq!(channel[7396], 0.);
        }
        editor.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(editor.document(), &before));
    }
}

#[test]
fn time_edits_move_curve_anchors_without_synthesizing_boundary_values() {
    let base = make_editor(&[(0, 12000)], false);
    let doc = base.document();
    let track = &doc.tracks()[0];
    let mut bank = Lanes::read(track).unwrap();
    bank.lanes[0].points = vec![
        Point {
            tick: 100,
            value: -9.,
            shape: Shape::Curved,
        },
        Point {
            tick: 9000,
            value: 3.,
            shape: Shape::Step,
        },
    ];
    let data = bank.apply(track).unwrap();
    let before = Arc::new(
        (**doc)
            .clone()
            .with_tracks(vec![Arc::new((**track).clone().with_passthrough(data))]),
    );
    for (op, last) in [
        (
            TimeOp::Insert {
                at: 3840,
                len: 3840,
            },
            12840,
        ),
        (
            TimeOp::Delete {
                at: 3840,
                len: 3840,
            },
            5160,
        ),
        (
            TimeOp::Duplicate {
                start: 3840,
                end: 7680,
            },
            12840,
        ),
    ] {
        let mut editor = DocumentController::new(before.clone());
        time::apply(&mut editor, op).unwrap();
        let actual = Lanes::read(&editor.document().tracks()[0]).unwrap();
        let mut expected = bank.clone();
        expected.lanes[0].points[1].tick = last;
        assert_eq!(actual, expected);
        editor.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(editor.document(), &before));
    }
}

#[test]
fn empty_effect_lane_is_removed_but_other_data_is_kept() {
    let mut editor = make_editor(&[(0, 3840)], false);
    let doc = editor.document().clone();
    let track = &doc.tracks()[0];
    let mut data = json_of(track.passthrough().as_json());
    data["org.rizzdaw.effect-lanes"]["lanes"][0]["points"] =
        json!([{"tick": 5000, "value": 0.5, "shape": "step"}]);
    let updated = (**track)
        .clone()
        .with_passthrough(Passthrough::from_json(data.to_string()));
    let next = (*doc).clone().with_tracks(vec![Arc::new(updated)]);
    editor = DocumentController::new(Arc::new(next));
    time::apply(
        &mut editor,
        TimeOp::Delete {
            at: 3840,
            len: 3840,
        },
    )
    .unwrap();
    let track = &editor.document().tracks()[0];
    assert!(Lanes::read(track).unwrap().lanes.is_empty());
    let meta = json_of(track.passthrough().as_json());
    assert_eq!(meta["future"], json!({"keep": [7, 8]}));
    assert!(meta.get("org.rizzdaw.mix").is_some());
}

#[test]
fn transport_graph_stays_relative_while_macro_points_follow_song_time() {
    let base = make_editor(&[(0, 10000)], true);
    let graph = json!({"version":1,"modulators":[{"slot":0,"source":{"type":"lfo","shape":"square","sync":"1/64","retrigger":"transport"},"targets":[{"param":"rack.macro.8","depth":0.125,"polarity":"bipolar"}]}]});
    let fields = json!({(modulators::KEY):graph,"other":[true,42],(macro_lanes::KEY):{"version":1,"lanes":[{"target":"rack.macro.8","points":[{"tick":3840,"value":0.25,"shape":"step"},{"tick":7680,"value":0.75,"shape":"linear"}]},{"target":"rack.macro.2","points":[{"tick":5000,"value":0.5,"shape":"step"}]}]}});
    let with_fields = |v: &Value| {
        let other = Track::new(TrackId::new(), "Modulated", Rgb::new(3, 4, 5))
            .with_passthrough(Passthrough::from_json(v.to_string()));
        DocumentController::new(Arc::new(
            (**base.document()).clone().with_track(Arc::new(other)),
        ))
    };
    for (op, expected, count) in [
        (
            TimeOp::Insert {
                at: 3840,
                len: 3840,
            },
            vec![(7680, 0.25, Shape::Step), (11520, 0.75, Shape::Linear)],
            2,
        ),
        (
            TimeOp::Delete {
                at: 3840,
                len: 3840,
            },
            vec![(3840, 0.75, Shape::Linear)],
            1,
        ),
        (
            TimeOp::Duplicate {
                start: 3840,
                end: 7680,
            },
            vec![
                (3840, 0.25, Shape::Step),
                (7680, 0.25, Shape::Step),
                (11520, 0.75, Shape::Linear),
            ],
            2,
        ),
    ] {
        let mut editor = with_fields(&fields);
        let before = editor.document().clone();
        time::apply(&mut editor, op).unwrap();
        let track = &editor.document().tracks()[1];
        assert!(modulators::read(track).unwrap().is_some());
        let updated = json_of(track.passthrough().as_json());
        assert_eq!(updated[modulators::KEY], graph);
        assert_eq!(updated["other"], json!([true, 42]));
        let bank = macro_lanes::Lanes::read(track).unwrap();
        assert_eq!(bank.lanes.len(), count);
        assert_eq!(
            bank.lanes[0]
                .points
                .iter()
                .map(|p| (p.tick, p.value, p.shape))
                .collect::<Vec<_>>(),
            expected
        );
        assert_ne!(spans(&editor), spans(&base));
        editor.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(editor.document(), &before));
        for key in [modulators::KEY, macro_lanes::KEY] {
            let mut bad = fields.clone();
            bad[key]["version"] = json!(2);
            let mut editor = with_fields(&bad);
            let before = editor.document().clone();
            assert!(time::apply(&mut editor, op).is_err());
            assert!(Arc::ptr_eq(editor.document(), &before));
            assert_eq!(editor.undo_len(), 0);
        }
    }
}

#[test]
fn protected_second_track_aborts_before_publishing_any_anchor() {
    let base = make_editor(&[(0, 10000)], true);
    let doc = base.document();
    let original = &doc.tracks()[0].clips()[0];
    for (fields, reason) in [
        (
            json!({(rizz_engine::forge_score::KEY):{"version":99}}),
            "Forge",
        ),
        (json!({"org.rizzdaw.freeze":{"version":1}}), "Frozen"),
        (json!({"org.rizzdaw.flow-freeze":{}}), "Frozen"),
        (json!({(rizz_ui::model::linked::KEY):{"version":2}}), "link"),
    ] {
        let clip = (**original)
            .clone()
            .with_id(ClipId::new())
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        let track =
            Track::new(TrackId::new(), "Protected", Rgb::new(7, 8, 9)).with_clip(Arc::new(clip));
        let before = Arc::new((**doc).clone().with_track(Arc::new(track)));
        let mut editor = DocumentController::new(before.clone());
        for op in [
            TimeOp::Insert {
                at: 3840,
                len: 3840,
            },
            TimeOp::Delete {
                at: 3840,
                len: 3840,
            },
            TimeOp::Duplicate {
                start: 3840,
                end: 7680,
            },
        ] {
            assert!(time::apply(&mut editor, op).unwrap_err().contains(reason));
            assert!(Arc::ptr_eq(editor.document(), &before));
            assert_eq!(editor.undo_len(), 0);
        }
    }
}

#[test]
fn paired_clips_move_and_duplicate_only_as_complete_groups() {
    let base = make_editor(&[(0, 12000)], true);
    let doc = base.document();
    let media = doc.tracks()[0].clips()[0].media();
    let clip = |start, len| Clip::new(ClipId::new(), media, Ticks(start), Ticks(len)).unwrap();
    let first = clip(3840, 2400);
    let second = clip(5760, 1440).with_passthrough(Passthrough::from_json(
        json!({(CROSSFADE):first.id()}).to_string(),
    ));
    let take = clip(3840, 3360);
    let alt = clip(3840, 3360);
    let overlay = clip(4800, 960);
    let data = json!({"org.rizzdaw.comp.v1":[overlay.id(),take.id()],"vendor":42});
    let overlay = overlay.with_passthrough(Passthrough::from_json(data.to_string()));
    let track =
        |clips| Arc::new(Track::new(TrackId::new(), "Pair", Rgb::new(1, 2, 3)).with_clips(clips));
    let cross = track(vec![first.into(), second.into()]);
    let comp = track(vec![take.into(), alt.into(), overlay.into()]);
    for pair in [&cross, &comp] {
        let before = Arc::new(
            (**doc)
                .clone()
                .with_tracks(vec![doc.tracks()[0].clone(), pair.clone()]),
        );
        let mut editor = DocumentController::new(before.clone());
        for op in [
            TimeOp::Insert {
                at: 6000,
                len: 3840,
            },
            TimeOp::Delete {
                at: 5000,
                len: 3840,
            },
            TimeOp::Duplicate {
                start: 4800,
                end: 7680,
            },
        ] {
            assert!(
                time::apply(&mut editor, op)
                    .unwrap_err()
                    .contains("crossfade or comp")
            );
            assert!(Arc::ptr_eq(editor.document(), &before));
            assert_eq!(editor.undo_len(), 0);
        }
        for op in [
            TimeOp::Insert {
                at: 3840,
                len: 3840,
            },
            TimeOp::Duplicate {
                start: 3840,
                end: 7680,
            },
        ] {
            time::apply(&mut editor, op).unwrap();
            let clips = editor.document().tracks()[1].clips();
            let n = pair.clips().len();
            let group = &clips[clips.len() - n..];
            assert_eq!(group[0].start(), Ticks(7680));
            assert_eq!(
                group[0].id() != pair.clips()[0].id(),
                matches!(op, TimeOp::Duplicate { .. })
            );
            let last = &group[n - 1];
            let fields = json_of(last.passthrough().as_json());
            if n == 2 {
                assert_eq!(fields[CROSSFADE], json!(group[0].id()));
            } else {
                assert_eq!(
                    fields["org.rizzdaw.comp.v1"],
                    json!([last.id(), group[0].id()])
                );
                assert_eq!(fields["vendor"], 42);
            }
            editor.apply(ModelAction::Undo).unwrap();
            assert!(Arc::ptr_eq(editor.document(), &before));
        }
        time::apply(
            &mut editor,
            TimeOp::Delete {
                at: 3840,
                len: 3840,
            },
        )
        .unwrap();
        assert!(editor.document().tracks()[1].clips().is_empty());
        editor.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(editor.document(), &before));
    }
}

#[test]
fn separated_crossfade_cannot_lose_one_partner() {
    let base = make_editor(&[(0, 960), (3840, 960)], false);
    let doc = base.document();
    let t = &doc.tracks()[0];
    let a = &t.clips()[0];
    let b = (*t.clips()[1])
        .clone()
        .with_passthrough(Passthrough::from_json(
            json!({(CROSSFADE):a.id()}).to_string(),
        ));
    let track = (**t).clone().with_clips(vec![a.clone(), b.into()]);
    let before = Arc::new((**doc).clone().with_tracks(vec![track.into()]));
    let mut editor = DocumentController::new(before.clone());
    assert!(time::apply(&mut editor, TimeOp::Delete { at: 0, len: 3840 }).is_err());
    assert!(Arc::ptr_eq(editor.document(), &before));
    assert_eq!(editor.undo_len(), 0);
}

#[test]
fn split_keeps_source_links_section_copy_is_independent_and_prior_freeze_is_untouched() {
    let base = make_editor(&[(0, 10000)], true);
    let doc = base.document();
    let t = &doc.tracks()[0];
    let key = rizz_ui::model::linked::KEY;
    let link = json!({"version":1,"group":ClipId::new()});
    let clip = (*t.clips()[0])
        .clone()
        .with_passthrough(Passthrough::from_json(
            json!({(key):link,"vendor":42}).to_string(),
        ));
    let frozen = Clip::new(ClipId::new(), clip.media(), Ticks(0), Ticks(3840))
        .unwrap()
        .with_passthrough(Passthrough::from_json(r#"{"org.rizzdaw.freeze":{}}"#));
    let prior = Arc::new(
        Track::new(TrackId::new(), "Prior", Rgb::new(1, 2, 3)).with_clip(Arc::new(frozen)),
    );
    let source = Arc::new((**t).clone().with_clips(vec![Arc::new(clip)]));
    let before = Arc::new((**doc).clone().with_tracks(vec![source, prior.clone()]));
    let mut editor = DocumentController::new(before.clone());
    for op in [
        TimeOp::Insert {
            at: 3840,
            len: 3840,
        },
        TimeOp::Delete {
            at: 3840,
            len: 3840,
        },
        TimeOp::Duplicate {
            start: 3840,
            end: 7680,
        },
    ] {
        time::apply(&mut editor, op).unwrap();
        let tracks = editor.document().tracks();
        assert_eq!(tracks[1], prior);
        let clips = tracks[0].clips();
        let duplicate = matches!(op, TimeOp::Duplicate { .. });
        assert_eq!(clips.len(), if duplicate { 3 } else { 2 });
        for (i, c) in clips.iter().enumerate() {
            let fields = json_of(c.passthrough().as_json());
            assert_eq!(fields["vendor"], 42);
            if duplicate && i == 1 {
                assert!(fields.get(key).is_none());
            } else {
                assert_eq!(fields[key], link);
            }
        }
        editor.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(editor.document(), &before));
    }
}

#[test]
fn later_forge_automation_blocks_time_edits_after_the_last_clip() {
    let base = make_editor(&[(0, 960)], true);
    let doc = base.document();
    let track = &doc.tracks()[0];
    let mut fields = json_of(track.passthrough().as_json());
    fields["org.rizzdaw.forge-lanes"] = json!({"version":1,"lanes":[{
        "target":"forge.filter1.cutoff","points":[{"tick":7680,"value":500,"shape":"step"}]
    }]});
    let track = (**track)
        .clone()
        .with_passthrough(Passthrough::from_json(fields.to_string()));
    let before = Arc::new((**doc).clone().with_tracks(vec![Arc::new(track)]));
    let mut editor = DocumentController::new(Arc::clone(&before));
    let error = time::apply(
        &mut editor,
        TimeOp::Insert {
            at: 3840,
            len: 3840,
        },
    )
    .unwrap_err();
    assert!(error.contains("Forge automation"));
    assert!(Arc::ptr_eq(&before, editor.document()));
    assert_eq!(editor.undo_len(), 0);
}

#[test]
fn unsupported_or_unavailable_formats_block_without_changing_the_document() {
    let base = make_editor(&[(0, 3840)], false);
    let doc = base.document().clone();
    let track = &doc.tracks()[0];
    let op = TimeOp::Insert { at: 0, len: 3840 };

    let mut audio = json_of(track.passthrough().as_json());
    audio["org.rizzdaw.effect-lanes"] = json!({"version": 2, "master": false, "lanes": []});
    let bad = (*doc).clone().with_tracks(vec![Arc::new(
        (**track)
            .clone()
            .with_passthrough(Passthrough::from_json(audio.to_string())),
    )]);
    let mut editor = DocumentController::new(Arc::new(bad));
    let before = editor.document().clone();
    assert!(time::apply(&mut editor, op).is_err());
    assert!(Arc::ptr_eq(&before, editor.document()));
    assert_eq!(editor.undo_len(), 0);

    let mut mods = json_of(track.passthrough().as_json());
    mods["org.rizzdaw.modulators"] = json!({"version": 1, "items": []});
    let bad = (*doc).clone().with_tracks(vec![Arc::new(
        (**track)
            .clone()
            .with_passthrough(Passthrough::from_json(mods.to_string())),
    )]);
    let mut editor = DocumentController::new(Arc::new(bad));
    let before = editor.document().clone();
    let error = time::apply(&mut editor, op).unwrap_err();
    assert!(error.contains("modulation"));
    assert!(Arc::ptr_eq(&before, editor.document()));
    assert_eq!(editor.undo_len(), 0);

    let bad = (*doc).clone().with_passthrough(Passthrough::from_json(
        json!({"extensions": {"org.rizzdaw.sections": {"version": 2, "cues": []}}}).to_string(),
    ));
    let mut editor = DocumentController::new(Arc::new(bad));
    let before = editor.document().clone();
    assert!(time::apply(&mut editor, op).is_err());
    assert!(Arc::ptr_eq(&before, editor.document()));
    assert_eq!(editor.undo_len(), 0);
}
