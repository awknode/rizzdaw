//! T-35: snapshot on the UI thread, serialize and supervise on a worker,
//! then render in a separate process with a fresh, main-thread CLAP host.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rizz_engine::analysis::{Analysis, analyze};
use rizz_ui::theme::signal::{self, AQUA, LILAC};
use rizz_ui::theme::{DANGER, SUCCESS, WARNING};
use rizzdaw_cli::{Progress, RenderArgs, Rendered, Staging};

use crate::Session;

mod mastering;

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
        let render = self.prepare_render(options)?;
        let progress = Arc::new(Progress::default());
        let monitor = progress.clone();
        let skip_check = Arc::new(AtomicBool::new(false));
        let skip = skip_check.clone();
        let worker = thread::Builder::new()
            .name("rizz-export".into())
            .spawn(move || {
                let rendered = render(output.clone(), &monitor)?;
                let check = check_levels(&output, &skip);
                Ok(Completed { rendered, check })
            })
            .map_err(|e| e.to_string())?;
        Ok(WavExport {
            progress,
            skip_check,
            worker: Some(worker),
        })
    }

    // Preview and direct export use the same snapshot, authorization and child process.
    fn prepare_render(
        &self,
        options: WavOptions,
    ) -> Result<impl FnOnce(PathBuf, &Progress) -> Result<Rendered, String> + use<>, String> {
        self.render_snapshot(options, self.export_snapshot()?)
    }

    pub(crate) fn render_snapshot(
        &self,
        options: WavOptions,
        snapshot: crate::project::Snapshot,
    ) -> Result<impl FnOnce(PathBuf, &Progress) -> Result<Rendered, String> + Send + use<>, String>
    {
        let cli = std::path::absolute(&self.plugins.scanner).map_err(|e| e.to_string())?;
        let local = std::path::absolute(&self.paths.local).map_err(|e| e.to_string())?;
        let cache = self.host().cache().clone();
        let mut trust_instruments = false;
        for slot in crate::plugins::slots(&snapshot.doc) {
            if let rizz_core::DeviceKind::Clap {
                instance,
                plugin_id,
                ..
            } = slot.kind()
                && cache
                    .plugins()
                    .any(|d| d.is_instrument && d.id == *plugin_id)
            {
                if !self.host().is_instrument(*instance)
                    || !self.host().instrument_authorized(*instance, plugin_id)
                {
                    return Err(format!(
                        "Enable trusted instrument {plugin_id} before exporting"
                    ));
                }
                trust_instruments = true;
            }
        }
        Ok(move |output, monitor: &Progress| {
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
                trust_instruments,
            };
            args.render(&cli, monitor).map_err(|e| e.message)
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
    status: Option<Outcome>,
    mastering: Option<mastering::Workspace>,
}

enum Outcome {
    Message(egui::Color32, String),
    Published { path: String, done: Completed },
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
            if let Some(result) = job.poll_checked() {
                self.status = Some(if job.progress.cancelled() {
                    Outcome::Message(WARNING, "Export cancelled.".into())
                } else {
                    match result {
                        Ok(done) => Outcome::Published {
                            path: self.path.clone(),
                            done,
                        },
                        Err(error) => Outcome::Message(DANGER, format!("Export failed: {error}")),
                    }
                });
                self.job = None;
                // Recenter the taller modal before exposing clickable buttons.
                ctx.request_discard("export summary layout");
            }
        }
        egui::Modal::new(egui::Id::unique("export-wav")).show(ctx, |ui| {
            if let Some(workspace) = &mut self.mastering {
                if workspace.show(ui, session, &mut self.path, &mut self.options) {
                    self.mastering = None;
                    ctx.request_discard("return to direct export");
                }
                return;
            }
            ui.set_width((ctx.content_rect().width() - 48.).clamp(300., 536.));
            ui.spacing_mut().item_spacing.y = 5.;
            ui.horizontal(|ui| {
                ui.label(signal::title("Export WAV"));
                signal::tag(ui, "STEREO MASTER", AQUA);
                if let Some(name) = session.project_path().and_then(Path::file_stem) {
                    signal::summary(ui, &name.to_string_lossy());
                }
            });
            ui.label(signal::field("Start to last clip · Includes unsaved edits"));
            ui.label(signal::hint(
                "MIDI clips need their current backing WAV to export.",
            ));
            ui.separator();
            ui.add_enabled_ui(self.job.is_none(), |ui| {
                self.controls(ui, session.audio.rate())
            });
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
                if let Some(outcome) = &self.status {
                    let used = ui.min_rect().height();
                    egui::ScrollArea::vertical()
                        .min_scrolled_height(64.)
                        .max_height((ctx.content_rect().height() - used - 108.).clamp(64., 260.))
                        .show(ui, |ui| outcome.show(ui));
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.path.is_empty(),
                            signal::primary("Start export", LILAC),
                        )
                        .clicked()
                    {
                        self.status = None;
                        match session.export_wav(&self.path, self.options) {
                            Ok(job) => self.job = Some(job),
                            Err(error) => self.status = Some(Outcome::Message(DANGER, error)),
                        }
                        ctx.request_repaint();
                    }
                    if ui
                        .button("Mastering…")
                        .on_hover_text(
                            "Render a private preview, compare a reference and normalize",
                        )
                        .clicked()
                    {
                        self.status = None;
                        self.mastering = Some(mastering::Workspace::default());
                        ctx.request_discard("open mastering");
                    }
                    if ui.button("Close").clicked() {
                        self.open = false;
                    }
                });
            }
        });
    }

    fn controls(&mut self, ui: &mut egui::Ui, engine_rate: u32) {
        destination(ui, &mut self.path);
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            signal::section(ui, "RENDER SETTINGS", LILAC);
            ui.selectable_value(
                &mut self.options.rate,
                engine_rate,
                format!("Match engine · {engine_rate} Hz"),
            );
        });
        setting(ui, "Sample rate", |ui| {
            for rate in [44_100, 48_000, 88_200, 96_000, 192_000] {
                ui.selectable_value(
                    &mut self.options.rate,
                    rate,
                    signal::value(format!("{rate} Hz")),
                );
            }
        });
        setting(ui, "Block size", |ui| {
            for block in [64, 128, 256, 512, 1024, 2048, 4096] {
                ui.selectable_value(
                    &mut self.options.block,
                    block,
                    signal::value(block.to_string()),
                );
            }
            ui.label(signal::hint("frames"));
        });
        format_controls(ui, &mut self.options.pcm24);
    }
}

