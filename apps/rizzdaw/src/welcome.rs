//! Native startup only. CLI, plugin helpers and headless hosts bypass this wrapper.
use rizz_ui::model::UiModel;
use rizz_ui::vm::welcome::{self, Page, STEPS};
use rizzdaw::{AppOptions, RecoveryPolicy, RizzApp, Starter, capture::Audition};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime},
};

pub struct Desktop {
    pub app: RizzApp,
    pub welcome: Welcome,
}
impl eframe::App for Desktop {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let skip = self.app.shell.arrange.skip_welcome;
        self.app.shell.arrange.skip_welcome |= self.welcome.choosing();
        eframe::App::ui(&mut self.app, ui, frame);
        self.app.shell.arrange.skip_welcome = skip;
        self.welcome.show(ui.ctx(), &mut self.app);
    }
}

#[derive(Debug)]
enum Ready {
    Preview(Stamp, Vec<[f32; 2]>),
    Song(PathBuf),
}
type Stamp = (u64, SystemTime);
fn stamp(cli: &Path) -> Option<Stamp> {
    let meta = cli.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    Some((meta.len(), meta.modified().ok()?))
}

struct Job {
    rx: mpsc::Receiver<Result<Ready, String>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
pub struct Welcome {
    epoch: Option<u64>,
    page: Page,
    style: Starter,
    preference: PathBuf,
    root: PathBuf,
    cli: PathBuf,
    demos: Vec<(&'static str, PathBuf)>,
    worker: Option<Job>,
    cache: Option<(Stamp, Vec<[f32; 2]>)>,
    audio: Audition,
    message: String,
}

fn run(command: &mut Command, cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let started = Instant::now();
    loop {
        if cancel.load(Ordering::Acquire) || started.elapsed() > Duration::from_secs(90) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Style preparation cancelled or timed out".into());
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                return Err(format!(
                    "Style unavailable: companion CLI exited with {status}"
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.to_string());
            }
        }
    }
}

fn generate_style(
    cli: &Path,
    root: &Path,
    style: Starter,
    preview: bool,
    cancel: &AtomicBool,
) -> Result<Ready, String> {
    let version = stamp(cli).ok_or("Companion CLI unavailable")?;
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let staging = preview
        .then(|| rizzdaw_cli::Staging::new(root))
        .transpose()
        .map_err(|e| e.to_string())?;
    let folder = staging.as_ref().map_or(root, |s| s.path()).join(format!(
        "{} {}",
        style.title(),
        uuid::Uuid::new_v4()
    ));
    generate_at(cli, &folder, preview, cancel, version, style)
}

fn generate_at(
    cli: &Path,
    folder: &Path,
    preview: bool,
    cancel: &AtomicBool,
    version: Stamp,
    style: Starter,
) -> Result<Ready, String> {
    if folder.symlink_metadata().is_ok() {
        return Err("Style output already exists".into());
    }
    run(Command::new(cli).args(style.command()).arg(folder), cancel)?;
    let path = folder.join("Song.rizz");
    if !path.is_file() {
        return Err("Missing generated song".into());
    }
    if !preview {
        return Ok(Ready::Song(path));
    }
    let wav = folder.join("preview.wav");
    let mut render = Command::new(cli);
    render
        .arg("render")
        .arg(path)
        .arg(&wav)
        .args(["--rate", "48000"]);
    // Keep the master and sidechain history from zero. Start audition at
    // bar 25 so Space previews the wobble rather than the intro alone.
    let start = match style {
        Starter::Orchard => 0,
        Starter::PressureLock => {
            render.args(["--range", "32"]);
            (24 * 4 * 60 * 48_000 + 70) / 140
        }
    };
    run(&mut render, cancel)?;
    if stamp(cli) != Some(version) {
        return Err("Companion changed during preview".into());
    }
    read_preview(&wav, version, start)
}

fn read_preview(wav: &Path, version: Stamp, start: u32) -> Result<Ready, String> {
    if !wav.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err("Expected a regular preview file".into());
    }
    let mut input = hound::WavReader::open(wav).map_err(|e| e.to_string())?;
    let spec = input.spec();
    if spec.channels != 2 || spec.sample_rate != 48000 {
        return Err("Expected a stereo 48 kHz preview".into());
    }
    if start > 0 {
        input.seek(start).map_err(|e| e.to_string())?;
    }
    let samples = match spec.sample_format {
        hound::SampleFormat::Float => input
            .samples::<f32>()
            .take(960000)
            .collect::<Result<Vec<_>, _>>(),
        hound::SampleFormat::Int => {
            let scale = 2f32.powi(i32::from(spec.bits_per_sample) - 1);
            input
                .samples::<i32>()
                .take(960000)
                .map(|v| v.map(|s| s as f32 / scale))
                .collect()
        }
    }
    .map_err(|e| e.to_string())?;
    if samples.len() != 960000 || !samples.iter().all(|v| v.is_finite()) {
        return Err("Incomplete preview".into());
    }
    Ok(Ready::Preview(
        version,
        samples
            .as_chunks::<2>()
            .0
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let gain = ((479999 - i) as f32 / 2400.).min(1.);
                [s[0].clamp(-1., 1.) * gain, s[1].clamp(-1., 1.) * gain]
            })
            .collect(),
    ))
}

