//! Additional T-22 journeys: drive the native app's UI frame, including its
//! worker polling, audio, command dispatch, docks, dialogs and plan flush.

mod crash;
mod handoff;
#[path = "punch.rs"]
mod punch;
mod recording;

use std::env;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use rizz_ui::model::{Banner, UiModel};
use rizz_ui::views::arrange::{GridStep, HEADER_WIDTH, RULER_HEIGHT};
use rizzdaw::{AppOptions, AppPaths, RizzApp, Session};

use crate::driver::{Case, artifacts};
use crate::fixture::{BAR, Take, save, source};

type App = Harness<'static, Option<RizzApp>>;

fn settings(case: &Case, value: serde_json::Value) {
    let profile = case.dir.join("profile");
    std::fs::create_dir(&profile).unwrap();
    std::fs::write(
        profile.join("settings.json"),
        serde_json::to_vec(&value).unwrap(),
    )
    .unwrap();
}

fn session(h: &App) -> &Session {
    &h.state().as_ref().unwrap().session
}

fn launch(dir: &Path, project: Option<PathBuf>) -> App {
    launch_with_plugins(dir, project, vec![])
}

fn launch_with_plugins(dir: &Path, project: Option<PathBuf>, files: Vec<PathBuf>) -> App {
    let options = AppOptions {
        isolated_clap_files: Some(files),
        paths: Some(AppPaths::under(dir.join("profile"))),
        null_audio: true,
        project,
        scanner: Some(artifacts().join(format!("rizzdaw-cli{}", env::consts::EXE_SUFFIX))),
        ..Default::default()
    };
    let mut h = Harness::builder()
        .with_size(vec2(1920., 1080.))
        .build_ui_state(
            move |ui, state: &mut Option<RizzApp>| {
                state
                    .get_or_insert_with(|| RizzApp::new(ui.ctx(), options.clone()).unwrap())
                    .ui(ui);
            },
            None,
        );
    // Fix only the viewport and snap resolution. All timeline edits below
    // are pointer/keyboard input routed by the app's real command handler.
    let arrange = &mut h.state_mut().as_mut().unwrap().shell.arrange;
    arrange.set_view(0.125, 0.);
    arrange.grid = GridStep::Sixteenth;
    h.run_steps(3);
    settle(&mut h);
    assert!(session(&h).banners().contains(&Banner::NullAudio));
    h
}

fn fixture(case: &Case) -> App {
    let take = Take::mixed(&case.dir);
    save(&case.song(), &take.doc, &take.ext);
    launch(&case.dir, Some(case.song()))
}

fn until(h: &mut App, what: &str, mut done: impl FnMut(&Session) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !done(session(h)) {
        assert!(
            Instant::now() < deadline,
            "waiting for {what}: {:?}",
            session(h).engine()
        );
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
}

fn settle(h: &mut App) {
    until(h, "workers", |s| !s.busy() && !s.host().scan_running());
    h.run_steps(2);
    assert!(
        h.query_by_label("Could not complete the operation")
            .is_none()
    );
}

fn ctrl(h: &mut App, key: Key) {
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::COMMAND, key);
    h.run_steps(2);
}

fn lane(h: &App, track: usize, tick: i64) -> Pos2 {
    let shell = &h.state().as_ref().unwrap().shell;
    let rect = shell.last_central_rect;
    let view = &shell.arrange;
    pos2(
        rect.left()
            + HEADER_WIDTH
            + ((tick as f64 - view.scroll_ticks()) * view.px_per_tick()) as f32,
        rect.top() + RULER_HEIGHT + (track as f32 + 0.5) * view.track_height,
    )
}

fn drag(h: &mut App, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    if from != to {
        for fraction in [0.3, 0.6, 1.] {
            h.hover_at(from.lerp(to, fraction));
            h.step();
        }
    }
    h.drop_at(to);
    h.run_steps(2);
}

fn select_low(h: &mut App) {
    let p = h.get_by_label("clip Low").rect().center();
    drag(h, p, p);
    let s = session(h);
    assert_eq!(s.selection().track, Some(s.doc().tracks[0].id));
    assert_eq!(s.selection().clips, [s.doc().tracks[0].clips[0].id]);
}