fn destination(ui: &mut egui::Ui, path_text: &mut String) {
    let label = ui
        .horizontal_wrapped(|ui| {
            let label = signal::section(ui, "DESTINATION", LILAC);
            ui.label(signal::hint(
                "Choose a new file. Existing files are never replaced.",
            ));
            label
        })
        .inner;
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(path_text)
                .hint_text("New WAV file")
                .desired_width(ui.available_width() - 96.),
        )
        .labelled_by(label.id);
        if ui.button("Browse…").clicked()
            && let Some(mut path) = rfd::FileDialog::new()
                .add_filter("WAV audio", &["wav"])
                .set_file_name(
                    PathBuf::from(&*path_text)
                        .file_name()
                        .and_then(|p| p.to_str())
                        .unwrap_or("Mix.wav"),
                )
                .save_file()
        {
            if path.extension().is_none() {
                path.set_extension("wav");
            }
            *path_text = path.to_string_lossy().into_owned();
        }
    });
}

fn format_controls(ui: &mut egui::Ui, pcm24: &mut bool) {
    setting(ui, "Format", |ui| {
        ui.radio_value(pcm24, false, "Float32");
        ui.radio_value(pcm24, true, "PCM24 · TPDF dither");
    });
}

fn setting(ui: &mut egui::Ui, label: &str, choices: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [88., 26.],
            egui::Label::new(signal::field(label)).halign(egui::Align::Min),
        );
        ui.spacing_mut().button_padding.x = 7.;
        ui.spacing_mut().item_spacing.x = 4.;
        ui.horizontal_wrapped(choices);
    });
}

