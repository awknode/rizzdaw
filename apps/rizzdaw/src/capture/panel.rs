use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;

use cpal::traits::{DeviceTrait, HostTrait};
use egui::{Button, DragValue, Label, RichText, Ui, vec2};
use rizz_ui::theme::tokens as color;

use super::{MAX_BARS, MAX_OFFSET_MS, MAX_PASSES, Recorder, device};

impl Recorder {
    #[cfg(test)]
    pub(crate) fn simulate_passes(&mut self, path: &Path) {
        self.devices = Some(Vec::new());
        self.prefs = super::Preferences {
            bars: 1,
            extra_passes: 1,
            ..Default::default()
        };
        let files = (1..=2)
            .map(|pass| super::Saved {
                path: path.with_file_name(format!("Take-{pass}.wav")),
                ticks: 0,
                frames: 96000,
                pass,
                passes: 2,
                status: super::TakeStatus::Saved,
                spec: hound::WavSpec {
                    channels: 1,
                    sample_rate: 48000,
                    bits_per_sample: 32,
                    sample_format: hound::SampleFormat::Float,
                },
            })
            .collect();
        self.finish(Ok(super::Batch { files, fault: None }));
    }

    fn refresh(&mut self) {
        let inputs =
            device::host().and_then(|host| host.input_devices().map_err(|e| e.to_string()));
        self.devices = Some(match inputs {
            Ok(inputs) => inputs
                .filter_map(|device| {
                    let id = device.id().ok()?.to_string();
                    let name = device
                        .description()
                        .map(|d| d.name().to_owned())
                        .unwrap_or_else(|_| id.clone());
                    Some((id, name))
                })
                .collect(),
            Err(message) => {
                self.notice = message;
                Vec::new()
            }
        });
    }

