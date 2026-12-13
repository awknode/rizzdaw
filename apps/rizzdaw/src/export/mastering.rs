//! A modal, snapshot-based mastering desk. Rendering, measurement, excerpt
//! preparation and delivery are serialized; none runs in the live graph.
mod audio;
mod plots;
#[cfg(test)]
mod tests;

use super::WavOptions;
use crate::{
    Session,
    capture::comparison::{self, Pair, Player},
};
use audio::{Mode, Take, Target};
use egui::{Color32, Ui};
use rizz_ui::UiModel;
use rizz_ui::theme::{
    DANGER, SUCCESS, WARNING,
    signal::{self, AQUA, LILAC},
};
use rizzdaw_cli::{Progress, Staging};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

enum Update {
    Preview(Take, String),
    Reference(Take, String),
    Listen(Pair),
    Saved(String),
}

#[derive(Default)]
struct Cancel {
    render: Progress,
    stop: AtomicBool,
}

struct Job {
    cancel: Arc<Cancel>,
    handle: thread::JoinHandle<Result<Update, String>>,
    label: &'static str,
}

impl Job {
    fn cancel(&self) {
        self.cancel.render.cancel();
        self.cancel.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Workspace {
    job: Option<Job>,
    notice: Option<(Color32, String)>,
    master: Option<Arc<Take>>,
    warnings: String,
    reference: Option<Arc<Take>>,
    name: String,
    use_b: bool,
    unmatched: bool,
    player: Option<Player>,
    start: f64,
    cursor: f64,
    target: Target,
    plots: plots::Plots,
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.player = None;
        if let Some(job) = self.job.take() {
            job.cancel();
            let _ = job.handle.join();
        }
    }
}

impl Workspace {
    fn run(
        &mut self,
        label: &'static str,
        task: impl FnOnce(&Cancel) -> Result<Update, String> + Send + 'static,
    ) {
        self.notice = None;
        self.player = None;
        let cancel = Arc::<Cancel>::default();
        let token = cancel.clone();
        match thread::Builder::new()
            .name("rizz-master".into())
            .spawn(move || task(&token))
        {
            Ok(handle) => {
                self.job = Some(Job {
                    handle,
                    cancel,
                    label,
                })
            }
            Err(e) => self.notice = Some((DANGER, e.to_string())),
        }
    }

    fn render(&mut self, session: &Session, mut options: WavOptions) {
        options.pcm24 = false;
        let render = match session.prepare_render(options) {
            Ok(render) => render,
            Err(e) => {
                self.notice = Some((DANGER, e));
                return;
            }
        };
        let local = session.paths.local.clone();
        self.master = None;
        self.warnings.clear();
        self.use_b = false;
        self.run("Rendering preview", move |cancel| {
            std::fs::create_dir_all(&local).map_err(|e| e.to_string())?;
            let dir = Staging::new(&local).map_err(|e| e.to_string())?;
            let wav = dir.path().join("preview.wav");
            let rendered = render(wav.clone(), &cancel.render)?;
            Ok(Update::Preview(
                Take::read(&wav, &cancel.stop)?,
                rendered.warnings,
            ))
        });
    }

    fn load(&mut self, path: PathBuf) {
        self.run("Measuring reference", move |cancel| {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            Ok(Update::Reference(Take::read(&path, &cancel.stop)?, name))
        });
    }

