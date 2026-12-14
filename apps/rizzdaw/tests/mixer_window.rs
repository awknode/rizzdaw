//! W0. Include directly until the shell declares the module.
#[path = "../../../crates/rizz-ui/src/app_shell/detached.rs"]
mod detached;

use detached::DetachablePanel::Mixer;
use egui::{Context, RawInput, Ui, ViewportId, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use rizz_ui::app_shell::{Intents, LayoutState, docks};
use rizz_ui::keymap::CommandId;
use rizz_ui::model::UiModel;
use rizzdaw::RizzApp;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Profile(PathBuf);
impl Profile {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("rizz-w0-{}", rizz_core::ProjectId::new()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn playback(&self, ctx: &Context) -> RizzApp {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow");
        let mut song: serde_json::Value =
            serde_json::from_slice(&std::fs::read(src.join("Afterglow-Live.rizz.json")).unwrap())
                .unwrap();
        let project = &mut song["project"];
        project["media"].as_array_mut().unwrap().truncate(1);
        std::fs::copy(src.join("break.wav"), self.0.join("break.wav")).unwrap();
        let tracks = project["tracks"].as_array_mut().unwrap();
        tracks.truncate(1);
        let mut track = tracks.pop().unwrap();
        for n in 1..=32 {
            track["name"] = format!("Break {n}").into();
            track["volume_db"] = (-36).into();
            track["id"] = rizz_core::TrackId::new().to_string().into();
            for c in track["clips"].as_array_mut().unwrap() {
                c["id"] = rizz_core::ClipId::new().to_string().into();
            }
            tracks.push(track.clone());
        }
        let path = self.0.join("meter.rizz.json");
        std::fs::write(&path, serde_json::to_vec(&song).unwrap()).unwrap();
        let mut app = RizzApp::null_audio(ctx, &self.0).unwrap();
        app.session.open(path).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while app.session.busy() {
            assert!(Instant::now() < deadline);
            app.session.tick().unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(app.session.doc().tracks.len(), 32);
        app.command(CommandId::PlayStop);
        app
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn embedded(check: impl FnOnce(&mut Harness<'_, Option<RizzApp>>)) {
    let profile = Profile::new();
    let mut h = Harness::builder()
        .with_size(vec2(1440., 900.))
        .build_ui_state(
            |ui, app: &mut Option<RizzApp>| {
                ui.ctx().set_embed_viewports(true);
                app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), &profile.0).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.run_steps(4);
    h.get_by_label("Pop out").click();
    h.run_steps(4);
    check(&mut h);
}

#[test]
#[ignore = "W1 red: expose the embedded mixer"]
fn detach() {
    embedded(|h| {
        h.get_by_label("Close mixer");
        h.get_by_label("Master output"); // exactly one strip
        assert!(h.query_by_label("Pop out").is_none());
    });
}

#[test]
#[ignore = "W1 red: closing the child must not close the project"]
fn close_redocks() {
    embedded(|h| {
        h.get_by_label("Close mixer").click();
        h.run_steps(6);
        h.get_by_label("Pop out");
        h.get_by_label("Master output");
        assert!(h.query_by_label("Bring back").is_none());
    });
}

#[test]
#[ignore = "W1 red: retain a dock placeholder"]
fn dock_placeholder() {
    embedded(|h| {
        h.get_by_label("Mixer is open in its own window");
        h.get_by_label("Bring back").click();
        h.run_steps(6);
        assert!(h.query_by_label("Close mixer").is_none());
        h.get_by_label("Pop out");
    });
}

#[test]
#[ignore = "W1 red: Space from the mixer drives the real transport"]
fn focused_space() {
    embedded(|h| {
        h.get_by_label("Master output").click();
        h.run_steps(2);
        assert!(!h.state().as_ref().unwrap().session.engine().playing);
        for expected in [true, false] {
            h.key_press(egui::Key::Space);
            h.run_steps(2);
            let deadline = Instant::now() + Duration::from_secs(2);
            while h.state().as_ref().unwrap().session.engine().playing != expected {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(3));
                h.step();
            }
        }
    });
}

struct Probe {
    app: RizzApp,
    layout: LayoutState,
    dock: docks::DockState,
}

#[test]
fn spike_embeds_and_returns_the_dock_on_close() {
    let profile = Profile::new();
    let mut h = Harness::builder()
        .with_size(vec2(1600., 900.))
        .build_ui_state(
            |ui, state: &mut (Option<Probe>, bool)| {
                ui.ctx().set_embed_viewports(true);
                let p = state.0.get_or_insert_with(|| Probe {
                    app: RizzApp::null_audio(ui.ctx(), &profile.0).unwrap(),
                    layout: LayoutState::default(),
                    dock: Default::default(),
                });
                if state.1 {
                    state.1 = Mixer.immediate(ui.ctx(), "W0", |ui| p.mixer(ui));
                } else {
                    p.mixer(ui);
                }
            },
            (None, true),
        );
    h.run_steps(4);
    h.get_by_label("Master output");
    h.get_by_label("Close mixer").click();
    h.run_steps(6);
    assert!(!h.state().1);
    h.get_by_label("Master output");
}

impl Probe {
    fn mixer(&mut self, ui: &mut Ui) {
        let mut intents = Intents::default();
        docks::bottom_dock(
            ui,
            &mut self.layout,
            &mut self.dock,
            &self.app.session,
            &mut intents,
        );
        for action in intents.actions {
            self.app.session.apply(action).unwrap();
        }
        for cmd in intents.commands {
            self.app.command(cmd);
        }
    }
}

thread_local! {
    // The deferred callback cannot capture a !Send session. Like eframe, this
    // integration invokes both viewports on the event-loop thread.
    static PROBE: RefCell<Option<Probe>> = const { RefCell::new(None) };
    static CHILD: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

fn input(viewport_id: ViewportId, height: f32) -> RawInput {
    let mut input = RawInput {
        viewport_id,
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            vec2(1440., height),
        )),
        ..Default::default()
    };
    if viewport_id != ViewportId::ROOT {
        input.viewports.entry(viewport_id).or_default().parent = Some(ViewportId::ROOT);
    }
    input
}

fn child(ctx: &Context, draw: impl FnMut(&mut Ui)) {
    let start = Instant::now();
    let out = ctx.run_ui(input(Mixer.id(), 360.), draw);
    std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
    CHILD.set(CHILD.get() + start.elapsed());
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Docked,
    Immediate,
    Deferred,
}

fn frame(ctx: &Context, mode: Mode) {
    let height = if mode == Mode::Docked { 1080. } else { 720. };
    let out = ctx.run_ui(input(ViewportId::ROOT, height), |ui| {
        PROBE.with_borrow_mut(|p| {
            let probe = p.as_mut().unwrap();
            if mode == Mode::Docked {
                egui::Panel::bottom("probe")
                    .exact_size(360.)
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| probe.mixer(ui));
            }
            probe.app.ui(ui);
            match mode {
                Mode::Docked => (),
                Mode::Immediate => assert!(Mixer.immediate(ctx, "W0", |ui| probe.mixer(ui))),
                Mode::Deferred => Mixer.deferred(ctx, "W0", |ui| {
                    PROBE.with_borrow_mut(|p| p.as_mut().unwrap().mixer(ui));
                }),
            }
        });
    });
    std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
    if mode == Mode::Deferred {
        let cb = out.viewport_output[&Mixer.id()]
            .viewport_ui_cb
            .as_ref()
            .unwrap();
        child(ctx, |ui| cb(ui));
    }
}

fn cpu_ns() -> u64 {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
#[ignore = "Linux release measurement; set RIZZ_W0=1"]
fn playback() {
    assert_eq!(std::env::var("RIZZ_W0").as_deref(), Ok("1"));
    let profile = Profile::new();
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    Context::set_immediate_viewport_renderer(|ctx, vp| {
        assert_eq!(vp.ids.this, Mixer.id());
        child(ctx, vp.viewport_ui_cb);
    });
    let mut app = profile.playback(&ctx);
    app.shell.layout.dock_open = false;
    PROBE.set(Some(Probe {
        app,
        layout: LayoutState::default(),
        dock: Default::default(),
    }));
    const FRAMES: usize = 180;
    for mode in [Mode::Docked, Mode::Immediate, Mode::Deferred] {
        for _ in 0..30 {
            frame(&ctx, mode);
            std::thread::sleep(Duration::from_millis(16));
        }
        CHILD.set(Duration::ZERO);
        let mut changes = [0; 32];
        let mut last = [0.; 32];
        let mut total = Duration::ZERO;
        let cpu = cpu_ns();
        for _ in 0..FRAMES {
            let start = Instant::now();
            frame(&ctx, mode);
            total += start.elapsed();
            PROBE.with_borrow(|p| {
                let s = &p.as_ref().unwrap().app.session;
                assert!(s.engine().playing);
                for i in 0..32 {
                    let peak = s.track_meter(i).peak_l;
                    if peak > 0. && peak != last[i] {
                        changes[i] += 1;
                    }
                    last[i] = peak;
                }
            });
            std::thread::sleep(Duration::from_secs_f64(1. / 60.).saturating_sub(start.elapsed()));
        }
        let cpu = (cpu_ns() - cpu) as f64 / FRAMES as f64 / 1e6;
        let ms = |d: Duration| d.as_secs_f64() * 1000. / FRAMES as f64;
        let min = changes.into_iter().min().unwrap();
        println!(
            "{mode:?}: root {:.3} child {:.3} cpu {cpu:.3} ms min changes {min}",
            ms(total - CHILD.get()),
            ms(CHILD.get())
        );
        assert!(min > 30);
    }
    PROBE.set(None);
}
