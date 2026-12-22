use std::sync::Arc;

use rizz_core::{
    BuiltinKind, DeviceId, DeviceKind, DeviceSlot, Document, ProjectId, ProjectMeta, Rgb, Track,
    TrackId,
};
use rizz_engine::mix::v2::{DeviceKey, Patch, Role, Send, Tap};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

use super::graph::{Graph, Kind};
use super::map::{Cache, Layout};
use super::{Palette, Studio, view};
use crate::{Page, score::Score};

fn session() -> Document {
    let make = |name: &str| Track::new(TrackId::new(), name.to_owned(), Rgb::new(54, 178, 166));
    let bass = make("Bass");
    let comp = DeviceId::new();
    let lead = make("Lead").with_devices(vec![Arc::new(DeviceSlot::new(
        comp,
        DeviceKind::Builtin(BuiltinKind::Compressor),
    ))]);
    let bus = Patch {
        role: Role::Group,
        ..Default::default()
    }
    .apply(&make("Music"))
    .unwrap();
    let wet = Patch {
        role: Role::Return,
        ..Default::default()
    };
    let delay = wet.apply(&make("Delay")).unwrap();
    let room = wet.apply(&make("Room")).unwrap();
    let lead = Patch {
        output: Some(bus.id()),
        sends: vec![
            Send {
                target: delay.id(),
                db: -6.,
                tap: Tap::PreFader,
            },
            Send {
                target: room.id(),
                db: -11.,
                tap: Tap::PostFader,
            },
        ],
        device_keys: vec![DeviceKey {
            device: comp,
            source: bass.id(),
            tap: Tap::PostFader,
        }],
        ..Default::default()
    }
    .apply(&lead)
    .unwrap();
    let pad = Patch {
        output: Some(bus.id()),
        duck_from: Some(bass.id()),
        ..Default::default()
    }
    .apply(&make("Pad"))
    .unwrap();
    Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Signal map",
        "2026-12-22T00:00:00Z",
        "1",
    ))
    .with_tracks(
        [lead, bass, pad, bus, delay, room]
            .into_iter()
            .map(Arc::new)
            .collect(),
    )
}

#[test]
fn lead_trace_follows_both_sends_but_not_the_other_group_input_or_key_audio() {
    let doc = session();
    rizz_engine::mix::validate_graph(&doc).unwrap();
    let graph = Graph::read(&doc).unwrap();
    assert!(graph.warnings.is_empty());
    assert_eq!(graph.roles[4..], [Role::Return, Role::Return]);
    let trace = graph.trace(0);
    let links: Vec<_> = graph
        .links
        .iter()
        .zip(trace)
        .filter(|(_, lit)| *lit)
        .map(|(link, _)| (link.from, link.to, link.kind))
        .collect();
    assert_eq!(
        links,
        [
            (0, 3, Kind::Main),
            (0, 4, Kind::Send),
            (0, 5, Kind::Send),
            (1, 0, Kind::Cue),
            (3, 6, Kind::Main),
            (4, 6, Kind::Main),
            (5, 6, Kind::Main),
        ]
    );
    assert!(
        graph
            .links
            .iter()
            .any(|l| l.from == 1 && l.to == 2 && l.kind == Kind::Cue && l.label.contains("Duck"))
    );
    assert!(graph.links.iter().any(|l| l.label.contains("Compressor")));
    assert!(
        graph
            .links
            .iter()
            .any(|l| l.to == 4 && l.label.contains("-6.0 dB · pre"))
    );
}

#[test]
fn deleted_targets_fall_back_only_for_the_main_output() {
    let doc = session();
    let doc = doc
        .clone()
        .with_tracks(vec![doc.tracks()[0].clone(), doc.tracks()[5].clone()]);
    let graph = Graph::read(&doc).unwrap();
    assert_eq!(graph.warnings.len(), 3);
    let endpoints: Vec<_> = graph.links.iter().map(|l| (l.from, l.to, l.kind)).collect();
    assert_eq!(
        endpoints,
        [(0, 2, Kind::Main), (0, 1, Kind::Send), (1, 2, Kind::Main)]
    );
}

