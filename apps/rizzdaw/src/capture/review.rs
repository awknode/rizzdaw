//! Session review and opt-in recovery. Eviction never touches WAVs or clips.
mod recovery;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use egui::{Button, ComboBox, TextEdit, Ui};
use rizz_ui::theme::{self, signal};

use super::{Audition, Frame, Saved, Take, TakeStatus, device, preview};

const LIMIT: usize = 64;
const SECONDS: u32 = 10;

struct Entry {
    saved: Saved,
    number: u64,
    label: String,
}

impl Entry {
    fn status(&self) -> &'static str {
        if self.saved.part.capture_ns.is_some() {
            return "Check timing";
        }
        if !self.saved.part.silence.is_empty() {
            return "Input loss";
        }
        match self.saved.status {
            TakeStatus::Saved => "Saved",
            TakeStatus::Short => "Short",
            TakeStatus::Partial => "Partial",
        }
    }

    fn duration(&self) -> String {
        let rate = u64::from(self.saved.spec.sample_rate);
        super::panel::clock((u64::from(self.saved.frames) * 1000 + rate / 2) / rate)
    }

    fn title(&self) -> String {
        format!(
            "#{}  {}  ·  {}  ·  {}",
            self.number,
            self.status(),
            self.duration(),
            self.label
        )
    }
}

type Prepared = Result<(Vec<Frame>, u32), String>;

#[derive(Default)]
pub(super) struct Review {
    browser: recovery::Browser,
    entries: VecDeque<Entry>,
    number: u64,
    selected: usize,
    player: Audition,
    loading: Option<JoinHandle<Prepared>>,
    cancelled: bool,
    visible: bool,
}

impl Review {
    pub fn recovering(&self) -> bool {
        self.browser.open
    }

    pub fn remember(&mut self, files: Vec<Saved>, delivered: Option<&PathBuf>) {
        for saved in files {
            self.number += 1;
            if self.entries.len() == LIMIT {
                self.entries.pop_back();
            }
            let label = if saved.passes > 1 {
                format!("Pass {} of {}", saved.pass, saved.passes)
            } else {
                "Take".into()
            };
            self.entries.push_front(Entry {
                saved,
                number: self.number,
                label,
            });
        }
        self.selected = self
            .entries
            .iter()
            .position(|e| Some(&e.saved.path) == delivered)
            .unwrap_or(0);
    }

    pub fn stop(&mut self) {
        self.cancelled = true;
        self.player.stop();
    }

    // Studio polls once before drawing each frame, including when hidden.
    // Don't let a late load start a preview after leaving the Record panel.
    pub fn poll(&mut self, notice: &mut String) {
        if let Some(saved) = self.browser.poll() {
            *notice = format!("Recovered copy ready for review · {}", saved.path.display());
            self.remember(vec![saved], None);
            self.entries[0].label = "Recovered copy".into();
        }
        if !std::mem::take(&mut self.visible) {
            self.stop();
        }
        self.player.poll();
        if self.loading.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(job) = self.loading.take()
        {
            let loaded = job
                .join()
                .unwrap_or_else(|_| Err("Preview worker failed".into()));
            if !self.cancelled
                && let Err(error) =
                    loaded.and_then(|(frames, rate)| self.player.play(frames, rate, false))
            {
                *notice = format!("Cannot preview take: {error}");
            }
        }
    }

    fn load(&mut self) -> Result<(), String> {
        if self.loading.is_some() {
            return Err("Already loading a take".into());
        }
        let saved = self.entries[self.selected].saved.clone();
        self.cancelled = false;
        self.loading = Some(
            std::thread::Builder::new()
                .name("take-preview".into())
                .spawn(move || {
                    let frames = read(&saved)?;
                    let rate = device::output()?.1.sample_rate();
                    Ok((
                        preview::convert(frames, saved.spec.sample_rate, rate)?,
                        rate,
                    ))
                })
                .map_err(|e| e.to_string())?,
        );
        Ok(())
    }

    fn deliver(&mut self) -> Take {
        self.stop();
        let s = &self
            .entries
            .get(self.selected)
            .ok_or("Select a take")?
            .saved;
        Ok((s.path.clone(), s.ticks))
    }