fn devices(h: &mut App) {
    // There are two Devices tabs; the chain is in the bottom dock.
    h.get_all_by_label("Devices")
        .max_by(|a, b| a.rect().center().y.total_cmp(&b.rect().center().y))
        .unwrap()
        .click();
    h.run_steps(3);
}

fn insert(h: &mut App, index: usize, name: &str) {
    h.get_by_label(&format!("Insert device at position {}", index + 1))
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::Role::Button, name).click();
    h.run_steps(3);
    settle(h);
}

fn change(h: &mut App, label: &str, dy: f32) {
    let before = session(h).undo_len();
    let plans = session(h).plan_submissions();
    let start = h.get_by_label(label).rect().center();
    drag(h, start, start + vec2(0., dy));
    assert_eq!(session(h).undo_len(), before + 1, "{label} drag");
    assert_eq!(
        session(h).plan_submissions(),
        plans,
        "{label} bypassed fast path"
    );
}

#[test]
fn j2_mixer_devices_and_scope() {
    let case = Case::new("GUI-J2");
    let take = Take::arrange(&case.dir);
    save(&case.song(), &take.doc, &take.ext);
    let mut h = launch(&case.dir, Some(case.song()));
    select_low(&mut h);
    h.get_by_label("Close Studio").click();
    h.run_steps(3);
    change(&mut h, "Low volume", 10.);
    change(&mut h, "Low pan", -36.);
    let track = &session(&h).doc().tracks[0];
    assert!(track.volume_db < 0. && track.pan > 0.);
    devices(&mut h);
    insert(&mut h, 0, "Filter");
    insert(&mut h, 1, "Compressor");
    assert_eq!(session(&h).document().tracks()[0].devices().len(), 2);
    h.key_press(Key::Space);
    until(&mut h, "meter", |s| {
        s.engine().playing && s.track_meter(0).peak_r > 0.001
    });
    change(&mut h, "Frequency", -36.);
    change(&mut h, "Threshold", 28.);
    let slots = session(&h).document().tracks()[0].devices();
    assert!(slots[0].params().get("freq_hz").unwrap() > 1000.);
    assert!(slots[1].params().get("threshold_db").unwrap() < -18.);
    until(&mut h, "visualizer input", |s| {
        let mut scope = vec![];
        s.scope(&mut scope);
        s.master_meter().rms_r > 0. && scope.iter().any(|x| x.abs() > 0.001)
    });
    ctrl(&mut h, Key::S);
    settle(&mut h);
    assert!(!session(&h).is_dirty());
    assert_eq!(case.info(&case.song())["device_count"], 2);
}

#[test]
fn j6_null_output_matches_cli() {
    let case = Case::new("GUI-J6");
    let mut h = fixture(&case);
    assert_eq!(session(&h).engine().sample_rate, 48_000);
    let renders = [64, 512, 4096].map(|block| {
        let wav = case.render(&case.song(), &format!("{block}.wav"), block, BAR);
        wav.as_chunks::<2>()
            .0
            .iter()
            .map(|[l, r]| 0.5 * (l + r))
            .collect::<Vec<_>>()
    });
    let onset = |pcm: &[f32]| pcm.iter().position(|&x| x.abs() > 1e-6);
    let cli_onset = onset(&renders[0]).expect("silent CLI mix");
    assert!(cli_onset >= 24_000, "missing first beat of silence");

    // Each UI frame drains the scope once. The live cursor can advance again
    // before we read it, so keep stepping until the aligned bar is in hand.
    let mut scope = vec![];
    let deadline = Instant::now() + Duration::from_secs(15);
    h.key_press(Key::Space);
    let offset = loop {
        h.step();
        let s = session(&h);
        s.scope(&mut scope);
        let engine = s.engine();
        if engine.position_samples >= 96_512
            && let Some(first) = onset(&scope)
        {
            let offset = first.checked_sub(cli_onset).expect("missing scope lead-in");
            if scope.len() >= offset + BAR {
                break offset;
            }
        }
        assert!(
            Instant::now() < deadline,
            "waiting for {BAR} samples: scope len={}, onset={:?}, CLI onset={cli_onset}, {engine:?}",
            scope.len(),
            onset(&scope)
        );
        std::thread::sleep(Duration::from_millis(5));
    };
    h.key_press(Key::Space);
    h.run_steps(2);

    // Only stopped-thread silence may precede Play. Keep the entire lead-in
    // and all non-silent samples in the same window for every block size.
    assert!(scope[..offset].iter().all(|x| *x == 0.));
    assert!(scope[offset + BAR..].iter().all(|x| *x == 0.));
    for mono in &renders {
        assert_eq!(onset(mono), Some(cli_onset));
        crate::playback::assert_pcm(&scope[offset..offset + BAR], mono);
    }
}