#[test]
fn overview_keeps_unresolved_inputs_and_their_saved_taps() {
    use crate::workspace_ui::key_routes::KeyMeter;
    let doc = session();
    let mut lead = Patch::read(&doc.tracks()[0]).unwrap();
    lead.duck_from = Some(doc.tracks()[1].id());
    lead.duck.key_tap = Tap::PreFader;
    let owner = Arc::new(lead.apply(&doc.tracks()[0]).unwrap());
    let missing = doc.with_tracks(vec![owner.clone()]);
    let model = super::overview::inputs(&missing, &owner, 7).unwrap();
    assert_eq!(model.routes.len(), 2);
    let duck = &model.routes[0];
    let insert = &model.routes[1];
    assert!(!duck.resolved && !insert.resolved);
    assert_ne!(duck.route_id, insert.route_id);
    assert!(duck.pre_fader && !insert.pre_fader);
    assert_eq!(duck.meter, KeyMeter::Unsupported);
    assert_eq!(insert.meter, KeyMeter::NoReading);
    assert!(insert.target_name.contains("Compressor"));
}

#[test]
fn fit_keeps_dependency_order_and_separates_siblings_across_sizes() {
    let graph = Graph::read(&session()).unwrap();
    for [w, h] in [[1200., 600.], [800., 360.], [546., 150.]] {
        let layout = Layout::new(&graph, [w, h], 1., false);
        let [cw, ch] = layout.card;
        for (i, a) in layout.seats.iter().enumerate() {
            assert!(
                a.x >= 0. && a.y >= 0. && a.x + cw <= layout.size[0] && a.y + ch <= layout.size[1]
            );
            for b in &layout.seats[..i] {
                assert!((a.x - b.x).abs() >= cw || (a.y - b.y).abs() >= ch);
            }
        }
        for link in &graph.links {
            assert!(layout.seats[link.from].x + cw < layout.seats[link.to].x);
        }
        if w >= 800. {
            assert_eq!(layout.size, [w, h]);
        }
    }
}

#[test]
fn large_bank_reuses_geometry_on_repaint_and_hover_and_reflows_on_resize() {
    let mut doc = session();
    let mut tracks = doc.tracks().to_vec();
    let bus = tracks[4].id();
    for i in tracks.len()..128 {
        let track = Track::new(TrackId::new(), format!("Layer {i}"), Rgb::new(94, 206, 202));
        let patch = Patch {
            sends: vec![Send {
                target: bus,
                db: -14.,
                tap: Tap::PostFader,
            }],
            ..Default::default()
        };
        tracks.push(Arc::new(patch.apply(&track).unwrap()));
    }
    doc = doc.with_tracks(tracks);
    let doc = Arc::new(doc);
    let mut cache = Cache::default();
    let area = [1200., 600.];
    for _ in 0..5 {
        let frame = cache.project(&doc, area, 1., false, 0).unwrap();
        assert_eq!(frame.layout.seats.len(), 129);
        assert!(frame.active[0]);
    }
    assert_eq!(cache.builds, [1, 1, 1]);
    let hover = cache.project(&doc, area, 1., false, 127).unwrap();
    assert!(!hover.active[0]);
    assert!(hover.graph.incident[127].iter().all(|&i| hover.active[i]));
    let before = hover.layout.seats[128].x;
    assert_eq!(cache.builds, [1, 1, 2]);
    let wide = cache.project(&doc, [1520., 600.], 1., false, 127).unwrap();
    assert!(wide.layout.seats[128].x > before);
    cache.project(&doc, [1520., 680.], 1., false, 127).unwrap();
    cache.project(&doc, [1520., 680.], 1.2, false, 127).unwrap();
    cache.project(&doc, [1520., 680.], 1.2, true, 127).unwrap();
    assert_eq!(cache.builds, [1, 5, 2]);
    assert_eq!(Arc::strong_count(&doc), 1, "the cache must not pin history");
}

