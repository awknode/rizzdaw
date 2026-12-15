use super::*;
use crate::{AppOptions, AppPaths, project};
use egui_kittest::{Harness, kittest::Queryable};
use rizz_core::{
    Clip, ClipId, MediaId, MediaRef, NativeInstrumentSlot, Passthrough, Rgb, Ticks, Track,
    document::Blake3Hex,
    engine_api::{EngineCommandSink, TransportCmd},
};
use rizz_engine::{
    DspProcessorFactory, Engine, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer,
    automation::Shape, compile,
};
use rizz_persist::{NoCodec, open_project, save_atomic};
use rizz_ui::model::{ModelAction, UiModel};
use rizzdaw_cli::{Staging, forge::ProjectForge};
use serde_json::json;
use std::{
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

fn settle(s: &mut Session) {
    let until = Instant::now() + Duration::from_secs(60);
    while s.busy() {
        s.tick().unwrap();
        assert!(Instant::now() < until, "{:?}", s.notices);
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn fixture(root: &Path) -> (Session, Id) {
    let project = root.join("project.rizz");
    let track = TrackId::new();
    let source = MediaRef::new(
        MediaId::new(),
        root.join("notes.wav").to_str().unwrap(),
        Blake3Hex::new("00".repeat(32)).unwrap(),
        1,
        48000,
        96000,
    )
    .unwrap();
    let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Major",
        "notes":[{"start":0,"duration":960,"key":48,"velocity":100}]}}});
    let note = Clip::new(ClipId::new(), source.id(), Ticks(0), Ticks(3840))
        .unwrap()
        .with_passthrough(Passthrough::from_json(pattern.to_string()));
    let owner = Track::new(track, "Bass", Rgb::new(10, 20, 30))
        .with_clip(note.into())
        .with_passthrough(Passthrough::from_json(r#"{"future.vendor":42}"#));
    let initial = (*project::untitled())
        .clone()
        .with_media(source.into())
        .with_tracks(vec![owner.into()]);
    let device = DeviceId::new();
    let slot = NativeInstrumentSlot {
        id: device,
        enabled: true,
        patch_json:
            json!({"version":1,"set":{"osc1.table":"Basic","osc1.pos":0.5,"filter1.cutoff":0.0}})
                .to_string(),
    };
    let dsp = DspProcessorFactory::new();
    let host = ProjectForge::new(&project, &NoCodec, &dsp);
    let doc = host.convert(&initial, track, slot, 48000).unwrap();
    save_atomic(
        &project,
        &doc,
        &Default::default(),
        &host,
        &Default::default(),
    )
    .unwrap();
    let live = open_project(&project, &host).unwrap();
    let mut session = Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(root)),
        ..Default::default()
    })
    .unwrap();
    session
        .reset(live.document, live.extensions, Some(project), false, false)
        .unwrap();
    settle(&mut session);
    (
        session,
        Id {
            owner: track,
            device,
            key: "filter1.cutoff",
        },
    )
}

fn point(value: f64) -> Point {
    Point {
        tick: 0,
        value,
        shape: Shape::Step,
    }
}

fn wavs(root: &Path) -> usize {
    fs::read_dir(root)
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|s| s == "wav"))
        .count()
}

// Pause after decode and before polling, without modifying production timing.
fn staged(s: &Session, root: &Path, old: &Path) -> (std::path::PathBuf, MediaId) {
    let until = Instant::now() + Duration::from_secs(60);
    while !s.media.forge_ready() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(3));
    }
    let path = fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|path| path != old && path.extension().is_some_and(|ext| ext == "wav"))
        .expect("expected one new print");
    let id = path
        .file_stem()
        .unwrap()
        .to_str()
        .unwrap()
        .strip_prefix("forge-")
        .unwrap()
        .parse()
        .unwrap();
    assert!(s.audio.cache.native(id).is_some());
    (path, id)
}

#[cfg(unix)]
#[test]
fn forge_substituted_print_never_enters_history_or_gets_unlinked() {
    for replace_input in [false, true] {
        let root = Staging::new(&std::env::temp_dir()).unwrap();
        let (mut s, id) = fixture(root.path());
        let initial = s.document().clone();
        let old =
            Path::new(initial.media()[&initial.tracks()[0].clips()[0].media()].path_absolute());
        s.commit_forge_lane(id, vec![point(400.)]).unwrap();
        let (output, media) = staged(&s, root.path(), old);
        let target = if replace_input { old } else { output.as_path() };
        let sentinel = root.path().join("unrelated");
        fs::write(&sentinel, b"preserve this file").unwrap();
        fs::rename(&sentinel, target).unwrap();
        settle(&mut s);
        assert!(Arc::ptr_eq(s.document(), &initial));
        assert_eq!(s.undo_len(), 0);
        assert_eq!(fs::read(target).unwrap(), b"preserve this file");
        assert_eq!(output.exists(), !replace_input);
        assert!(s.audio.cache.native(media).is_none());
        assert!(s.audio.cache.get(media, s.audio.rate()).is_none());
    }
}

