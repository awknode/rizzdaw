use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;

use cpal::traits::{DeviceTrait, HostTrait};
use egui::{Button, DragValue, Frame, Label, Ui, vec2};
use rizz_core::time::{PPQ, TICKS_PER_BAR};
use rizz_ui::theme::{signal, tokens as color};

use super::{MAX_BARS, MAX_OFFSET_MS, MAX_PASSES, Recorder, device};

#[cfg(test)]
mod tests;

const SAVE_SCOPE: &str =
    "Save input and timing settings. Monitoring and extra passes reset on launch.";

#[cfg(windows)]
fn capture_diagnostics(ui: &mut Ui) {
    let total = cpal::wasapi_suppressed_capture_flags();
    ui.add(Label::new(signal::hint(format!("Start flags: {total}"))).truncate())
        .on_hover_text(format!("Suppressed WASAPI startup flags: {total}. All inputs since launch, including monitoring. A startup flag alone cannot establish whether frames were lost."));
}

pub(super) fn clock(ms: u64) -> String {
    format!("{:02}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}

fn bar_suffix(bars: u16) -> &'static str {
    if bars == 1 { " bar" } else { " bars" }
}

pub(crate) fn position(ticks: i64) -> String {
    let ticks = ticks.max(0);
    let bar = ticks / TICKS_PER_BAR + 1;
    let beat = ticks % TICKS_PER_BAR / PPQ + 1;
    match ticks % PPQ {
        0 => format!("Bar {bar} · Beat {beat}"),
        part => format!("Bar {bar} · Beat {beat} + {part}/{PPQ}"),
    }
}

impl Recorder {
    /// Snapshot the arrangement only for the Record button. Neither project
    /// audio nor a device handle is retained by idle recording preferences.
    pub(crate) fn timeline_ui(
        &mut self,
        ui: &mut Ui,
        folder: &Path,
        bpm: f64,
        at: i64,
        backing: Option<super::Backing>,
    ) {
        self.prefs.backing = backing;
        self.ui(ui, folder, bpm, at);
        self.prefs.backing = None;
    }

    pub(crate) fn punch_start(&self, range: Option<(i64, i64)>) -> Option<i64> {
        self.prefs
            .punch
            .filter(|&p| Some(p) == range)
            .map(|(start, _)| start)
    }

    pub(crate) fn punch_options(&mut self, ui: &mut Ui, range: Option<(i64, i64)>) {
        let range =
            range.filter(|&(a, b)| a >= 0 && b > a && b - a <= i64::from(MAX_BARS) * TICKS_PER_BAR);
        let mut enabled = self.prefs.punch.is_some();
        ui.add_enabled(range.is_some(), egui::Checkbox::new(&mut enabled, "Punch loop range"))
            .on_disabled_hover_text("Set a timeline loop range of up to 128 bars first")
            .on_hover_text("Use the loop edges for punch in and out. Set Passes to repeat; Play along includes the count-in as pre-roll.");
        if !self.active() {
            self.prefs.punch = if enabled { range } else { None };
            self.prefs.extra_passes = self.prefs.extra_passes.min(self.max_passes() - 1);
        }
    }

    fn max_passes(&self) -> u16 {
        let length = self
            .prefs
            .punch
            .map_or(i64::from(self.prefs.bars) * TICKS_PER_BAR, |(a, b)| b - a);
        (i64::from(MAX_BARS) * TICKS_PER_BAR)
            .checked_div(length)
            .unwrap_or(1)
            .clamp(1, i64::from(MAX_PASSES)) as u16
    }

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
                part: Default::default(),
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
        self.stop_meter();
        self.default_input = None;
        let inputs = device::host().and_then(|host| {
            self.default_input = host
                .default_input_device()
                .and_then(|device| device.description().ok())
                .map(|description| format!("System default · {}", description.name()));
            host.input_devices().map_err(|e| e.to_string())
        });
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

    fn input_name(&self) -> &str {
        match &self.prefs.device {
            None => self
                .default_input
                .as_deref()
                .unwrap_or("System default input"),
            Some(id) => self
                .devices
                .as_deref()
                .unwrap_or_default()
                .iter()
                .find(|(key, _)| key == id)
                .map_or("Missing input", |(_, name)| name),
        }
    }

    fn missing_input(&self) -> bool {
        self.prefs.device.as_ref().is_some_and(|id| {
            self.devices
                .as_ref()
                .is_some_and(|devices| !devices.iter().any(|(key, _)| key == id))
        })
    }

    fn input_settings(&mut self, ui: &mut Ui) {
        let previous = (self.metering() || self.prefs.monitor).then(|| self.prefs.route());
        let input_label = ui
            .horizontal(|ui| {
                let title = signal::section(ui, "INPUT", signal::AQUA);
                let save = ui.button(signal::field("Save input preferences").color(signal::LILAC));
                ui.ctx()
                    .accesskit_node_builder(save.id, |n| n.set_description(SAVE_SCOPE));
                if save.on_hover_text(SAVE_SCOPE).clicked() {
                    self.notice = self.prefs.save().map_or_else(
                        |e| format!("Cannot save preferences: {e}"),
                        |()| {
                            "Input and timing saved · Monitoring and extra passes reset on launch."
                                .into()
                        },
                    );
                }
                // Share the header; an extra line would hide the headphone
                // warning in a shallow recording drawer on Windows.
                #[cfg(windows)]
                capture_diagnostics(ui);
                title.id
            })
            .inner;
        // Use a single unwrapped row when the column is wide enough. A
        // full-width combo in a wrapping row can spill by a fractional pixel
        // and push the headphone warning out of shallow drawers.
        let input_row = |ui: &mut Ui| {
            if ui
                .button("Refresh")
                .on_hover_text("Rescan audio inputs")
                .clicked()
            {
                self.refresh();
            }
            let devices = self.devices.as_deref().unwrap_or_default();
            let mut label = signal::field(self.input_name());
            let hint = if self.missing_input() {
                label = label.color(color::WARNING);
                "Refresh or choose another input".to_owned()
            } else {
                label.text().to_owned()
            };
            egui::ComboBox::from_id_salt("take-input")
                .width(ui.available_width())
                .truncate()
                .selected_text(label)
                .show_ui(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                    ui.set_max_width(ui.ctx().content_rect().width().min(440.) - 32.);
                    ui.selectable_value(
                        &mut self.prefs.device,
                        None,
                        self.default_input
                            .as_deref()
                            .unwrap_or("System default input"),
                    );
                    for (id, name) in devices {
                        ui.selectable_value(&mut self.prefs.device, Some(id.clone()), name)
                            .on_hover_text(format!("{name}\n{id}"));
                    }
                })
                .response
                .labelled_by(input_label)
                .on_hover_text(hint);
        };
        if ui.available_width() < 330. {
            ui.vertical(input_row);
        } else {
            ui.horizontal(input_row);
        }
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.prefs.stereo, false, "Mono");
            ui.selectable_value(&mut self.prefs.stereo, true, "Stereo");
            let mut channel = self.prefs.channel + 1;
            let label = ui.label(signal::field("Channel"));
            ui.add(DragValue::new(&mut channel).range(1..=64))
                .labelled_by(label.id);
            self.prefs.channel = channel - 1;
            if self.prefs.stereo {
                ui.label(signal::value(format!("+ {}", channel + 1)));
            }
        });
        if previous.is_some_and(|route| route != self.prefs.route()) {
            self.stop_meter();
            self.prefs.monitor = false;
        }
        if self.metering() {
            self.meters(ui);
        }
        ui.horizontal_wrapped(|ui| {
            let monitor = ui.checkbox(&mut self.prefs.monitor, signal::field("Monitor this take"));
            ui.ctx().accesskit_node_builder(monitor.id, |n| {
                n.set_description("Default output at −18 dB")
            });
            ui.label(signal::hint("Default output"));
            ui.label(signal::value("−18 dB"));
        });
        ui.label(
            signal::hint("Use headphones to avoid feedback and click bleed.").color(color::WARNING),
        );
    }

    fn timing_settings(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            signal::section(ui, "TIMING", signal::AQUA);
            if ui
                .button(signal::field("Check timing").color(signal::AQUA))
                .on_hover_text("Test a loopback or compare two WAVs for future takes")
                .clicked()
            {
                self.stop_meter();
                self.timing.open = true;
            }
            let label = ui.label(signal::field("Offset"));
            ui.add(
                DragValue::new(&mut self.prefs.offset_ms)
                    .range(-MAX_OFFSET_MS..=MAX_OFFSET_MS)
                    .suffix(" ms"),
            )
            .labelled_by(label.id)
            .on_hover_text("Negative shifts earlier. Audio before project start is trimmed.");
        });
        ui.horizontal_wrapped(|ui| {
            if let Some((a, b)) = self.prefs.punch {
                ui.label(signal::value(format!(
                    "In: {}  →  Out: {}",
                    position(a),
                    position(b)
                )));
            } else {
                let punch = ui.label(signal::field("Punch"));
                let unit = bar_suffix(self.prefs.bars);
                ui.add(
                    DragValue::new(&mut self.prefs.bars)
                        .range(0..=MAX_BARS)
                        .suffix(unit),
                )
                .labelled_by(punch.id);
                ui.label(signal::hint("0 = manual"));
            }
            let max = self.max_passes();
            let mut passes = (self.prefs.extra_passes + 1).min(max);
            let label = ui
                .label(signal::field("Passes"))
                .on_hover_text("One WAV per pass · up to 8 passes and 128 bars total");
            ui.add_enabled(max > 1, DragValue::new(&mut passes).range(1..=max))
                .labelled_by(label.id)
                .on_disabled_hover_text("Set a punch length or loop range of up to 64 bars first");
            self.prefs.extra_passes = passes - 1;
        });
        let click = &mut self.prefs.click;
        ui.horizontal(|ui| {
            ui.label(signal::field("Count-in"));
            ui.selectable_value(&mut click.count_bars, 0, "Off");
            ui.selectable_value(&mut click.count_bars, 1, "1 bar");
            ui.selectable_value(&mut click.count_bars, 2, "2 bars");
        });
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(signal::field("Click volume"));
            ui.spacing_mut().slider_width = (ui.available_width() - 164.).clamp(48., 180.);
            ui.add(egui::Slider::new(&mut click.volume, 0..=100).suffix("%"))
                .labelled_by(label.id)
                .on_hover_text("Default output only · 0% for a silent count-in");
            ui.checkbox(&mut click.through_take, "During take")
                .on_hover_text("Also works without a count-in. Click is not mixed into the WAV.");
        });
        ui.label(signal::hint(if self.prefs.punch.is_some() {
            "Offset adjusts input timing inside fixed edges. Positive offsets need count-in."
        } else {
            "Negative offsets shift earlier. Audio before bar 1 is trimmed."
        }));
        ui.checkbox(&mut self.prefs.strict, "Stop on input loss")
            .on_hover_text("Strict mode keeps only the uninterrupted prefix. Otherwise known gaps become silence and uncertain timing starts a new segment.");
    }

    fn meters(&mut self, ui: &mut Ui) {
        let peaks = self
            .probe
            .as_ref()
            .map_or(&self.live.peaks, |probe| &probe.peaks.values);
        for (i, meter) in peaks
            .iter()
            .enumerate()
            .take(if self.prefs.stereo { 2 } else { 1 })
        {
            let peak = f32::from_bits(meter.swap(0, Relaxed));
            self.levels[i] = if self.metering() || (self.active() && !self.live.stop.load(Relaxed))
            {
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
                ui.label(signal::value(format!(
                    "IN {:02}",
                    self.prefs.channel as usize + i + 1
                )));
                let (bar, _) = ui.allocate_exact_size(
                    vec2((ui.available_width() - 110.0).max(16.0), 16.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(bar, 3, color::STROKE);
                let mut fill = bar;
                fill.set_width(bar.width() * ((db + 60.0) / 60.0).clamp(0.0, 1.0));
                if fill.width() > 0. {
                    ui.painter().rect_filled(fill, 3, tint);
                }
                for mark in 1..10 {
                    let x = bar.left() + bar.width() * mark as f32 / 10.;
                    ui.painter().vline(x, bar.y_range(), (1., color::BG));
                }
                let level = if db < -60.0 {
                    "— dB".into()
                } else if db >= 0. {
                    format!("CLIP {db:.1} dB")
                } else {
                    format!("{db:.1} dB")
                };
                ui.label(signal::value(level).color(tint));
            });
        }
    }

    fn transport(&mut self, ui: &mut Ui, folder: &Path, bpm: f64, at_ticks: i64) {
        let active = self.active();
        let recording = self.recording();
        let stopping = self.live.stop.load(Relaxed) || self.live.failed.load(Relaxed);
        let beats = self.live.beats_left.load(Relaxed);
        let counting = active && !recording && !stopping && beats > 0;
        let rate = self.live.rate.load(Relaxed);
        let controls = |ui: &mut Ui| {
            let missing = self.missing_input();
            let ready = !active
                && self.finished.is_none()
                && !self.timing.open
                && !missing
                && !self.review.recovering();
            if ui
                .add_enabled(
                    ready,
                    Button::image_and_text(
                        rizz_ui::theme::Icon::Mic.image(16., color::BG),
                        signal::field("Record").color(color::BG),
                    )
                    .fill(color::DANGER)
                    .min_size(vec2(108., 32.)),
                )
                .on_hover_text("Open the selected input and start the take")
                .on_disabled_hover_text(if missing {
                    "Refresh or choose another input"
                } else {
                    "Finish the current operation first"
                })
                .clicked()
            {
                self.start(folder.to_owned(), bpm, at_ticks);
            }
            let action = if active && !recording && !stopping {
                "Cancel"
            } else {
                "Stop"
            };
            if ui
                .add_enabled(
                    active && !stopping,
                    Button::new(signal::field(action).color(color::BG))
                        .fill(color::TEXT)
                        .min_size(vec2(84., 32.)),
                )
                .clicked()
            {
                self.stop();
            }
            ui.separator();
            let (status, tint) = if recording {
                ("RECORDING", color::DANGER)
            } else if counting {
                ("COUNT-IN", color::WARNING)
            } else if self.metering() {
                ("METERING", color::WARNING)
            } else if ready {
                ("READY", color::SUCCESS)
            } else if !active && self.review.recovering() {
                ("RECOVERY", color::TEXT_DIM)
            } else if !active && missing && !self.timing.open {
                ("CHECK INPUT", color::WARNING)
            } else if !active {
                (
                    if self.timing.open {
                        "TIMING"
                    } else {
                        "PENDING"
                    },
                    color::TEXT_DIM,
                )
            } else if stopping {
                ("FINALIZING", color::TEXT_DIM)
            } else {
                ("OPENING", color::TEXT_DIM)
            };
            signal::tag(ui, status, tint);
            let ms = if active {
                self.live.frames.load(Relaxed) * 1000 / u64::from(rate.max(1))
            } else {
                0
            };
            let readout = if counting {
                format!("{beats} {}", if beats == 1 { "beat" } else { "beats" })
            } else {
                clock(ms)
            };
            if active {
                ui.label(signal::value(readout).size(color::FONT_DISPLAY));
            } else {
                self.meter_button(ui, ready);
            }
            if counting && (self.prefs.click.volume == 0 || self.live.monitor_muted.load(Relaxed)) {
                signal::tag(ui, "VISUAL ONLY", color::WARNING);
            }
            ui.separator();
            if !active {
                ui.label(signal::value(format!("Start  ·  {}", position(at_ticks))));
                ui.label(signal::value(format!("{bpm:.2} BPM")).color(signal::AQUA));
            } else if rate > 0 {
                ui.label(signal::value(format!("{rate} Hz")));
                ui.label(signal::hint("Float WAV"));
            }
            let bars = self.prefs.bars;
            let unit = bar_suffix(bars);
            let passes = 1 + self.prefs.extra_passes;
            if let Some((_, end)) = self.prefs.punch {
                ui.label(signal::value(format!("Out  ·  {}", position(end))));
            } else if passes > 1 {
                ui.label(signal::value(format!("{passes} × {bars}{unit}")))
                    .on_hover_text("Consecutive passes · one WAV per pass");
            } else if bars > 0 {
                ui.label(signal::value(format!("Punch  ·  {bars}{unit}")));
            } else {
                ui.label(signal::hint("Manual stop"));
            }
            if passes > 1 {
                if active {
                    ui.label(signal::value(format!(
                        "Pass {} / {passes}",
                        self.trace.pass + 1
                    )));
                } else {
                    ui.label(signal::hint(format!("{passes} passes · one WAV per pass")));
                }
            }
        };
        ui.horizontal_wrapped(controls);
    }

    fn live_status(&mut self, ui: &mut Ui) {
        #[cfg(windows)]
        capture_diagnostics(ui);
        if let Some(warning) = self.live.warning() {
            ui.colored_label(color::WARNING, warning);
        }
        if let Some(seconds) = self.live.riff_remaining() {
            ui.label(signal::value(format!(
                "WAV remaining {:02}:{:02}:{:02} · continues automatically",
                seconds / 3600,
                seconds / 60 % 60,
                seconds % 60
            )));
        }
        ui.horizontal_wrapped(|ui| {
            signal::section(ui, "INPUT PEAKS", signal::AQUA);
            ui.label(signal::hint("−60 to 0 dBFS  ·  6 dB per division"));
            signal::summary(ui, self.input_name());
        });
        self.meters(ui);
        if self.live.monitor_muted.load(Relaxed) {
            ui.colored_label(color::WARNING, "Monitor / click output interrupted")
                .on_hover_text(self.live.output_error.get().map_or("", String::as_str));
        } else {
            if self.live.rate_mismatch.load(Relaxed) {
                ui.colored_label(color::WARNING, "Monitor off · Match input/output rates");
            }
            let xruns = self.live.output_xruns.load(Relaxed);
            if xruns != 0 {
                ui.colored_label(
                    color::WARNING,
                    format!("Output gaps: {xruns} · Follow the visual count"),
                );
            }
            let under = self.live.monitor_underruns.load(Relaxed);
            let over = self.live.monitor_overruns.load(Relaxed);
            if under > 0 || over > 0 {
                ui.colored_label(
                    color::WARNING,
                    format!("Monitor: {under} gaps, {over} frames skipped"),
                );
            }
        }
    }

    fn routing(&mut self, ui: &mut Ui) {
        if self.timing.open {
            let input = self.input_name().to_owned();
            if let Some(offset) = self.timing.ui(ui, &self.prefs, &input) {
                self.prefs.offset_ms = offset;
                self.notice = format!(
                    "Offset {offset:+} ms for future takes. Save input preferences to keep it."
                );
            }
        } else {
            self.input_settings(ui);
            ui.separator();
            self.timing_settings(ui);
        }
    }

    fn history(&mut self, ui: &mut Ui, folder: &Path, at: i64) {
        if self.timing.testing() {
            self.review.stop();
            ui.label(signal::hint("Take preview paused during loopback test"));
            return;
        }
        if self.finished.is_none() {
            self.finished = self.review.ui(ui, &mut self.notice, folder, at);
            if self.finished.is_some() {
                self.stop_meter();
            }
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, folder: &Path, bpm: f64, at_ticks: i64) {
        if self.devices.is_none() {
            self.refresh();
        }
        let compact = ui.available_height() < 260.;
        ui.spacing_mut().item_spacing = vec2(6., if compact { 2. } else { 6. });
        ui.spacing_mut().interact_size.y = if compact { 24. } else { 28. };
        ui.spacing_mut().button_padding = vec2(6., 2.);
        Frame::new()
            .fill(color::BG)
            .corner_radius(color::RADIUS_PANEL)
            .inner_margin(egui::Margin::symmetric(8, if compact { 2 } else { 6 }))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.transport(ui, folder, bpm, at_ticks);
            });
        // Scroll only the options. Stop stays at the same position during
        // count-in and recording, even in a shallow Studio drawer.
        let height =
            (ui.available_height() - ui.spacing().interact_size.y - ui.spacing().item_spacing.y)
                .max(0.);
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
        } else if ui.available_width() >= 1020. && !self.timing.open {
            ui.columns(3, |cols| {
                scroll("take-input-options").show(&mut cols[0], |ui| self.input_settings(ui));
                scroll("take-timing-options").show(&mut cols[1], |ui| self.timing_settings(ui));
                scroll("take-history").show(&mut cols[2], |ui| self.history(ui, folder, at_ticks));
            });
        } else if ui.available_width() >= 760. {
            ui.columns(2, |cols| {
                let id = if self.timing.open {
                    "take-timing"
                } else {
                    "take-settings"
                };
                scroll(id).show(&mut cols[0], |ui| self.routing(ui));
                scroll("take-history").show(&mut cols[1], |ui| self.history(ui, folder, at_ticks));
            });
        } else {
            scroll("take-stack").show(ui, |ui| {
                self.routing(ui);
                self.history(ui, folder, at_ticks);
            });
        }
        ui.horizontal(|ui| {
            ui.label(signal::hint("Takes folder"))
                .on_hover_text(folder.display().to_string());
            if !self.notice.is_empty() {
                ui.separator();
                let summary = match self.notice.split_once("  ·  ") {
                    Some((text, _)) if text.starts_with("Saved at Bar ") => text,
                    _ => &self.notice,
                };
                ui.add(Label::new(signal::field(summary)).truncate())
                    .on_hover_text(&self.notice);
            } else if !self.active() {
                ui.separator();
                signal::summary(ui, &folder.display().to_string());
            }
        });
    }
}