impl Outcome {
    fn show(&self, ui: &mut egui::Ui) {
        match self {
            Self::Message(color, text) => {
                ui.colored_label(*color, text);
            }
            Self::Published { path, done } => {
                let render = &done.rendered;
                ui.horizontal_wrapped(|ui| {
                    signal::section(ui, "EXPORTED", SUCCESS);
                    ui.label(signal::value(format!(
                        "{} frames · {} Hz",
                        render.frames, render.rate
                    )));
                });
                ui.label(signal::hint(path));
                if !render.warnings.is_empty() {
                    ui.colored_label(WARNING, &render.warnings);
                }
                match &done.check {
                    Ok(report) => summary(ui, report),
                    Err(error) => {
                        ui.colored_label(WARNING, format!("Level check: {error}"));
                    }
                }
            }
        }
    }
}

fn summary(ui: &mut egui::Ui, report: &Analysis) {
    let level =
        |v: Option<f64>, unit: &str| v.map_or_else(|| "—".into(), |v| format!("{v:.1} {unit}"));
    ui.horizontal(|ui| {
        signal::section(ui, "LEVEL CHECK", AQUA);
        ui.label(signal::value(format!("{:.2} s", report.duration_seconds)));
    });
    let narrow = ui.available_width() < 420.;
    egui::Grid::new("export-check")
        .spacing([16., 3.])
        .min_row_height(18.)
        .show(ui, |ui| {
            ui.label(signal::hint("Sample peak"))
                .on_hover_text("Highest recorded sample. Peaks between samples are not measured.");
            ui.label(signal::value(level(report.sample_peak_dbfs, "dBFS")));
            if narrow {
                ui.end_row();
            }
            ui.label(signal::hint("RMS"));
            ui.label(signal::value(level(report.rms_dbfs, "dBFS")));
            ui.end_row();
            ui.label(signal::hint("Integrated"))
                .on_hover_text("Average loudness with quiet passages gated out.");
            ui.label(signal::value(level(report.integrated_lufs, "LUFS")));
            if narrow {
                ui.end_row();
            }
            ui.label(signal::hint("L/R correlation")).on_hover_text(
                "+1 means aligned. Negative values can indicate cancellation in mono.",
            );
            ui.label(signal::value(
                report
                    .stereo_correlation
                    .map_or_else(|| "—".into(), |v| format!("{v:+.2}")),
            ));
            ui.end_row();
        });
    let limit = format!("Samples at or beyond the limit: {}", report.clipped_samples);
    if report.clipped_samples > 0 {
        ui.colored_label(WARNING, limit);
    } else {
        ui.label(signal::hint(limit));
    }
    for hint in &report.advice {
        ui.label(signal::field(hint));
    }
}

#[test]
fn match_engine_keeps_format_and_block_with_results_at_720p() {
    use crate::{AppOptions, AppPaths};
    use egui_kittest::{Harness, kittest::Queryable};

    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let session = Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(dir.path())),
        ..Default::default()
    })
    .unwrap();
    let rate = session.audio.rate();
    let mut dialog = ExportDialog::default();
    dialog.open(&session);
    dialog.path = "Mix.wav".into();
    dialog.status = Some(Outcome::Published {
        path: dialog.path.clone(),
        done: Completed {
            rendered: Rendered {
                frames: 1,
                rate,
                warnings: String::new(),
            },
            check: analyze(rate, 2, None, [Ok::<_, String>(1.), Ok(-1.)].into_iter()),
        },
    });
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            move |ui, dialog: &mut ExportDialog| dialog.show(ui.ctx(), &session),
            dialog,
        );
    h.run_steps(4);
    for label in ["44100 Hz", "4096", "PCM24 · TPDF dither"] {
        h.get_by_label(label).click();
        h.run_steps(2);
    }
    assert_eq!(h.state().options.rate, 44100);
    h.get_by_label(&format!("Match engine · {rate} Hz")).click();
    h.run_steps(2);
    assert_eq!(h.state().options.rate, rate);
    assert!(h.state().options.pcm24);
    assert_eq!(h.state().options.block, 4096);
    assert!(h.get_by_label("Export WAV").rect().top() > 0.);
    let start = h.get_by_label("Start export").rect();
    assert!(start.bottom() < 720.);
    assert!(
        h.get_by_label("Samples at or beyond the limit: 2")
            .rect()
            .bottom()
            < start.top()
    );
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