    fn poll(&mut self, ui: &Ui, audible: bool) {
        if self.job.as_ref().is_some_and(|j| j.handle.is_finished())
            && let Some(job) = self.job.take()
        {
            let result = job
                .handle
                .join()
                .unwrap_or_else(|_| Err("Mastering worker stopped".into()));
            if job.cancel.stop.load(Ordering::Relaxed) {
                self.notice = Some((WARNING, "Cancelled".into()));
            } else {
                match result {
                    Ok(Update::Preview(a, warnings)) => {
                        self.warnings = warnings;
                        self.cursor = a.levels.duration_seconds.min(3.);
                        self.master = Some(Arc::new(a));
                    }
                    Ok(Update::Reference(b, name)) => {
                        self.reference = Some(Arc::new(b));
                        self.name = name;
                    }
                    Ok(Update::Listen(pair)) if audible => match Player::start(pair, self.use_b) {
                        Ok(p) => self.player = Some(p),
                        Err(e) => self.notice = Some((DANGER, e)),
                    },
                    Ok(Update::Listen(_)) => (),
                    Ok(Update::Saved(message)) => self.notice = Some((SUCCESS, message)),
                    Err(e) => self.notice = Some((DANGER, e)),
                }
            }
            ui.ctx().request_discard("mastering update");
        }
        if !audible {
            self.player = None;
        }
        if let Some(player) = &mut self.player {
            match player.poll(self.use_b) {
                Ok(Some(seconds)) => self.cursor = self.start + seconds,
                Ok(None) => self.player = None,
                Err(e) => {
                    self.player = None;
                    self.notice = Some((DANGER, e));
                }
            }
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        session: &Session,
        path: &mut String,
        options: &mut WavOptions,
    ) -> bool {
        let rect = ui.ctx().content_rect();
        ui.set_width((rect.width() - 60.).clamp(310., 830.));
        ui.spacing_mut().item_spacing.y = 5.;
        let audible = !session.audio.null && !session.engine().playing;
        self.poll(ui, audible);
        let busy = self.job.is_some();
        let mut back = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(signal::title("Mastering"));
            signal::tag(ui, "OFFLINE", AQUA);
            ui.label(signal::value(format!(
                "{} Hz · {} frames",
                options.rate, options.block
            )));
            back = ui
                .add_enabled(!busy, egui::Button::new("Back to export"))
                .on_hover_text(
                    "Discard preview and reference. Direct export uses no normalization.",
                )
                .clicked();
        });
        ui.separator();
        // The modal remembers its compact empty-state height. Reserve enough
        // room for a full take before the scroll area chooses its viewport.
        let height = (rect.height() - 118.).clamp(140., 670.);
        egui::ScrollArea::vertical()
            .max_height(height)
            .min_scrolled_height(height)
            .show(ui, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.add(signal::primary("Render preview", AQUA)).clicked() { self.render(session, *options); }
                    if ui.button("Load reference…").clicked() && let Some(file) = rfd::FileDialog::new().add_filter("WAV audio", &["wav"]).pick_file() {
                        self.load(file);
                    }
                    if self.reference.is_some() {
                        if ui.button("Remove B").clicked() {
                            self.player = None;
                            self.reference = None;
                            self.use_b = false;
                        }
                        signal::summary(ui, &self.name);
                    } else {
                        ui.label(signal::hint("A · Stereo mix    B · Reference WAV"));
                    }
                });
                if !self.warnings.is_empty() { ui.colored_label(WARNING, &self.warnings); }
                if let Some(a) = self.master.clone() {
                    self.compare(ui, &a, audible, session.audio.null);
                    ui.separator();
                    self.delivery(ui, &a, path, options);
                } else {
                    signal::inset().show(ui, |ui| {
                        ui.label(signal::field("Check the mix before writing a file"));
                        ui.label(signal::hint("Render from the start through the last clip, including unsaved edits. Inspect loudness, true peak, spectrum and stereo image. Compare at matched volume, then export this take."));
                        ui.label(signal::hint("Set rate and block size in Export. Back discards this private preview."));
                    });
                }
            });
            if let Some((color, message)) = &self.notice { ui.colored_label(*color, message); }
        });
        if let Some(job) = &self.job {
            ui.horizontal_wrapped(|ui| {
                let percent = job.cancel.render.percent();
                ui.label(signal::field(if job.cancel.stop.load(Ordering::Relaxed) {
                    "Cancelling…".into()
                } else if percent == 100 {
                    "Measuring preview…".into()
                } else if percent > 0 {
                    format!("Rendering · {percent}%")
                } else {
                    format!("{}…", job.label)
                }));
                if job.label != "Writing master" && ui.button("Cancel").clicked() {
                    job.cancel();
                }
            });
        }
        if self.job.is_some() || self.player.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        back
    }

    fn compare(&mut self, ui: &mut Ui, a: &Arc<Take>, audible: bool, null: bool) {
        let b = self.reference.clone();
        let duration = b.as_ref().map_or(a.levels.duration_seconds, |b| {
            a.levels.duration_seconds.min(b.levels.duration_seconds)
        });
        self.cursor = self.cursor.min(duration);
        let gain = self.target.gain(a).unwrap_or(0.);
        let matched = a.levels.integrated_lufs.is_some()
            && b.as_ref()
                .is_some_and(|b| b.levels.integrated_lufs.is_some());
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.use_b, false, "A · Master");
            ui.add_enabled_ui(b.is_some(), |ui| {
                ui.selectable_value(&mut self.use_b, true, "B · Reference");
            });
            let mut enabled = matched && !self.unmatched;
            if ui
                .add_enabled(
                    matched && self.player.is_none(),
                    egui::Checkbox::new(&mut enabled, "Match loudness"),
                )
                .changed()
            {
                self.unmatched = !enabled;
            }
            if b.is_some() && !matched {
                ui.colored_label(WARNING, "Match needs two LUFS readings");
            }
            if !audible {
                ui.label(signal::hint(if null {
                    "Null audio · visual only"
                } else {
                    "Stop transport to listen"
                }));
            }
        });
        let trims = monitor(a, b.as_deref(), gain, !self.unmatched);
        ui.horizontal_wrapped(|ui| {
            if self.player.is_some() {
                if ui.button("Stop preview").clicked() {
                    self.player = None;
                }
            } else if ui
                .add_enabled(audible, egui::Button::new("Play 15 s"))
                .clicked()
            {
                let (a, b) = (a.clone(), b.clone());
                let start = if self.cursor >= duration - 0.01 {
                    0.
                } else {
                    self.cursor
                };
                self.start = start;
                self.run("Preparing audio", move |c| {
                    let rate = comparison::output_rate()?;
                    let length = (duration - start).min(15.);
                    let extract =
                        |source: &Take, trim| excerpt(source, start, length, trim, rate, &c.stop);
                    Ok(Update::Listen(Pair {
                        rate,
                        a: extract(&a, trims[0])?,
                        b: b.map(|b| extract(&b, trims[1]))
                            .transpose()?
                            .unwrap_or_default(),
                    }))
                });
            }
            if ui
                .add(
                    egui::Slider::new(&mut self.cursor, 0.0..=duration)
                        .text("Position")
                        .suffix(" s")
                        .fixed_decimals(2),
                )
                .changed()
            {
                self.player = None;
            }
            ui.label(signal::hint(if b.is_some() {
                format!("Monitor · A {:+.1} / B {:+.1} dB", trims[0], trims[1])
            } else {
                format!("Monitor · A {:+.1} dB", trims[0])
            }));
        });
        let selected = if self.use_b {
            b.as_ref().unwrap_or(a)
        } else {
            a
        };
        self.plots.show(ui, selected, self.cursor, self.use_b);
    }

    fn delivery(
        &mut self,
        ui: &mut Ui,
        a: &Arc<Take>,
        path: &mut String,
        options: &mut WavOptions,
    ) {
        ui.add_enabled_ui(self.player.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                signal::section(ui, "NORMALIZE A", LILAC);
                ui.selectable_value(&mut self.target.mode, Mode::Off, "Off");
                ui.selectable_value(&mut self.target.mode, Mode::Loudness, "Loudness");
                ui.selectable_value(&mut self.target.mode, Mode::Peak, "True peak");
                if self.target.mode == Mode::Loudness {
                    ui.add(
                        egui::DragValue::new(&mut self.target.lufs)
                            .speed(0.1)
                            .range(-36.0..=-5.)
                            .suffix(" LUFS"),
                    );
                }
                if self.target.mode != Mode::Off {
                    ui.add(
                        egui::DragValue::new(&mut self.target.ceiling)
                            .speed(0.1)
                            .range(-12.0..=-0.1)
                            .suffix(" dBTP"),
                    );
                }
            });
        });
        let gain = self.target.gain(a);
        match gain {
            Ok(db) => {
                let value = |v: Option<f64>| v.map_or("—".into(), |v| format!("{:.1}", v + db));
                let limited = self.target.mode == Mode::Loudness
                    && a.levels
                        .integrated_lufs
                        .is_some_and(|v| v + db < self.target.lufs - 0.01);
                ui.horizontal_wrapped(|ui| {
                    ui.label(signal::value(format!(
                        "{db:+.1} dB · estimated {} LUFS / {} dBTP",
                        value(a.levels.integrated_lufs),
                        value(a.peak)
                    )));
                    if limited {
                        ui.colored_label(WARNING, "Peak ceiling takes priority");
                    }
                    if a.peak.is_some_and(|p| p + db >= 0.) {
                        ui.colored_label(WARNING, "Clipping risk");
                    }
                });
            }
            Err(msg) => {
                ui.colored_label(WARNING, msg);
            }
        }
        super::destination(ui, path);
        super::format_controls(ui, &mut options.pcm24);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    gain.is_ok() && !path.is_empty(),
                    signal::primary("Export master", LILAC),
                )
                .clicked()
                && let Ok(db) = gain
            {
                let (source, path, pcm) = (a.clone(), path.clone(), options.pcm24);
                self.run("Writing master", move |c| {
                    let report = audio::publish(path.as_ref(), &source, db, pcm, &c.stop)?;
                    let loudness = report
                        .integrated_lufs
                        .map_or("—".into(), |v| format!("{v:.1}"));
                    Ok(Update::Saved(format!(
                        "Exported · {loudness} LUFS · {} samples at limit · {path}",
                        report.clipped_samples
                    )))
                });
            }
            ui.label(signal::hint(
                "Writes A with the gain above. Monitor trims are listening only.",
            ));
        });
    }
}