#[test]
fn forge_session_reset_and_teardown_reclaim_only_the_staged_cache_and_print() {
    for reset in [true, false] {
        let root = Staging::new(&std::env::temp_dir()).unwrap();
        let (mut s, id) = fixture(root.path());
        let initial = s.document().clone();
        let old =
            Path::new(initial.media()[&initial.tracks()[0].clips()[0].media()].path_absolute());
        let cache = s.audio.cache.clone();
        s.commit_forge_lane(id, vec![point(400.)]).unwrap();
        let (output, media) = staged(&s, root.path(), old);
        if reset {
            s.new_confirmed().unwrap();
            settle(&mut s);
            assert!(s.document().track(id.owner).is_none());
            assert_eq!(s.undo_len(), 0);
        } else {
            drop(s);
        }
        assert!(old.exists());
        assert!(!output.exists());
        assert!(cache.native(media).is_none());
    }
}

#[test]
fn forge_selector_creates_exact_plain_lane_and_remembers_only_live_controls() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let (mut s, id) = fixture(root.path());
    let destinations = controls(s.document());
    assert_eq!(
        destinations.iter().map(|c| c.id.key).collect::<Vec<_>>(),
        [
            "filter1.cutoff",
            "filter2.cutoff",
            "osc1.pos",
            "osc2.pos",
            "osc1.level",
            "osc2.level",
            "glide.time"
        ]
    );
    assert_eq!(destinations[0].axis.value, 20.);
    s.touch_forge_control(id.owner, id.device, id.key);
    s.touch_forge_control(id.owner, id.device, "lfo1.sync");
    s.touch_forge_control(id.owner, DeviceId::new(), "osc2.pos");
    assert_eq!(s.last_forge, Some(id));
    s.arm_lane(DeviceId::new(), 1);
    let mut h = Harness::builder()
        .with_size(egui::vec2(860., 520.))
        .with_context_setup(rizz_ui::theme::install)
        .build_ui_state(|ui, session: &mut Session| session.lanes_ui(ui), s);
    h.run_steps(3);
    h.get_by_label("Use last touched Forge control").click();
    h.run_steps(3);
    h.check_accessibility();
    h.get_by_label("Create lane").click();
    h.run_steps(3);
    let s = h.state_mut();
    settle(s);
    let bank = Lanes::read(s.document().track(id.owner).unwrap()).unwrap();
    assert_eq!(bank.lanes.len(), 1, "{:?}", s.notices);
    assert_eq!(bank.lanes[0].target, "forge.filter1.cutoff");
    assert_eq!(bank.lanes[0].points[0].value, 20.);
    assert_eq!(s.undo_len(), 1);
    // The untouched slider shows the held curve value rather than 20 Hz.
    // Adding before the first point must preserve that exact plain value.
    s.commit_forge_lane(
        id,
        vec![Point {
            tick: 120,
            ..point(9000.)
        }],
    )
    .unwrap();
    settle(s);
    h.run_steps(3);
    h.get_by_label("Add at playhead").click();
    h.run_steps(3);
    settle(h.state_mut());
    let held = &controls(h.state().document())[0].points;
    assert_eq!(held.len(), 2);
    assert_eq!((held[0].tick, held[0].value), (0, 9000.));
    let n = h.state().undo_len();
    h.get_by_label("Add at playhead").click();
    h.run_steps(3);
    settle(h.state_mut());
    assert_eq!(h.state().undo_len(), n);
    h.state_mut().lanes.value = Some(800.);
    h.get_by_label("Add at playhead").click();
    h.run_steps(3);
    let s = h.state_mut();
    settle(s);
    assert_eq!(controls(s.document())[0].points[0].value, 800.);
    // Interpolation, unlike a held value, depends on the playhead. Use the
    // controller seek directly so the null driver cannot advance this tick.
    s.commit_forge_lane(
        id,
        vec![
            Point {
                shape: Shape::Linear,
                ..point(600.)
            },
            Point {
                tick: 960,
                ..point(1800.)
            },
        ],
    )
    .unwrap();
    settle(s);
    s.editor
        .apply(ModelAction::Transport(TransportCmd::Seek(Ticks(480))))
        .unwrap();
    assert_eq!(s.editor.playhead_ticks(), 480);
    h.run_steps(3);
    h.get_by_label("Add at playhead").click();
    h.run_steps(3);
    let s = h.state_mut();
    settle(s);
    let middle = controls(s.document())[0].points[1];
    assert_eq!((middle.tick, middle.value), (480, 1200.));
    s.commit_forge_lane(id, vec![]).unwrap();
    settle(s);
    assert!(
        Lanes::read(s.document().track(id.owner).unwrap())
            .unwrap()
            .lanes
            .is_empty()
    );
    s.new_confirmed().unwrap();
    assert!(s.last_forge.is_none());
}