#[test]
fn j5_clap_controls_and_state() {
    use crate::fixture::Codec;
    use rizz_core::document::Blob;
    use rizz_core::edit::{EditCommand, apply};
    use rizz_core::{DeviceKind, Document};
    use rizz_persist::open_project;
    use rizz_test_plugin::{PARAM_GAIN, PLUGIN_NAME, decode_state};

    fn state_bytes(doc: &Document) -> &[u8] {
        let DeviceKind::Clap {
            state: Some(blob), ..
        } = doc.tracks()[0].devices()[2].kind()
        else {
            panic!("state not captured")
        };
        blob.as_bytes()
    }

    let case = Case::new("GUI-J5");
    let module = crate::plugin::install_fixture(&case);
    settings(
        &case,
        serde_json::json!({"plugin_folders":[case.dir.join("unrelated")]}),
    );
    let take = Take::mixed(&case.dir);
    save(&case.song(), &take.doc, &take.ext);
    let launch_fixture = || launch_with_plugins(&case.dir, Some(case.song()), vec![module.clone()]);
    let mut h = launch_fixture();
    let extensions = open_project(&case.song(), &Codec).unwrap().extensions;
    assert!(!extensions.is_empty());
    crate::plugin::assert_fixture(session(&h).host(), &module);
    select_low(&mut h);
    h.get_by_label("Close Studio").click();
    h.run_steps(3);
    devices(&mut h);
    insert(&mut h, 2, PLUGIN_NAME);
    let slot = &session(&h).document().tracks()[0].devices()[2];
    let DeviceKind::Clap { instance, .. } = *slot.kind() else {
        panic!("not a CLAP slot")
    };
    let device = slot.id();
    assert_eq!(session(&h).host().checked_out_instances(), [instance]);
    h.get_by_label("Plugin controls").click();
    h.run_steps(4);
    // The built-in Filter also labels a knob Gain. Close the bottom dock
    // while the standalone Plugin controls window stays open.
    h.key_press(Key::Tab);
    h.run_steps(3);
    let slider = h.get_by_role_and_label(egui::Role::Slider, "Gain").rect();
    drag(
        &mut h,
        slider.center(),
        slider.left_center() + vec2(slider.width() * 0.25, 0.),
    );
    let gain = |s: &Session| {
        s.host()
            .generic_params(instance)
            .unwrap()
            .into_iter()
            .find(|p| p.info.id == PARAM_GAIN)
            .unwrap()
            .value
            .unwrap()
    };
    let changed = gain(session(&h));
    assert!(changed > 0. && changed < 1., "gain: {changed}");
    #[cfg(windows)]
    {
        h.get_by_label("Open editor").click();
        h.run_steps(3);
        assert!(session(&h).host().is_editor_open(instance));
        h.get_by_label("Close editor").click();
        h.run_steps(2);
        assert!(!session(&h).host().is_editor_open(instance));
    }
    until(&mut h, "quiet-period state capture", |s| s.undo_len() == 2);
    let checkpoint = session(&h).document().clone();
    ctrl(&mut h, Key::S);
    settle(&mut h);
    assert!(!session(&h).is_dirty());
    assert_eq!(session(&h).undo_len(), 2);
    assert!(Arc::ptr_eq(session(&h).document(), &checkpoint));

    // The writer captures live state without replacing the undo checkpoint.
    // Only the fixture's v1 processed-block counter can advance between them.
    let saved = open_project(&case.song(), &Codec).unwrap();
    assert_eq!(saved.extensions, extensions);
    let before = state_bytes(&checkpoint);
    let written = state_bytes(&saved.document);
    let edit = decode_state(before).expect("invalid checkpoint state");
    let disk = decode_state(written).expect("invalid saved state");
    assert_eq!(edit.gain, changed);
    assert_eq!(disk.gain, edit.gain);
    assert_eq!(edit.latency, 0);
    assert_eq!(disk.latency, edit.latency);
    assert_eq!(&before[4..8], &1_u32.to_le_bytes());
    assert_eq!(&written[..8], &before[..8], "fixture magic/version");
    assert_eq!(&written[16..], &before[16..]);
    assert!(disk.counter >= edit.counter, "{edit:?} -> {disk:?}");
    let mut expected = before.to_vec();
    expected[8..16].copy_from_slice(&disk.counter.to_le_bytes());
    let expected = apply(
        &checkpoint,
        &EditCommand::SetPluginState {
            device,
            state: Some(Blob::new(expected)),
        },
    )
    .unwrap();
    assert_eq!(saved.document, expected);

    drop(h);
    let h = launch_fixture();
    let s = session(&h);
    crate::plugin::assert_fixture(s.host(), &module);
    assert_eq!(s.document(), &saved.document);
    assert_eq!(s.device_latency(device), Some(0));
    assert_eq!(gain(s), changed);
    assert_eq!(s.host().checked_out_instances(), [instance]);
    assert_eq!(
        case.info(&case.song())["tracks"][0]["devices"][2]["state_bytes"],
        written.len()
    );
}

