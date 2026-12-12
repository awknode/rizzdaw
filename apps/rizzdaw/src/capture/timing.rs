//! Read-only file comparison; only an explicit button press returns an offset.

use std::path::PathBuf;
use std::thread::JoinHandle;

use egui::{Button, Label, Ui};
use rizz_engine::alignment::{Alignment, align_wavs};
use rizz_ui::theme::tokens::{SUCCESS, WARNING};

use super::MAX_OFFSET_MS;

type Report = Result<Alignment, String>;

#[derive(Default)]
pub(super) struct Timing {
    pub open: bool,
    files: [Option<PathBuf>; 2],
    worker: Option<JoinHandle<Report>>,
    report: Option<Report>,
}

impl Timing {
    fn measure(&mut self) {
        let [Some(reference), Some(recorded)] = self.files.clone() else {
            return;
        };
        if self.worker.is_some() {
            return;
        }
        self.report = None;
        match std::thread::Builder::new()
            .name("take-timing".into())
            .spawn(move || align_wavs(&reference, &recorded).map_err(|e| e.to_string()))
        {
            Ok(worker) => self.worker = Some(worker),
            Err(e) => self.report = Some(Err(format!("Could not start timing check: {e}"))),
        }
    }

    fn poll(&mut self) {
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(worker) = self.worker.take()
        {
            self.report = Some(
                worker
                    .join()
                    .unwrap_or_else(|_| Err("Timing check failed.".into())),
            );
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, current: i32) -> Option<i32> {
        self.poll();
        ui.horizontal(|ui| {
            ui.strong("RECORD TIMING");
            if ui.button("Back to input").clicked() {
                self.open = false;
            }
        });
        ui.label("Compare one sharp sound with a recording of that same sound. Use a zero-offset take and keep the leading silence.");
        ui.small("Same start and sample rate · first 2 seconds · no clock sync");
        ui.add_space(4.);
        ui.add_enabled_ui(self.worker.is_none(), |ui| {
            for (file, title) in self
                .files
                .iter_mut()
                .zip(["Choose reference WAV", "Choose recorded WAV"])
            {
                ui.horizontal(|ui| {
                    if ui.button(title).clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_title(title)
                            .add_filter("WAV", &["wav"])
                            .pick_file()
                    {
                        *file = Some(path);
                        self.report = None;
                    }
                    if let Some(path) = file {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        ui.add(Label::new(name).truncate())
                            .on_hover_text(path.display().to_string());
                    }
                });
            }
            if ui
                .add_enabled(
                    self.files.iter().all(Option::is_some),
                    Button::new("Measure delay"),
                )
                .clicked()
            {
                self.measure();
            }
        });
        if self.worker.is_some() {
            ui.label("Comparing WAVs…");
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
        let result = match self.report.as_ref()? {
            Ok(result) => *result,
            Err(error) => {
                ui.colored_label(WARNING, error);
                return None;
            }
        };
        ui.separator();
        let delay = result.lag_ms();
        let timing = match result.lag_frames.cmp(&0) {
            std::cmp::Ordering::Greater => format!("{delay:.2} ms late"),
            std::cmp::Ordering::Less => format!("{:.2} ms early", -delay),
            std::cmp::Ordering::Equal => "on time".into(),
        };
        ui.colored_label(
            SUCCESS,
            format!(
                "Recording is {timing}  ·  {:.0}% match",
                result.confidence * 100.
            ),
        );
        let polarity = if result.inverted {
            " · inverted polarity"
        } else {
            ""
        };
        ui.small(format!(
            "{:+} frames at {} Hz{polarity}",
            result.lag_frames, result.sample_rate
        ));
        let offset = (result.correction_ms().round() as i32).clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS);
        ui.strong(format!(
            "Future takes: offset {current:+} ms → {offset:+} ms"
        ));
        ui.small("Existing takes stay put. Audio before project start will be trimmed.");
        if ui.button("Use correction").clicked() {
            self.open = false;
            self.report = None;
            return Some(offset);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::Recorder;
    use egui_kittest::{Harness, kittest::Queryable};
    use std::path::Path;

    #[test]
    fn worker_reads_a_pair_without_changing_the_manual_offset() {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let mut recorder = Recorder::default();
        recorder.prefs.offset_ms = 18;
        for (slot, hit) in [1300, 700].into_iter().enumerate() {
            let path = dir.path().join(format!("{slot}.wav"));
            let mut file = hound::WavWriter::create(
                &path,
                hound::WavSpec {
                    sample_rate: 48000,
                    channels: 1,
                    bits_per_sample: 32,
                    sample_format: hound::SampleFormat::Float,
                },
            )
            .unwrap();
            for i in 0..4096 {
                file.write_sample(if i == hit { 1f32 } else { 0. }).unwrap();
            }
            file.finalize().unwrap();
            recorder.timing.files[slot] = Some(path);
        }
        let timing = &mut recorder.timing;
        timing.measure();
        let id = timing.worker.as_ref().unwrap().thread().id();
        timing.measure();
        assert_eq!(timing.worker.as_ref().unwrap().thread().id(), id);
        let start = std::time::Instant::now();
        while timing.worker.is_some() {
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(std::time::Duration::from_millis(1));
            timing.poll();
        }
        assert_eq!(
            timing
                .report
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .correction_ms(),
            12.5
        );
        assert_eq!(recorder.prefs.offset_ms, 18);
    }

    #[test]
    fn correction_requires_a_click_replaces_not_adds_and_rounds_both_ways() {
        for (frames, expected) in [(600, -13), (-600, 13), (48000, -1000)] {
            let mut recorder = Recorder::default();
            recorder.devices = Some(vec![]);
            recorder.prefs.offset_ms = 7;
            recorder.timing.files = [
                Some(PathBuf::from("reference.wav")),
                Some(PathBuf::from("take.wav")),
            ];
            recorder.timing.report = Some(Ok(Alignment {
                lag_frames: frames,
                sample_rate: 48000,
                confidence: 0.85,
                inverted: true,
            }));
            let mut h = Harness::builder()
                .with_context_setup(rizz_ui::theme::install)
                .with_size(egui::vec2(920., 460.))
                .build_ui_state(
                    |ui, recorder: &mut Recorder| recorder.ui(ui, Path::new("."), 120., 0),
                    recorder,
                );
            for label in ["Check timing", "Back to input", "Check timing"] {
                h.get_by_label(label).click();
                h.run_steps(3);
                assert_eq!(h.state().prefs.offset_ms, 7);
            }
            h.get_by_label_contains(if frames < 0 { "ms early" } else { "ms late" });
            assert!(h.get_by_label("Use correction").rect().bottom() < 460.);
            h.get_by_label("Use correction").click();
            h.run_steps(3);
            assert_eq!(h.state().prefs.offset_ms, expected);
            assert!(h.state().timing.report.is_none());
            assert!(!h.state().active());
        }
    }
}
