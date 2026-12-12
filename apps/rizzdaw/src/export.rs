//! T-35: snapshot on the UI thread, serialize and supervise on a worker,
//! then render in a separate process with a fresh, main-thread CLAP host.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rizz_engine::analysis::{Analysis, analyze};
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
    skip_check: Arc<AtomicBool>,
    worker: Option<JoinHandle<Result<Completed, String>>>,
}

struct Completed {
    rendered: Rendered,
    check: Result<Analysis, String>,
}

// Inspect the published samples (including PCM quantization/dither). A failed
// or interrupted check must never turn successful publication into failure.
fn check_levels(path: &Path, skip: &AtomicBool) -> Result<Analysis, String> {
    let mut wav = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = wav.spec();
    let result = match spec.sample_format {
        hound::SampleFormat::Float => analyze(
            spec.sample_rate,
            spec.channels,
            None,
            wav.samples::<f32>()
                .take_while(|_| !skip.load(Ordering::Relaxed)),
        ),
        hound::SampleFormat::Int => analyze(
            spec.sample_rate,
            spec.channels,
            Some(spec.bits_per_sample),
            wav.samples::<i32>()
                .take_while(|_| !skip.load(Ordering::Relaxed)),
        ),
    };
    if skip.load(Ordering::Relaxed) {
        return Err("Skipped".into());
    }
    result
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
        let skip_check = Arc::new(AtomicBool::new(false));
        let skip = skip_check.clone();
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
                let args = RenderArgs {
                    project,
                    output,
                    rate: Some(options.rate),
                    block: options.block,
                    range_bars: None,
                    pcm24: options.pcm24,
                    plugin_cache: Some(plugin_cache),
                };
                let rendered = args.render(&cli, &monitor).map_err(|e| e.message)?;
                drop(dir);
                let check = check_levels(&args.output, &skip);
                Ok(Completed { rendered, check })
            })
            .map_err(|e| e.to_string())?;
        Ok(WavExport {
            progress,
            skip_check,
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
        self.poll_checked()
            .map(|result| result.map(|done| done.rendered))
    }

    fn poll_checked(&mut self) -> Option<Result<Completed, String>> {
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
            self.skip_check.store(true, Ordering::Relaxed);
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
    check: Option<Result<Analysis, String>>,
}

impl ExportDialog {
    pub fn open(&mut self, session: &Session) {
        if self.open {
            return;
        }
        self.open = true;
        self.status = None;
        self.check = None;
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
            if let Some(result) = job.poll_checked() {
                self.status = Some(if job.progress.cancelled() {
                    (WARNING, "Export cancelled.".into())
                } else {
                    match result {
                        Ok(Completed {
                            rendered: done,
                            check,
                        }) => {
                            self.check = Some(check);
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
                // Recenter the taller modal before exposing clickable buttons.
                ctx.request_discard("export summary layout");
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
                    (_, 100) => "Finishing and checking levels…".into(),
                    _ => format!("Rendering · {percent}%"),
                };
                ui.add(egui::ProgressBar::new(f32::from(percent) / 100.).text(label));
                if percent == 100 && !job.progress.cancelled() {
                    if ui.button("Skip level check").clicked() {
                        job.skip_check.store(true, Ordering::Relaxed);
                    }
                } else if ui.button("Cancel export").clicked() {
                    job.cancel();
                }
            } else {
                if let Some((color, text)) = &self.status {
                    egui::ScrollArea::vertical()
                        .min_scrolled_height(if self.check.is_some() { 210. } else { 64. })
                        .max_height(210.)
                        .auto_shrink([true, self.check.is_none()])
                        .show(ui, |ui| {
                            if let Some(check) = &self.check {
                                match check {
                                    Ok(report) => summary(ui, report),
                                    Err(error) => {
                                        ui.weak(format!("Level check: {error}"));
                                    }
                                }
                            }
                            ui.colored_label(*color, text);
                        });
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.path.is_empty(), egui::Button::new("Start export"))
                        .clicked()
                    {
                        self.status = None;
                        self.check = None;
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

fn summary(ui: &mut egui::Ui, report: &Analysis) {
    let level =
        |v: Option<f64>, unit: &str| v.map_or_else(|| "—".into(), |v| format!("{v:.1} {unit}"));
    ui.strong(format!("Export check · {:.2} s", report.duration_seconds));
    egui::Grid::new("export-check").show(ui, |ui| {
        ui.label("Sample peak")
            .on_hover_text("Highest recorded sample. Peaks between samples are not measured.");
        ui.monospace(level(report.sample_peak_dbfs, "dBFS"));
        ui.label("RMS");
        ui.monospace(level(report.rms_dbfs, "dBFS"));
        ui.end_row();
        ui.label("Integrated")
            .on_hover_text("Average loudness with quiet passages gated out.");
        ui.monospace(level(report.integrated_lufs, "LUFS"));
        ui.label("L/R correlation")
            .on_hover_text("+1 means aligned. Negative values can indicate cancellation in mono.");
        ui.monospace(
            report
                .stereo_correlation
                .map_or_else(|| "—".into(), |v| format!("{v:+.2}")),
        );
        ui.end_row();
    });
    let limit = format!("Samples at or beyond the limit: {}", report.clipped_samples);
    if report.clipped_samples > 0 {
        ui.colored_label(WARNING, limit);
    } else {
        ui.label(limit);
    }
    for hint in &report.advice {
        ui.label(hint);
    }
    ui.separator();
}

#[test]
fn exported_pcm_rails_and_mono_risk_are_visible() {
    use egui_kittest::{Harness, kittest::Queryable};

    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("check.wav");
    let spec = hound::WavSpec {
        sample_rate: 48_000,
        channels: 2,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut wav = hound::WavWriter::create(&path, spec).unwrap();
    wav.write_sample(8_388_607).unwrap();
    wav.write_sample(-8_388_608).unwrap();
    wav.finalize().unwrap();
    assert!(check_levels(&path, &AtomicBool::new(true)).is_err());
    let report = check_levels(&path, &AtomicBool::new(false)).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(460., 300.))
        .build_ui(move |ui| {
            rizz_ui::theme::install(ui.ctx());
            summary(ui, &report);
        });
    h.run_steps(3);
    h.get_by_label("Samples at or beyond the limit: 2");
    h.get_by_label("-1.00");
    h.get_by_label_contains("may cancel in mono");
}