impl Welcome {
    pub fn connect_browser(&self, app: &mut RizzApp) {
        let cli = self.cli.clone();
        app.set_style_preview(move |style, cancel| {
            let Ready::Preview(_, frames) =
                generate_style(&cli, &std::env::temp_dir(), style, true, cancel)?
            else {
                return Err("Expected a style preview".into());
            };
            Ok(frames)
        });
    }

    pub fn new(options: &AppOptions, mix_map: bool) -> Self {
        let paths = options
            .paths
            .as_ref()
            .expect("native startup supplies profile paths");
        let preference = paths.settings.with_file_name("welcome-v1.done");
        let suppressed = options.no_start_dialog
            || options.project.is_some()
            || options.dev_gallery
            || options.null_audio
            || mix_map
            || !matches!(options.recovery, RecoveryPolicy::Ask);
        let page = welcome::start(suppressed, &preference);
        let exe = std::env::current_exe().expect("native startup resolved its executable");
        let cli = exe.with_file_name(format!("rizzdaw-cli{}", std::env::consts::EXE_SUFFIX));
        let demos = if page != Page::Choose {
            vec![]
        } else {
            [
                ("Afterglow", "afterglow/Afterglow.rizz.json"),
                ("Night Market", "night-market/Night Market.rizz.json"),
                (
                    "Rose Quartz",
                    "factory/sessions/Rose Quartz/Rose Quartz - Full Mix.rizz.json",
                ),
                (
                    "Signal Hill",
                    "factory/sessions/Signal Hill/Signal Hill - Full Mix.rizz.json",
                ),
                (
                    "Silt Radio",
                    "factory/sessions/Silt Radio/Silt Radio - Full Mix.rizz.json",
                ),
            ]
            .into_iter()
            .filter_map(|(name, file)| {
                exe.ancestors()
                    .skip(1)
                    .take(3)
                    .map(|dir| dir.join("examples").join(file))
                    .chain([Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../examples")
                        .join(file)])
                    .find(|path| path.is_file())
                    .map(|path| (name, path))
            })
            .collect()
        };
        Self {
            epoch: None,
            page,
            style: Starter::Orchard,
            preference,
            cli,
            demos,
            root: paths.local.join("Style songs"),
            worker: None,
            cache: None,
            audio: Audition::default(),
            message: String::new(),
        }
    }

    fn cancel(&mut self) {
        self.worker = None;
        self.audio.stop();
    }