#[derive(Debug)]
struct DropWav(PathBuf);
impl egui::DroppedFile for DropWav {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn j1_drop_move_trim_space() {
    let case = Case::new("GUI-J1");
    let mut h = launch(&case.dir, None);
    let initial = session(&h).document().meta().id;
    ctrl(&mut h, Key::N);
    assert_ne!(session(&h).document().meta().id, initial);
    let view = &mut h.state_mut().as_mut().unwrap().shell.arrange;
    view.set_view(0.125, 0.);
    view.grid = GridStep::Sixteenth;
    h.run_steps(2);
    let at = lane(&h, 0, 24);
    h.hover_at(at);
    h.step();
    for (name, hz) in [("Low.wav", 220.), ("High.wav", 660.)] {
        let path = case.dir.join(name);
        rizz_fixtures::write_wav(
            &path,
            &[source(hz)],
            48_000,
            rizz_fixtures::WavFormat::Float32,
        )
        .unwrap();
        h.input_mut().dropped_files.push(Arc::new(DropWav(path)));
    }
    h.step();
    settle(&mut h);
    let s = session(&h);
    assert_eq!(s.doc().tracks.len(), 2);
    assert_eq!(s.undo_len(), 1);
    assert_eq!(s.peaks().media.len(), 2);
    for track in &s.doc().tracks {
        assert_eq!((track.clips[0].start, track.clips[0].length), (0, 1920));
    }
    // Clear the multi-selection made by the drop before grabbing one clip.
    let empty = lane(&h, 0, 3000);
    drag(&mut h, empty, empty);
    for (i, (track, start, end)) in [
        (0, 960, 1920),
        (0, 2864, 2400),
        (1, 960, 2880),
        (1, 1936, 2160),
    ]
    .into_iter()
    .enumerate()
    {
        let from = lane(&h, track, start);
        let to = lane(&h, track, end);
        drag(&mut h, from, to);
        assert_eq!(session(&h).undo_len(), i + 2);
    }
    let tracks = &session(&h).doc().tracks;
    let a = &tracks[0].clips[0];
    let b = &tracks[1].clips[0];
    assert_eq!(
        (a.start, a.length, b.start, b.length),
        (960, 1440, 2160, 1680)
    );
    assert_eq!(
        session(&h).document().tracks()[1].clips()[0]
            .source_offset()
            .get(),
        6000
    );
    h.key_press(Key::Space);
    let mut heard = [false; 2];
    until(&mut h, "both tracks playing", |s| {
        for (i, active) in heard.iter_mut().enumerate() {
            *active |= s.track_meter(i).peak_l > 0.01;
        }
        s.engine().playing && s.engine().position_samples >= 60_000 && heard == [true; 2]
    });
    h.key_press(Key::Space);
    until(&mut h, "stop and return", |s| {
        !s.engine().playing && s.engine().position_samples == 0
    });
    h.state_mut()
        .as_mut()
        .unwrap()
        .session
        .save_as(case.song())
        .unwrap();
    settle(&mut h);
    case.render(&case.song(), "arranged.wav", 512, BAR);
}

#[test]
fn j3_save_guard_and_reopen() {
    let case = Case::new("GUI-J3");
    let mut h = fixture(&case);
    select_low(&mut h);
    h.key_press(Key::ArrowRight);
    h.run_steps(2);
    let expected = session(&h).document().clone();
    assert_eq!(expected.tracks()[0].clips()[0].start().get(), 1200);
    ctrl(&mut h, Key::N);
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(session(&h).is_dirty());
    assert!(Arc::ptr_eq(session(&h).document(), &expected));
    ctrl(&mut h, Key::N);
    h.get_by_label("Save").click();
    until(&mut h, "guarded New after save", |s| {
        s.doc().tracks.is_empty()
    });
    drop(h);
    let h = launch(&case.dir, Some(case.song()));
    let s = session(&h);
    assert_eq!(*s.document(), expected);
    assert!(!s.is_dirty());
    assert_eq!(s.peaks().media.len(), 2);
    assert_eq!(
        case.info(&case.song())["tracks"][0]["clips"][0]["start_ticks"],
        1200
    );
}

#[test]
fn j4_undo_redo_shortcuts() {
    let case = Case::new("GUI-J4");
    let mut h = fixture(&case);
    select_low(&mut h);
    let mut states = vec![session(&h).document().clone()];
    for key in [
        Key::ArrowRight,
        Key::ArrowRight,
        Key::ArrowDown,
        Key::ArrowRight,
        Key::ArrowUp,
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::ArrowRight,
        Key::ArrowLeft,
        Key::Delete,
    ] {
        h.key_press(key);
        h.run_steps(2);
        assert_eq!(session(&h).undo_len(), states.len());
        states.push(session(&h).document().clone());
    }
    assert!(session(&h).doc().tracks[0].clips.is_empty());
    for state in states[..10].iter().rev() {
        ctrl(&mut h, Key::Z);
        assert!(Arc::ptr_eq(state, session(&h).document()));
    }
    assert!(!session(&h).is_dirty());
    for state in &states[1..=5] {
        ctrl(&mut h, Key::Y);
        assert!(Arc::ptr_eq(state, session(&h).document()));
    }
    assert_eq!(session(&h).doc().tracks[0].clips[0].start, 1680);
    ctrl(&mut h, Key::A);
    assert_eq!(session(&h).selection().clips.len(), 2);
    ctrl(&mut h, Key::D);
    assert!(!session(&h).can_redo());
    assert_eq!(session(&h).doc().tracks[1].clips[1].start, 4320);
    ctrl(&mut h, Key::Z);
    ctrl(&mut h, Key::A);
    ctrl(&mut h, Key::C);
    assert!(session(&h).has_clipboard());
    let target = session(&h).selection().track.unwrap();
    let mut ruler = lane(&h, 0, 3840);
    ruler.y = h.state().as_ref().unwrap().shell.last_central_rect.top() + RULER_HEIGHT / 2.;
    drag(&mut h, ruler, ruler);
    until(&mut h, "seek to bar two", |s| {
        s.engine().position_samples == 96_000
    });
    ctrl(&mut h, Key::V);
    let pasted = session(&h).document().track(target).unwrap().clips();
    assert_eq!(pasted.len(), 3);
    assert_eq!(
        (pasted[1].start().get(), pasted[2].start().get()),
        (3840, 4320)
    );
    ctrl(&mut h, Key::X);
    assert_eq!(
        session(&h).document().track(target).unwrap().clips().len(),
        1
    );
}