    pub fn ui(&mut self, ui: &mut Ui, notice: &mut String, folder: &Path, at: i64) -> Option<Take> {
        let delivery = if self.recovering() {
            None
        } else {
            self.session(ui, notice)
        };
        self.browser.ui(ui, folder, at);
        if self.recovering() {
            self.stop();
        }
        delivery
    }

    fn session(&mut self, ui: &mut Ui, notice: &mut String) -> Option<Take> {
        let current = self.selected;
        let takes = ui
            .horizontal_wrapped(|ui| {
                let title = signal::section(ui, "SESSION TAKES", signal::LILAC).on_hover_text(
                    "Last 64 takes for this project session. Labels stay here; WAVs stay on disk.",
                );
                ui.label(
                    signal::value(format!("{} / {LIMIT}", self.entries.len()))
                        .color(theme::TEXT_DIM),
                );
                if let Some(entry) = self.entries.get(current) {
                    ui.label(signal::value(entry.duration()));
                    let color = match entry.saved.status {
                        TakeStatus::Saved if entry.status() == "Saved" => theme::SUCCESS,
                        _ => theme::WARNING,
                    };
                    signal::tag(ui, entry.status(), color);
                }
                title
            })
            .inner;
        let Some(selected) = self.entries.get(current) else {
            ui.label(signal::title("No takes yet"));
            ui.label(signal::hint(
                "Record a take to label it and preview the first 10 seconds.",
            ));
            ui.label(signal::hint(
                "If recording is interrupted, check here for a partial WAV before recording again.",
            ));
            return None;
        };
        self.visible = true;
        ComboBox::from_id_salt("session-takes")
            .selected_text(signal::field(format!(
                "#{}  ·  {}",
                selected.number, selected.label
            )))
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                for (index, entry) in self.entries.iter().enumerate() {
                    ui.selectable_value(&mut self.selected, index, entry.title());
                }
            })
            .response
            .labelled_by(takes.id);
        if current != self.selected {
            self.stop();
        }
        let entry = &mut self.entries[self.selected];
        ui.horizontal(|ui| {
            let label = ui.label(signal::field("Session label"));
            ui.add(
                TextEdit::singleline(&mut entry.label)
                    .char_limit(40)
                    .id_salt(entry.number)
                    .desired_width(ui.available_width() - 12.),
            )
            .labelled_by(label.id);
        });
        let playing = self.player.position().is_some();
        if self.loading.is_some() || playing {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
        let delivery = ui
            .horizontal_wrapped(|ui| {
                if playing || (self.loading.is_some() && !self.cancelled) {
                    if ui
                        .button(if playing {
                            "Stop preview"
                        } else {
                            "Cancel preview"
                        })
                        .clicked()
                    {
                        self.stop();
                    }
                } else if ui
                    .add_enabled(
                        self.loading.is_none(),
                        Button::new(signal::field("Preview · first 10 s").color(signal::AQUA)),
                    )
                    .clicked()
                    && let Err(e) = self.load()
                {
                    *notice = e;
                }
                ui.add(signal::primary("Add as new track", signal::LILAC))
                    .on_hover_text("Import at the position shown below")
                    .clicked()
                    .then(|| self.deliver())
            })
            .inner;
        // Keep the actions above the scroll fold in a shallow drawer.
        let saved = &self.entries[self.selected].saved;
        let layout = if saved.spec.channels == 1 {
            "Mono"
        } else {
            "Stereo"
        };
        ui.label(
            signal::value(format!(
                "{}  ·  {layout}  ·  {} Hz",
                super::position(saved.ticks),
                saved.spec.sample_rate
            ))
            .color(theme::TEXT_DIM),
        )
        .on_hover_text(saved.path.display().to_string());
        if saved.part.capture_ns.is_some() || saved.part.offset != 0 {
            ui.colored_label(
                theme::WARNING,
                format!("Segment at +{} frames · verify timing", saved.part.offset),
            );
        }
        for &(start, frames) in &saved.part.silence {
            ui.colored_label(
                theme::WARNING,
                format!("Silence at WAV frame {start} · {frames} missing"),
            );
        }
        delivery
    }
}