#[test]
fn route_edits_channel_reorder_and_snapshot_restore_replace_the_single_projection() {
    let doc = Arc::new(session());
    let mut cache = Cache::default();
    let area = [1000., 500.];
    let initial = cache.project(&doc, area, 1., false, 0).unwrap();
    assert_eq!(initial.graph.links[0].to, 3);
    let mut tracks = doc.tracks().to_vec();
    let mut patch = Patch::read(&tracks[0]).unwrap();
    patch.output = None;
    patch.sends[1].db = -4.;
    tracks[0] = Arc::new(patch.apply(&tracks[0]).unwrap());
    let edited = Arc::new(doc.as_ref().clone().with_tracks(tracks.clone()));
    let changed = cache.project(&edited, area, 1., false, 0).unwrap();
    assert_eq!(changed.graph.links[0].to, 6);
    assert!(changed.graph.links[2].label.contains("-4.0 dB"));
    tracks.swap(4, 5);
    let reordered = Arc::new(doc.as_ref().clone().with_tracks(tracks));
    let moved = cache.project(&reordered, area, 1., false, 0).unwrap();
    assert_eq!(moved.graph.links[2].to, 4);
    let restored = cache.project(&doc, area, 1., false, 0).unwrap();
    assert_eq!(restored.graph.links[0].to, 3);
    assert_eq!(restored.graph.links[2].to, 5);
    assert_eq!(cache.builds, [4, 4, 4]);
}

fn map_runtime() -> anyhow::Result<Runtime<Studio>> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/afterglow/Afterglow.rizz.json");
    let mut studio = Studio::new(Score::load(&path, true)?);
    studio.switch(Page::Routing);
    Ok(Runtime::new(
        studio,
        |s, _: &mut Cx<Studio>| {
            let p = Palette::new(s.style, 1280., 760., 1.);
            view(s, &p, 1280., 760.)
        },
        (1280., 760.),
        Env::new(true, 1.),
    ))
}

#[test]
fn compose_map_shows_only_selected_key_inputs_without_editing() -> anyhow::Result<()> {
    use crate::{layout::BottomTab, workspace};
    use rizz_core::edit::DeviceTarget;
    use rizzdaw_rune::mixer::Action;

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/afterglow/Afterglow.rizz.json");
    let mut s = Studio::new(Score::load(&path, true)?);
    let ctl = &mut s.song.ctl;
    let source = ctl.project().tracks()[0].id();
    let owner = ctl.project().tracks()[1].id();
    let device = ctl.insert_builtin(DeviceTarget::Track(owner), 0, BuiltinKind::Compressor)?;
    let intent = ctl
        .mixer_strips()
        .into_iter()
        .find(|strip| strip.track == owner)
        .unwrap()
        .intent(Action::Key {
            device,
            source: Some(source),
        })
        .unwrap();
    ctl.apply_mixer_intent(intent)?;
    ctl.set_mix_duck(owner, Some(source), 6.)?;
    let original = ctl.project().clone();
    let depth = ctl.undo_stack().undo_len();
    s.switch(Page::Arrange);
    s.layout = Default::default();
    s.layout.bottom_tab = BottomTab::Editor;
    s.layout.bottom_open = true;
    s.select_track(1);
    workspace::open(&mut s);
    assert!(workspace::route_editor(&mut s, Page::Routing));
    let mut rt = Runtime::new(
        s,
        |s, cx: &mut Cx<Studio>| {
            let p = Palette::new(s.style, 1600., 900., 1.);
            workspace::view(s, cx, &p, 1600., 900.)
        },
        (1600., 900.),
        Env::new(true, 1.),
    );
    rt.frame(0.016);
    assert!(rt.find("route-scene").is_some());
    assert!(rt.find("route-connections").is_some());
    let row = format!("wui-keyroute-mix-map-{owner}-row-{device}-{source}");
    let label = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.text)
            .unwrap()
    };
    assert_eq!(
        label(&row),
        "Carbon break → Soft sub · 01 Compressor (post tap) — no reading"
    );
    assert_eq!(
        label(&format!("wui-keyroute-mix-map-{owner}-row-duck-{source}")),
        "Carbon break → Soft sub · Duck (post tap) — meter unsupported"
    );
    let node = format!("route-node-{source}");
    let (x, y) = rt.find(&node).unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.routing.hovered, Some(source));
    assert!(rt.find(&row).is_some());
    rt.click(&node);
    rt.settle_all();
    rt.frame(0.016);
    assert!(rt.find(&row).is_none());
    let empty = format!("wui-keyroute-mix-map-{source}-empty");
    assert!(rt.find(&empty).is_some(), "outgoing keys are not inputs");
    rt.click("route-edit");
    rt.settle_all();
    rt.frame(0.016);
    assert!(rt.find("route-map").is_some());
    assert!(rt.find(&empty).is_none());
    rt.click("route-map");
    rt.update(|s, _| assert!(workspace::route_editor(s, Page::Notes)));
    rt.settle_all();
    rt.frame(0.016);
    assert!(rt.find("route-graph").is_none());
    assert!(rt.find(&empty).is_none());
    assert!(Arc::ptr_eq(&original, rt.state.song.doc()));
    assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth);
    Ok(())
}