    fn settings(&mut self, ui: &mut Ui, input_label: egui::Id) {
        ui.horizontal(|ui| {
            if ui.button("Refresh").clicked() {
                self.refresh();
            }
            let devices = self.devices.as_deref().unwrap_or_default();
            let label = self
                .prefs
                .device
                .as_ref()
                .map_or("System default input", |id| {
                    devices
                        .iter()
                        .find(|(key, _)| key == id)
                        .map_or("Missing input", |(_, name)| name.as_str())
                });
            egui::ComboBox::from_id_salt("take-input")
                .width(260.0)
                .truncate()
                .selected_text(label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.prefs.device, None, "System default input");
                    for (id, name) in devices {
                        ui.selectable_value(&mut self.prefs.device, Some(id.clone()), name)
                            .on_hover_text(id);
                    }
                })
                .response
                .labelled_by(input_label);
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.prefs.stereo, false, "Mono");
            ui.selectable_value(&mut self.prefs.stereo, true, "Stereo");
            let mut channel = self.prefs.channel + 1;
            let label = ui.label("Channel");
            ui.add(DragValue::new(&mut channel).range(1..=64))
                .labelled_by(label.id);
            self.prefs.channel = channel - 1;
            if self.prefs.stereo {
                ui.label(format!("+ {}", channel + 1));
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Punch");
            ui.add(
                DragValue::new(&mut self.prefs.bars)
                    .range(0..=MAX_BARS)
                    .suffix(" bars"),
            );
            ui.weak("0 = manual");
            let max = MAX_BARS
                .checked_div(self.prefs.bars)
                .unwrap_or(1)
                .min(MAX_PASSES);
            let mut passes = (self.prefs.extra_passes + 1).min(max);
            let label = ui.label("Passes").on_hover_text(
                "Choose 1–64 bars for multiple passes · up to 8 passes and 128 bars total",
            );
            ui.add_enabled(max > 1, DragValue::new(&mut passes).range(1..=max))
                .labelled_by(label.id)
                .on_disabled_hover_text("Set a punch length of 1–64 bars first");
            self.prefs.extra_passes = passes - 1;
        });
        if self.prefs.extra_passes > 0 {
            ui.small(format!("{} consecutive bars · one WAV per pass. Backing does not restart or sync. On success the last full pass auto-imports.", (1+self.prefs.extra_passes) * self.prefs.bars));
        }
        ui.horizontal(|ui| {
            let label = ui.label("Offset");
            ui.add(
                DragValue::new(&mut self.prefs.offset_ms)
                    .range(-MAX_OFFSET_MS..=MAX_OFFSET_MS)
                    .suffix(" ms"),
            )
            .labelled_by(label.id);
            ui.weak("Negative shifts earlier");
            if ui
                .button("Check timing")
                .on_hover_text("Compare two WAVs to estimate an offset for future takes")
                .clicked()
            {
                self.timing.open = true;
            }
        });
        ui.small("Audio shifted before project start is trimmed.");
        ui.add_space(6.0);
        let click = &mut self.prefs.click;
        ui.horizontal(|ui| {
            ui.label("Count-in");
            ui.selectable_value(&mut click.count_bars, 0, "Off");
            ui.selectable_value(&mut click.count_bars, 1, "1 bar");
            ui.selectable_value(&mut click.count_bars, 2, "2 bars");
        });
        ui.horizontal(|ui| {
            ui.label("Click volume");
            ui.add(egui::Slider::new(&mut click.volume, 0..=100).suffix("%"))
                .on_hover_text("Default output only · 0% for a silent count-in");
            ui.checkbox(&mut click.through_take, "During take")
                .on_hover_text("Also works without a count-in. Click is not mixed into the WAV.");
        });
        ui.add_space(6.0);
        ui.checkbox(
            &mut self.prefs.monitor,
            "Monitor this take  ·  default output  /  −18 dB",
        );
        ui.colored_label(
            color::WARNING,
            "Use headphones to avoid feedback and click bleed.",
        );
        if ui
            .button("Save input preferences")
            .on_hover_text("Monitoring always starts off")
            .clicked()
        {
            self.notice = self.prefs.save().map_or_else(
                |e| format!("Cannot save preferences: {e}"),
                |()| "Input preferences saved".into(),
            );
        }
    }

    fn meters(&mut self, ui: &mut Ui) {
        for (i, meter) in self
            .live
            .peaks
            .iter()
            .enumerate()
            .take(if self.prefs.stereo { 2 } else { 1 })
        {
            let peak = f32::from_bits(meter.swap(0, Relaxed));
            self.levels[i] = if self.active() && !self.live.stop.load(Relaxed) {
                peak.max(self.levels[i] * 0.85)
            } else {
                0.0
            };
            let db = 20.0 * self.levels[i].log10();
            let tint = if db >= 0.0 {
                color::DANGER
            } else if db > -6.0 {
                color::WARNING
            } else {
                color::SUCCESS
            };
            ui.horizontal(|ui| {
                ui.monospace(format!("{:02}", self.prefs.channel as usize + i + 1));
                let (bar, _) = ui.allocate_exact_size(
                    vec2((ui.available_width() - 88.0).max(16.0), 12.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(bar, 3, color::STROKE);
                let mut fill = bar;
                fill.set_width(bar.width() * ((db + 60.0) / 60.0).clamp(0.0, 1.0));
                ui.painter().rect_filled(fill, 3, tint);
                ui.monospace(if db < -60.0 {
                    "— dB".into()
                } else {
                    format!("{db:.1} dB")
                });
            });
        }
    }

    fn transport(&mut self, ui: &mut Ui, folder: &Path, bpm: f64, at_ticks: i64) {
        let active = self.active();
        let recording = self.recording();
        let stopping = self.live.stop.load(Relaxed);
        let beats = self.live.beats_left.load(Relaxed);
        let counting = active && !recording && !stopping && beats > 0;
        let rate = self.live.rate.load(Relaxed);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !active && self.finished.is_none() && !self.timing.open,
                    Button::new(RichText::new("Record").strong().color(color::BG))
                        .fill(color::DANGER)
                        .min_size(vec2(96., 32.)),
                )
                .clicked()
            {
                self.start(folder.to_owned(), bpm, at_ticks);
            }
            let action = if counting { "Cancel" } else { "Stop" };
            if ui
                .add_enabled(
                    active && !stopping,
                    Button::new(action).min_size(vec2(84., 32.)),
                )
                .clicked()
            {
                self.stop();
            }
            let (status, tint) = if recording {
                ("RECORDING", color::DANGER)
            } else if counting {
                ("COUNT-IN", color::WARNING)
            } else if !active {
                ("READY", color::TEXT_DIM)
            } else if stopping {
                ("FINALIZING", color::TEXT_DIM)
            } else {
                ("OPENING", color::TEXT_DIM)
            };
            ui.colored_label(tint, status);
            let ms = self.live.frames.load(Relaxed) * 1000 / u64::from(rate.max(1));
            let readout = if counting {
                format!("{beats} {}", if beats == 1 { "beat" } else { "beats" })
            } else {
                format!("{:02}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
            };
            ui.label(RichText::new(readout).monospace().size(21.));
            if !active {
                ui.small(format!("Start at tick {at_ticks}  /  {bpm:.2} BPM"));
            } else if rate > 0 {
                ui.small(format!("{rate} Hz  /  float WAV"));
            }
        });
    }

    fn live_status(&mut self, ui: &mut Ui) {
        self.meters(ui);
        if self.live.monitor_muted.load(Relaxed) {
            ui.colored_label(color::WARNING, "Monitor / click output interrupted");
        } else {
            let under = self.live.monitor_underruns.load(Relaxed);
            let over = self.live.monitor_overruns.load(Relaxed);
            if under > 0 || over > 0 {
                ui.colored_label(
                    color::WARNING,
                    format!("Monitor: {under} gaps, {over} frames skipped"),
                );
            }
        }
        if let Some(seconds) = self.live.riff_warning() {
            ui.colored_label(
                color::WARNING,
                format!("RIFF size limit in {seconds} s · stop and start a new take"),
            );
        }
    }

    fn routing(&mut self, ui: &mut Ui) {
        if self.timing.open {
            if let Some(offset) = self.timing.ui(ui, self.prefs.offset_ms) {
                self.prefs.offset_ms = offset;
                self.notice = format!(
                    "Offset {offset:+} ms for future takes. Save input preferences to keep it."
                );
            }
        } else {
            let input = ui.strong("INPUT  /  ROUTING");
            self.settings(ui, input.id);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, folder: &Path, bpm: f64, at_ticks: i64) {
        if self.devices.is_none() {
            self.refresh();
        }
        ui.spacing_mut().item_spacing.y = 4.;
        self.transport(ui, folder, bpm, at_ticks);
        // Scroll only the options. Stop stays at the same position during
        // count-in and recording, even in a shallow Studio drawer.
        let height = (ui.available_height() - ui.spacing().interact_size.y - 8.).max(0.);
        let scroll = |id| {
            egui::ScrollArea::vertical()
                .id_salt(id)
                .max_height(height)
                .min_scrolled_height(0.)
        };
        if self.active() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
            scroll("live-input").show(ui, |ui| self.live_status(ui));
        } else if ui.available_width() >= 840. {
            ui.columns(2, |cols| {
                scroll("take-settings").show(&mut cols[0], |ui| self.routing(ui));
                scroll("take-history").show(&mut cols[1], |ui| {
                    if self.finished.is_none() {
                        self.finished = self.review.ui(ui, &mut self.notice);
                    }
                });
            });
        } else {
            scroll("take-stack").show(ui, |ui| {
                self.routing(ui);
                if self.finished.is_none() {
                    self.finished = self.review.ui(ui, &mut self.notice);
                }
            });
        }
        ui.horizontal(|ui| {
            ui.weak("Takes folder")
                .on_hover_text(folder.display().to_string());
            if !self.notice.is_empty() {
                ui.separator();
                let summary = match self.notice.split_once("  ·  ") {
                    Some((text, _)) if text.starts_with("Saved at tick ") => text,
                    _ => &self.notice,
                };
                ui.add(Label::new(summary).truncate())
                    .on_hover_text(&self.notice);
            }
        });
    }
}