fn read(saved: &Saved) -> Result<Vec<Frame>, String> {
    let mut wav = hound::WavReader::open(&saved.path).map_err(|e| e.to_string())?;
    if wav.spec() != saved.spec || wav.duration() != saved.frames {
        return Err("Take format or length has changed".into());
    }
    let count = saved.frames.min(saved.spec.sample_rate * SECONDS);
    let mut samples = wav.samples::<f32>();
    let mut next = || {
        samples
            .next()
            .ok_or("Truncated take")?
            .map_err(|e| e.to_string())
    };
    let mut frames = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let l = next()?;
        let r = if saved.spec.channels == 1 { l } else { next()? };
        frames.push([l, r]);
    }
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::{Batch, Recorder};

    #[test]
    fn stopping_before_first_pass_requires_explicit_review() {
        let mut take = saved(PathBuf::from("early.wav"));
        take.status = TakeStatus::Short;
        take.passes = 2;
        let mut batch = super::super::Batch {
            files: vec![take],
            fault: None,
        };
        assert!(batch.delivery().unwrap_err().contains("Session takes"));
        batch.files[0].passes = 1;
        assert!(batch.delivery().is_ok());
    }

    fn saved(path: PathBuf) -> Saved {
        Saved {
            path,
            ticks: 3840,
            frames: 80001,
            pass: 1,
            passes: 1,
            status: TakeStatus::Saved,
            part: Default::default(),
            spec: hound::WavSpec {
                channels: 1,
                sample_rate: 8000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        }
    }

    #[test]
    fn partial_is_selected_for_review_not_imported() {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let mut partial = saved(dir.path().join("Interrupted.wav"));
        partial.frames = 2;
        partial.status = TakeStatus::Partial;
        let mut writer = hound::WavWriter::create(&partial.path, partial.spec).unwrap();
        writer.write_sample(0.5_f32).unwrap();
        writer.write_sample(-0.5_f32).unwrap();
        writer.finalize().unwrap();
        let mut recorder = Recorder::default();
        recorder.finish(Ok(Batch {
            files: vec![saved(dir.path().join("First.wav")), partial.clone()],
            fault: Some("Input stream interrupted".into()),
        }));
        assert!(recorder.take_finished().unwrap().is_err());
        let review = &mut recorder.review;
        let selected = &mut review.entries[review.selected];
        selected.label = "Verse".into();
        assert!(selected.title().contains("Partial"));
        assert!(selected.title().contains("Verse"));
        assert_eq!(read(&selected.saved).unwrap(), [[0.5; 2], [-0.5; 2]]);
        assert_eq!(review.deliver().unwrap(), (partial.path, 3840));
    }

    #[test]
    fn review_keeps_wavs_after_rename_delivery_and_eviction() {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let source = saved(dir.path().join("Original.wav"));
        let mut writer = hound::WavWriter::create(&source.path, source.spec).unwrap();
        for _ in 0..80001 {
            writer.write_sample(0.25_f32).unwrap();
        }
        writer.finalize().unwrap();
        let original = std::fs::read(&source.path).unwrap();
        let mut short = saved(dir.path().join("Early.wav"));
        short.status = TakeStatus::Short;
        let mut recorder = Recorder::default();
        recorder.finish(Ok(Batch {
            files: vec![source.clone(), short.clone()],
            fault: None,
        }));
        assert_eq!(
            recorder.take_finished().unwrap().unwrap(),
            (source.path.clone(), 3840)
        );
        assert!(recorder.take_finished().is_none());
        let review = &mut recorder.review;
        assert_eq!(review.selected, 1);
        review.entries[1].label = "Lead / chorus".into();
        let frames = read(&review.entries[1].saved).unwrap();
        assert_eq!(frames.len(), 80000);
        assert!(frames.iter().all(|&f| f == [0.25; 2]));
        review.selected = 0;
        assert_eq!(review.deliver().unwrap(), (short.path.clone(), 3840));
        review.selected = 1;
        assert_eq!(review.deliver().unwrap(), (source.path.clone(), 3840));
        for i in 0..64 {
            review.remember(vec![saved(dir.path().join(i.to_string()))], None);
        }
        assert_eq!(review.entries.len(), 64);
        drop(recorder);
        assert_eq!(std::fs::read(&source.path).unwrap(), original);
    }
}