#[test]
fn map_preview_selection_and_editor_roundtrip_do_not_write_the_song() -> anyhow::Result<()> {
    let mut rt = map_runtime()?;
    let doc = rt.state.song.doc().clone();
    let id = doc.tracks()[1].id();
    let key = format!("route-node-{id}");
    // find() queries the last frame, unlike click() which mounts first.
    rt.frame(0.016);
    let (x, y) = rt.find(&key).expect("second Afterglow channel mounted");
    let builds = rt.state.routing.projection.borrow().builds;
    rt.pointer_move(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.routing.hovered, Some(id));
    let after = rt.state.routing.projection.borrow().builds;
    assert_eq!(
        after[..2],
        builds[..2],
        "hover reuses the rendered projection"
    );
    assert_eq!(rt.state.track, 0);
    rt.click(&key);
    assert_eq!(rt.state.track, 1);
    rt.click("route-edit");
    assert!(rt.find(&format!("source-{id}")).is_some());
    rt.click("route-map");
    rt.click(&key);
    rt.key(KeyEvent {
        key: Key::Home,
        mods: Mods::default(),
    });
    rt.frame(0.016);
    assert_eq!(rt.state.track, 0);
    rt.click("route-mixer");
    assert!(rt.state.page == Page::Mixer);
    assert!(Arc::ptr_eq(rt.state.song.doc(), &doc));
    Ok(())
}

fn two_sends() -> anyhow::Result<(Runtime<Studio>, [TrackId; 3])> {
    use rizzdaw_rune::mixer::{Action, ReturnKind, SendSlot};
    let mut rt = map_runtime()?;
    let ctl = &mut rt.state.song.ctl;
    let owner = ctl.project().tracks()[0].id();
    let first = ctl.add_return(ReturnKind::Reverb)?;
    let second = ctl.add_return(ReturnKind::Delay)?;
    for (index, target, db, pre) in [(0, first, -12., false), (1, second, 1., true)] {
        let intent = ctl
            .mixer_strips()
            .into_iter()
            .find(|s| s.track == owner)
            .unwrap()
            .intent(Action::Send {
                index,
                value: Some(SendSlot { target, db, pre }),
            })
            .unwrap();
        ctl.apply_mixer_intent(intent)?;
    }
    rt.invalidate();
    rt.frame(0.016);
    Ok((rt, [owner, first, second]))
}

fn sends(rt: &Runtime<Studio>) -> Vec<Send> {
    Patch::read(&rt.state.song.doc().tracks()[0]).unwrap().sends
}