#[test]
fn forge_automation_reopens_one_print_and_live_blocks_match_offline() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let (mut s, id) = fixture(root.path());
    let original = s.document().clone();
    let old = &original.tracks()[0].clips()[0];
    let curve = vec![
        point(200.),
        Point {
            tick: 120,
            ..point(9000.)
        },
    ];
    s.commit_forge_lane(id, curve.clone()).unwrap();
    assert!(Arc::ptr_eq(s.document(), &original));
    assert!(s.commit_forge_lane(id, vec![point(2000.)]).is_err());
    settle(&mut s);
    assert_eq!(s.undo_len(), 1, "{:?}", s.notices);
    let updated = s.document().clone();
    let track = updated.track(id.owner).unwrap();
    assert_eq!(track.clips()[0].id(), old.id());
    assert_ne!(track.clips()[0].media(), old.media());
    assert!(
        track
            .passthrough()
            .as_json()
            .unwrap()
            .contains("future.vendor")
    );
    assert_ne!(
        updated.media()[&track.clips()[0].media()].content_hash(),
        original.media()[&old.media()].content_hash()
    );
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(s.document(), &original));
    s.apply(ModelAction::Redo).unwrap();
    assert!(Arc::ptr_eq(s.document(), &updated));
    let path = root.path().join("updated.rizz");
    let dsp = DspProcessorFactory::new();
    let host = ProjectForge::new(&path, &NoCodec, &dsp);
    save_atomic(&path, &updated, &s.extensions, &host, &Default::default()).unwrap();
    let live = open_project(&path, &host).unwrap().document;
    let legacy = open_project(&path, &NoCodec).unwrap().document;
    assert!(controls(&legacy).is_empty());
    assert_eq!(controls(&live)[0].points, curve);
    let cfg = EngineConfig {
        sample_rate: 48000,
        max_block: 512,
        ..Default::default()
    };
    let source = MediaCacheProvider::new(s.audio.cache.clone());
    let printed = compile(&legacy, &source, &host, &NoPlugins, cfg).unwrap();
    let active = compile(&live, &source, &host, &NoPlugins, cfg).unwrap();
    assert_eq!(active.device_available(id.device), Some(true));
    assert_eq!(printed.device_available(id.device), None);
    let mut offline = OfflineRenderer::new(Arc::new(printed), 512).unwrap();
    let (mut left, mut right) = (vec![0.; 12000], vec![0.; 12000]);
    offline.render_into(&mut left, &mut right);
    assert!(left.iter().any(|x| x.abs() > 0.001));
    let mut parts = Engine::create(cfg).unwrap();
    parts.handle.submit_plan(Arc::new(active)).unwrap();
    parts.engine.start_without_fade();
    for (l, r) in left
        .as_chunks::<480>()
        .0
        .iter()
        .zip(right.as_chunks::<480>().0)
    {
        let (mut a, mut b) = ([0.; 480], [0.; 480]);
        parts.engine.process_block(&mut [&mut a, &mut b], 480);
        for (actual, expected) in a.iter().chain(&b).zip(l.iter().chain(r)) {
            assert_eq!(actual.to_bits(), expected.to_bits());
        }
    }
    assert!(!parts.engine.is_faulted());
}

#[test]
fn forge_lane_late_result_after_undo_or_path_change_cannot_publish() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let (mut s, id) = fixture(root.path());
    let before = wavs(root.path());
    s.read_only = true;
    assert!(s.commit_forge_lane(id, vec![point(400.)]).is_err());
    s.read_only = false;
    assert!(s.commit_forge_lane(id, vec![point(19.)]).is_err());
    let initial = s.document().clone();
    s.commit_forge_lane(id, vec![point(400.)]).unwrap();
    let generation = s.edit_generation();
    s.editor
        .edit_track_data(
            "Change",
            None,
            Some((id.owner, "Renamed")),
            |_| Ok(None),
            |_| Ok(()),
        )
        .unwrap();
    s.editor.apply(ModelAction::Undo).unwrap();
    assert_ne!(s.edit_generation(), generation);
    assert!(Arc::ptr_eq(s.document(), &initial));
    settle(&mut s);
    assert_eq!(s.undo_len(), 0);
    assert_eq!(wavs(root.path()), before);
    s.commit_forge_lane(id, vec![point(400.)]).unwrap();
    let source = s.source.replace(root.path().join("moved.rizz"));
    settle(&mut s);
    assert!(Arc::ptr_eq(s.document(), &initial));
    assert_eq!(wavs(root.path()), before);
    s.source = source;
    let file = &initial.media()[&initial.tracks()[0].clips()[0].media()];
    fs::write(file.path_absolute(), b"different").unwrap();
    s.commit_forge_lane(id, vec![point(400.)]).unwrap();
    settle(&mut s);
    assert!(Arc::ptr_eq(s.document(), &initial));
    assert_eq!(wavs(root.path()), before);
    assert_eq!(fs::read(file.path_absolute()).unwrap(), b"different");
}