    fn invalidate(&mut self) {
        if self
            .cache
            .as_ref()
            .is_some_and(|(version, _)| stamp(&self.cli) != Some(*version))
        {
            self.cache = None;
            self.audio.stop();
        }
    }

    fn request(&mut self, preview: bool) {
        self.message.clear();
        self.cancel();
        self.invalidate();
        if preview && let Some((_, frames)) = &self.cache {
            if let Err(e) = self.audio.play(frames.clone(), 48000, false) {
                self.message = e;
            }
            return;
        }
        let cli = self.cli.clone();
        let root = if preview {
            self.root.join("Previews")
        } else {
            self.root.clone()
        };
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::<AtomicBool>::default();
        self.worker = Some(Job {
            rx,
            cancel: cancel.clone(),
        });
        let style = self.style;
        std::thread::spawn(move || {
            let _ = tx.send(generate_style(&cli, &root, style, preview, &cancel));
        });
    }

    fn styles(&mut self, ui: &mut egui::Ui) {
        let mut selected = self.style;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut selected, Starter::Orchard, "Glass Orchard");
            ui.selectable_value(&mut selected, Starter::PressureLock, "Dubstep");
        });
        if selected != self.style {
            // Retire both the previous receiver and any cached audition. A
            // companion binary stamp alone doesn't distinguish the two songs.
            self.cancel();
            self.cache = None;
            self.message.clear();
            self.style = selected;
        }
        match self.style {
            Starter::Orchard => {
                ui.label("D minor · 114 BPM · 8 bars");
                ui.label("A skipping figure opens into a two-part answer.");
            }
            Starter::PressureLock => {
                ui.heading(self.style.title());
                ui.label("F minor · 140 BPM · 64 bars");
                ui.label("Half-time drums and a shifting wobble bass. Preview starts at the first drop, bar 25.");
            }
        }
        self.invalidate();
        if self.worker.is_some() {
            ui.spinner();
            ui.label(format!("Preparing {}…", self.style.title()));
            if ui.button("Cancel preparation").clicked() {
                self.cancel();
            }
        } else if !self.cli.is_file() {
            ui.label(
                "Install the companion rizzdaw-cli beside the app to create or preview this style.",
            );
        } else {
            if self.audio.position().is_some() {
                if ui.button("Stop preview").clicked() {
                    self.audio.stop();
                }
            } else if ui.button("Preview 10 seconds").clicked() {
                self.request(true);
            }
            if ui.button("Create song").clicked() {
                self.request(false);
            }
            ui.small(format!("New projects: {}", self.root.display()));
        }
    }

    fn choosing(&self) -> bool {
        matches!(self.page, Page::Choose | Page::Styles | Page::Demos)
    }

    fn collect_style(&mut self) -> Option<PathBuf> {
        let result = match self.worker.as_ref()?.rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return None,
            result => result.unwrap_or_else(|_| Err("Preview worker stopped".into())),
        };
        self.worker = None;
        match result {
            Ok(Ready::Preview(version, frames)) if stamp(&self.cli) == Some(version) => {
                self.cache = Some((version, frames));
                self.request(true);
            }
            Ok(Ready::Preview(..)) => self.message = "Companion changed; preview again".into(),
            Ok(Ready::Song(path)) => return Some(path),
            Err(e) => self.message = e,
        }
        None
    }

    fn show(&mut self, ctx: &egui::Context, app: &mut RizzApp) {
        self.audio.poll();
        if welcome::take_replay(ctx) {
            self.cancel();
            self.page = Page::Tour(0);
        }
        if self.page == Page::Closed {
            return;
        }
        // New Project can replace an empty document with another empty one.
        // Don't let either a queued song or a preview follow the replacement.
        let epoch = app.session.studio_epoch();
        if self.choosing() && (*self.epoch.get_or_insert(epoch) != epoch || app.session.is_dirty())
        {
            self.cancel();
            self.page = Page::Closed;
            return;
        }
        if app.session.recovery_path().is_some()
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || app.shell.unsaved_dialog_open()
            || app.shell.palette_open()
            || app.shell.show_shortcuts
            || app.shell.show_about
            || app.shell.show_gallery
            || !ctx.input(|i| i.focused && !i.viewport().close_requested())
            || ctx.any_popup_open()
            || egui::Popup::is_any_open(ctx)
            || ctx.text_edit_focused()
        {
            self.cancel();
            return;
        }
        if !matches!(self.page, Page::Tour(_))
            && (app.session.project_path().is_some()
                || !app.session.document().tracks().is_empty()
                || app.session.undo_len() > 0)
        {
            self.page = Page::Closed;
            self.cancel();
            return;
        }
        if self.audio.position().is_some() || self.worker.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if self.choosing() && (app.session.engine().playing || app.session.is_saving()) {
            self.cancel();
            return;
        }
        let mut open = true;
        let mut song = None;
        let tour = matches!(self.page, Page::Tour(_));
        let mut dismiss = false;
        egui::Window::new(if tour {
            "Guided tour"
        } else {
            "Welcome to RizzDAW"
        })
        .open(&mut open)
        .collapsible(false)
        .default_width(320.)
        .default_pos(if tour {
            egui::pos2(28., 100.)
        } else {
            ctx.content_rect().center() - egui::vec2(170., 140.)
        })
        .show(ctx, |ui| {
            match self.page {
                Page::Choose => {
                    ui.heading("How would you like to start?");
                    if ui.button("Start from a style").clicked() {
                        self.page = Page::Styles;
                    }
                    if ui.button("Open a demo").clicked() {
                        self.page = Page::Demos;
                    }
                    if ui.button("Empty project").clicked() {
                        dismiss = true;
                    }
                    if ui.button("Take the guided tour").clicked() {
                        self.page = Page::Tour(0);
                    }
                }
                Page::Styles => self.styles(ui),
                Page::Demos => {
                    for (name, path) in &self.demos {
                        if ui.button(*name).clicked() {
                            song = Some(path.clone());
                        }
                    }
                    if self.demos.is_empty() {
                        ui.label(
                            "No example projects installed. Use File → Open to choose a demo.",
                        );
                    }
                }
                Page::Tour(i) => {
                    let (title, text) = STEPS[i];
                    ui.heading(format!("{} / 6 · {title}", i + 1));
                    ui.label(text);
                    ui.horizontal(|ui| {
                        if ui.button("Skip tour").clicked() {
                            dismiss = true;
                        }
                        if i > 0 && ui.button("Previous").clicked() {
                            self.page = Page::Tour(i - 1);
                        }
                        if ui.button(if i == 5 { "Finish" } else { "Next" }).clicked()
                            && let Err(e) = self.page.advance(&self.preference)
                        {
                            tracing::warn!("Tour preference: {e}");
                        }
                    });
                }
                Page::Closed => {}
            }
            if matches!(self.page, Page::Styles | Page::Demos)
                && self.worker.is_none()
                && ui.button("Back").clicked()
            {
                self.page = Page::Choose;
                self.audio.stop();
                self.message.clear();
            }
            if !self.message.is_empty() {
                ui.label(&self.message);
            }
        });
        if !open || dismiss {
            self.cancel();
            if let Err(e) = self.page.dismiss(&self.preference) {
                tracing::warn!("Welcome preference: {e}");
            }
            return;
        }
        // Keep Cancel and the starter choices clickable through the release
        // frame, even if the worker finished while the pointer was down.
        if self.page == Page::Styles && self.worker.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
            if ctx.input(|i| i.pointer.any_down()) {
                return;
            }
            song = self.collect_style();
        }
        if let Some(path) = song {
            match app.open_welcome_project(path) {
                Ok(()) => self.page = Page::Tour(0),
                Err(e) => self.message = e,
            }
        }
    }
}

#[cfg(test)]
mod tests;