#[test]
fn second_send_graph_shortcut_edits_exact_level_and_tap_and_undo_restores() -> anyhow::Result<()> {
    let (mut rt, [_, first, second]) = two_sends()?;
    let original = sends(&rt);
    let before = rt.state.song.ctl.undo_stack().undo_len();
    rt.click(&format!("route-edit-send-{second}"));
    assert!(rt.state.routing.editing);
    assert!(
        rt.find(&format!("route-1-{first}")).is_none(),
        "duplicate destination blocked"
    );
    rt.click("level-2-3");
    assert_eq!(
        sends(&rt),
        [
            original[0],
            Send {
                target: second,
                db: 2.,
                tap: Tap::PreFader
            }
        ]
    );
    assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), before + 1);
    rt.click("route-send-tap");
    assert_eq!(
        sends(&rt),
        [
            original[0],
            Send {
                target: second,
                db: 2.,
                tap: Tap::PostFader
            }
        ]
    );
    rt.click("clear-route-1");
    assert_eq!(sends(&rt), [original[0]]);
    assert!(rt.state.song.ctl.undo()?);
    assert_eq!(sends(&rt)[1].tap, Tap::PostFader);
    assert!(rt.state.song.ctl.undo()?);
    assert_eq!(sends(&rt)[1].tap, Tap::PreFader);
    assert!(rt.state.song.ctl.undo()?);
    assert_eq!(sends(&rt), original);
    Ok(())
}

#[test]
fn picker_and_keyboard_require_a_specific_send_and_stale_callbacks_cannot_remove_another()
-> anyhow::Result<()> {
    let (mut rt, [owner, _, second]) = two_sends()?;
    rt.click("route-edit");
    assert!(
        rt.find("clear-route-1").is_none(),
        "ambiguous channel must not default to send 1"
    );
    rt.click("route-send-1");
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    rt.frame(0.016);
    let editor = super::send::Editor::new(&rt.state, owner, -12.).unwrap();
    assert_eq!(editor.target(), Some(second));
    let source = rt.state.song.doc().tracks()[0].clone();
    let stale = super::connect(&source, super::Edge::Send(editor.edit), None);
    let original = sends(&rt);
    let before = rt.state.song.ctl.undo_stack().undo_len();
    rt.state.select_track(1);
    stale(&mut rt.state);
    assert_eq!(
        sends(&rt),
        original,
        "source selection changed without a document edit"
    );
    rt.state.select_track(0);
    rt.click("route-send-1");
    stale(&mut rt.state);
    assert_eq!(
        sends(&rt),
        original,
        "picker changed without a document edit"
    );
    rt.click("route-send-2");
    rt.state.song.ctl.set_mix_send(owner, None, -12.)?;
    stale(&mut rt.state);
    assert_eq!(sends(&rt), [original[1]]);
    let moved = super::send::Editor::new(&rt.state, owner, -12.).unwrap();
    assert_eq!(moved.target(), Some(second));
    assert_eq!(moved.edit.unwrap().index, 0);
    assert!(rt.state.song.ctl.undo()?);
    assert!(Arc::ptr_eq(&source, &rt.state.song.doc().tracks()[0]));
    stale(&mut rt.state);
    assert_eq!(
        sends(&rt),
        original,
        "undo restores the Arc but not the revision"
    );
    assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), before);
    Ok(())
}

#[test]
fn invalid_second_send_cycle_is_atomic_and_retarget_preserves_gain_and_tap() -> anyhow::Result<()> {
    use rizzdaw_rune::mixer::ReturnKind;
    let (mut rt, [owner, _, second]) = two_sends()?;
    let candidate = rt.state.song.ctl.add_return(ReturnKind::Empty)?;
    // A cue already runs candidate → owner. The proposed send closes a cycle.
    rt.state.song.ctl.set_mix_duck(owner, Some(candidate), 3.)?;
    let before = rt.state.song.doc().clone();
    let history = rt.state.song.ctl.undo_stack().undo_len();
    let original = sends(&rt);
    rt.invalidate();
    rt.frame(0.016);
    rt.click(&format!("route-edit-send-{second}"));
    let key = format!("route-1-{candidate}");
    rt.click(&key);
    assert!(
        rt.state.notice.to_lowercase().contains("cycle"),
        "{}",
        rt.state.notice
    );
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), history);
    rt.click("clear-route-2");
    rt.click(&key);
    assert_eq!(
        sends(&rt),
        [
            original[0],
            Send {
                target: candidate,
                ..original[1]
            }
        ]
    );
    Ok(())
}