// Match down to the quieter integrated level; share any additional attenuation
// required to keep both monitors at or below -1 dBTP.
fn monitor(a: &Take, b: Option<&Take>, gain: f64, matched: bool) -> [f64; 2] {
    let mut trims = [gain, 0.];
    if matched
        && let (Some(x), Some(y)) = (
            a.levels.integrated_lufs,
            b.and_then(|b| b.levels.integrated_lufs),
        )
    {
        let target = (x + gain).min(y);
        trims = [target - x, target - y];
    }
    let excess = [a.peak, b.and_then(|b| b.peak)]
        .into_iter()
        .zip(trims)
        .filter_map(|(p, t)| p.map(|p| p + t + 1.))
        .fold(0., f64::max);
    trims.map(|t| t - excess)
}

fn excerpt(
    take: &Take,
    start: f64,
    length: f64,
    db: f64,
    to: u32,
    stop: &AtomicBool,
) -> Result<Vec<[f32; 2]>, String> {
    let from = take.levels.sample_rate;
    let index = (start * f64::from(from)) as usize;
    let frames = (length * f64::from(from)).ceil() as usize;
    let gain = 10_f64.powf(db / 20.);
    let scaled = |s| (f64::from(s) * gain) as f32;
    let data = take.samples.iter().skip(index).take(frames);
    if from == to {
        return Ok(data.map(|s| s.map(scaled)).collect());
    }
    let (left, right) = data.map(|&[l, r]| (scaled(l), scaled(r))).unzip();
    let channels = rizz_media::resample_planar_with_progress(&[left, right], from, to, &mut |_| {
        !stop.load(Ordering::Relaxed)
    })
    .map_err(|e| e.to_string())?;
    Ok(channels[0]
        .iter()
        .zip(&channels[1])
        .map(|(&l, &r)| [l, r])
        .collect())
}
