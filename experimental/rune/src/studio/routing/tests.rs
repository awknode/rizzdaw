use std::sync::Arc;

use rizz_core::{
    BuiltinKind, DeviceId, DeviceKind, DeviceSlot, Document, ProjectId, ProjectMeta, Rgb, Track,
    TrackId,
};
use rizz_engine::mix::v2::{DeviceKey, Patch, Role, Send, Tap};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

use super::graph::{Graph, Kind};
use super::map::Layout;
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
fn map_preview_selection_and_editor_roundtrip_do_not_write_the_song() -> anyhow::Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/afterglow/Afterglow.rizz.json");
    let mut studio = Studio::new(Score::load(&path, true)?);
    studio.switch(Page::Routing);
    let mut rt = Runtime::new(
        studio,
        |s, _: &mut Cx<Studio>| {
            let p = Palette::new(s.style, 1280., 760., 1.);
            view(s, &p, 1280., 760.)
        },
        (1280., 760.),
        Env::new(true, 1.),
    );
    let doc = rt.state.song.doc().clone();
    let id = doc.tracks()[1].id();
    let key = format!("route-node-{id}");
    let (x, y) = rt.find(&key).unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.routing.hovered, Some(id));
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
