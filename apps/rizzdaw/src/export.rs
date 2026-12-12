//! T-35: snapshot on the UI thread, serialize and supervise on a worker,
//! then render in a separate process with a fresh, main-thread CLAP host.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rizz_ui::theme::{DANGER, SUCCESS, WARNING};
use rizzdaw_cli::{Progress, RenderArgs, Rendered, Staging};

use crate::Session;

#[derive(Clone, Copy)]
pub struct WavOptions {
    pub rate: u32,
    pub block: usize,
    pub pcm24: bool,
}

impl Default for WavOptions {
    fn default() -> Self {
        Self {
            rate: 48_000,
            block: 512,
            pcm24: false,
        }
    }
}

/// A job never borrows the live engine, host or document controller. Dropping
/// an in-flight job (including on app exit) cancels, reaps and cleans up.
pub struct WavExport {
    progress: Arc<Progress>,
    worker: Option<JoinHandle<Result<Rendered, String>>>,
}

impl Session {
    pub fn export_wav(
        &self,
        output: impl AsRef<Path>,
        options: WavOptions,
    ) -> Result<WavExport, String> {
        let output = output.as_ref();
        if !output
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
        {
            return Err("Choose a new filename ending in .wav".into());
        }
        let output = std::path::absolute(output).map_err(|e| e.to_string())?;
        let cli = std::path::absolute(&self.plugins.scanner).map_err(|e| e.to_string())?;
        let snapshot = self.export_snapshot()?;
        let local = std::path::absolute(&self.paths.local).map_err(|e| e.to_string())?;
        let cache = self.host().cache().clone();
        let progress = Arc::new(Progress::default());
        let monitor = progress.clone();
        let worker = thread::Builder::new()
            .name("rizz-export".into())
            .spawn(move || {
                // Keep private project/plugin data in the profile, even if the
                // user exports to a removable or shared destination.
                std::fs::create_dir_all(&local).map_err(|e| e.to_string())?;
                let dir = Staging::new(&local).map_err(|e| e.to_string())?;
                let project = dir.path().join("snapshot.rizz");
                let plugin_cache = dir.path().join("clap-cache.json");
                snapshot.write_export(&project)?;
                cache.save(&plugin_cache).map_err(|e| e.to_string())?;
                if monitor.cancelled() {
                    return Err("Export cancelled".into());
                }
                RenderArgs {
                    project,
                    output,
                    rate: Some(options.rate),
                    block: options.block,
                    range_bars: None,
                    pcm24: options.pcm24,
                    plugin_cache: Some(plugin_cache),
                }
                .render(&cli, &monitor)
                .map_err(|e| e.message)
            })
            .map_err(|e| e.to_string())?;
        Ok(WavExport {
            progress,
            worker: Some(worker),
        })
    }
}

impl WavExport {
    pub fn percent(&self) -> u8 {
        self.progress.percent()
    }

    pub fn cancel(&self) -> bool {
        self.progress.cancel()
    }

    /// Returns the result once, after all cleanup. Does not wait for a render.
    pub fn poll(&mut self) -> Option<Result<Rendered, String>> {
        if !self.worker.as_ref()?.is_finished() {
            return None;
        }
        let result = self
            .worker
            .take()?
            .join()
            .unwrap_or_else(|_| Err("Export worker stopped".into()));
        Some(result)
    }
}

impl Drop for WavExport {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            self.cancel();
            let _ = worker.join();
        }
    }
}

#[derive(Default)]
pub(crate) struct ExportDialog {
    open: bool,
    path: String,
    options: WavOptions,
    job: Option<WavExport>,
    status: Option<(egui::Color32, String)>,
}

impl ExportDialog {
    pub fn open(&mut self, session: &Session) {
        if self.open {
            return;
        }
        self.open = true;
        self.status = None;
        self.options.rate = session.audio.rate();
        self.path = session
            .project_path()
            .map(|p| p.with_extension("wav"))
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }

    pub fn show(&mut self, ctx: &egui::Context, session: &Session) {
        if !self.open {
            return;
        }
        if let Some(job) = &mut self.job {
            ctx.request_repaint_after(Duration::from_millis(33));
            if let Some(result) = job.poll() {
                self.status = Some(if job.progress.cancelled() {
                    (WARNING, "Export cancelled.".into())
                } else {
                    match result {
                        Ok(done) => {
                            let text = format!(
                                "Exported {} frames at {} Hz to {}",
                                done.frames, done.rate, self.path
                            );
                            if done.warnings.is_empty() {
                                (SUCCESS, text)
                            } else {
                                (WARNING, format!("{text}\n{}", done.warnings))
                            }
                        }
                        Err(error) => (DANGER, format!("Export failed: {error}")),
                    }
                });
                self.job = None;
            }
        }
        egui::Modal::new(egui::Id::unique("export-wav")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.heading("Export WAV");
            ui.weak("Stereo master · From the start to the last clip · Includes unsaved edits");
            ui.weak("MIDI clips need their current backing WAV to export.");
            ui.separator();
            ui.add_enabled_ui(self.job.is_none(), |ui| self.controls(ui));
            ui.separator();
            if let Some(job) = &self.job {
                let percent = job.percent();
                let label = match (job.progress.cancelled(), percent) {
                    (true, _) => "Cancelling…".into(),
                    (_, 0) => "Preparing export…".into(),
                    (_, 100) => "Finishing…".into(),
                    _ => format!("Rendering · {percent}%"),
                };
                ui.add(egui::ProgressBar::new(f32::from(percent) / 100.).text(label));
                if ui
                    .add_enabled(percent < 100, egui::Button::new("Cancel export"))
                    .clicked()
                {
                    job.cancel();
                }
            } else {
                if let Some((color, text)) = &self.status {
                    egui::ScrollArea::vertical()
                        .max_height(120.)
                        .show(ui, |ui| {
                            ui.colored_label(*color, text);
                        });
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.path.is_empty(), egui::Button::new("Start export"))
                        .clicked()
                    {
                        self.status = None;
                        match session.export_wav(&self.path, self.options) {
                            Ok(job) => self.job = Some(job),
                            Err(error) => self.status = Some((DANGER, error)),
                        }
                        ctx.request_repaint();
                    }
                    if ui.button("Close").clicked() {
                        self.open = false;
                    }
                });
            }
        });
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let label = ui.label("Destination");
            ui.add(
                egui::TextEdit::singleline(&mut self.path)
                    .hint_text("New WAV file")
                    .desired_width(280.),
            )
            .labelled_by(label.id);
            if ui.button("Browse…").clicked()
                && let Some(mut path) = rfd::FileDialog::new()
                    .add_filter("WAV audio", &["wav"])
                    .set_file_name(
                        PathBuf::from(&self.path)
                            .file_name()
                            .and_then(|p| p.to_str())
                            .unwrap_or("Mix.wav"),
                    )
                    .save_file()
            {
                if path.extension().is_none() {
                    path.set_extension("wav");
                }
                self.path = path.to_string_lossy().into_owned();
            }
        });
        ui.weak("Choose a new file. Existing files are never replaced.");
        ui.horizontal(|ui| {
            ui.label("Sample rate");
            for rate in [44_100, 48_000, 88_200, 96_000, 192_000] {
                ui.selectable_value(&mut self.options.rate, rate, format!("{rate} Hz"));
            }
        });
        ui.horizontal(|ui| {
            ui.label("Block size");
            for block in [64, 128, 256, 512, 1024, 2048, 4096] {
                ui.selectable_value(&mut self.options.block, block, block.to_string());
            }
            ui.weak("frames");
        });
        ui.horizontal(|ui| {
            ui.label("Format");
            ui.radio_value(&mut self.options.pcm24, false, "Float32");
            ui.radio_value(&mut self.options.pcm24, true, "PCM24 · TPDF dither");
        });
    }
}
