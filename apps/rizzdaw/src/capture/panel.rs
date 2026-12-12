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
            ui.small(format!("{} consecutive bars · one WAV per pass. Backing does not restart or sync. Last full pass auto-imports.", (1+self.prefs.extra_passes) * self.prefs.bars));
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

    pub fn ui(&mut self, ui: &mut Ui, folder: &Path, bpm: f64, at_ticks: i64) {
        if self.devices.is_none() {
            self.refresh();
        }
        let active = self.active();
        if active {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            if self.timing.open && !active {
                if let Some(offset) = self.timing.ui(ui, self.prefs.offset_ms) {
                    self.prefs.offset_ms = offset;
                    self.notice = format!(
                        "Offset {offset:+} ms for future takes. Save input preferences to keep it."
                    );
                }
            } else {
                let input = ui.strong("INPUT  /  ROUTING");
                ui.add_space(6.0);
                ui.add_enabled_ui(!active, |ui| self.settings(ui, input.id));
            }
            let ui = &mut cols[1];
            egui::Frame::new()
                .fill(color::PANEL)
                .corner_radius(8)
                .inner_margin(14)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let beats = self.live.beats_left.load(Relaxed);
                    let recording = self.recording();
                    let counting =
                        active && !recording && beats > 0 && !self.live.stop.load(Relaxed);
                    let status = if recording {
                        "RECORDING"
                    } else if counting {
                        "COUNT-IN"
                    } else if !active {
                        "READY"
                    } else if self.live.stop.load(Relaxed) {
                        "FINALIZING"
                    } else {
                        "OPENING"
                    };
                    ui.colored_label(
                        if recording {
                            color::DANGER
                        } else if counting {
                            color::WARNING
                        } else {
                            color::TEXT_DIM
                        },
                        status,
                    );
                    let rate = self.live.rate.load(Relaxed);
                    let ms = self.live.frames.load(Relaxed) * 1000 / u64::from(rate.max(1));
                    let readout = if counting {
                        format!("{beats} · {}", if beats == 1 { "beat" } else { "beats" })
                    } else {
                        format!("{:02}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
                    };
                    ui.label(RichText::new(readout).monospace().size(30.0));
                    self.meters(ui);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !active && self.finished.is_none() && !self.timing.open,
                                Button::new(RichText::new("Record").strong().color(color::BG))
                                    .fill(color::DANGER)
                                    .min_size(vec2(110.0, 34.0)),
                            )
                            .clicked()
                        {
                            self.start(folder.to_owned(), bpm, at_ticks);
                        }
                        let action = if active && !recording && self.prefs.click.count_bars > 0 {
                            "Cancel"
                        } else {
                            "Stop"
                        };
                        if ui
                            .add_enabled(
                                active && !self.live.stop.load(Relaxed),
                                Button::new(action).min_size(vec2(84.0, 34.0)),
                            )
                            .clicked()
                        {
                            self.stop();
                        }
                    });
                    if active && self.live.monitor_muted.load(Relaxed) {
                        ui.colored_label(color::WARNING, "Monitor / click output interrupted");
                    } else if active {
                        let under = self.live.monitor_underruns.load(Relaxed);
                        let over = self.live.monitor_overruns.load(Relaxed);
                        if under > 0 || over > 0 {
                            ui.colored_label(
                                color::WARNING,
                                format!("Monitor: {under} gaps, {over} frames skipped"),
                            );
                        }
                    }
                    if active {
                        if let Some(seconds) = self.live.riff_warning() {
                            ui.colored_label(
                                color::WARNING,
                                format!(
                                    "RIFF size limit in {seconds} s · stop and start a new take"
                                ),
                            );
                        }
                        ui.small(format!("{rate} Hz  /  float WAV"));
                    } else {
                        ui.small(format!("Start at tick {at_ticks}  /  {bpm:.2} BPM"));
                        if self.finished.is_none() && !self.active() {
                            self.finished = self.review.ui(ui, &mut self.notice);
                        }
                    }
                });
        });
        ui.separator();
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
