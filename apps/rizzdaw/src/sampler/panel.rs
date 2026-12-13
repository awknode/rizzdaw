use egui::{Align2, Button, DragValue, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use rizz_ui::theme::signal::{self, AQUA, LILAC};
use rizz_ui::theme::{self, BG, PANEL, RAISED, STROKE, SUCCESS, TEXT, TEXT_DIM, WARNING};

use super::{PADS, STEPS, Sampler, render::STEP};
mod keyboard;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Tools {
    Cuts,
    Sound,
    Timing,
    Grid,
}

impl Sampler {
    /// `playhead` is relative to preview start (960 PPQ).
    pub fn ui(&mut self, ui: &mut Ui, bpm: f64, playhead: Option<u32>) {
        self.poll();
        let before = self.patch.clone();
        let compact = ui.available_height() < 390. || ui.available_width() < 890.;
        // Don't carry focus or an active drag to a different control on resize.
        ui.push_id(compact, |ui| {
            let spacing = ui.spacing_mut();
            spacing.button_padding = if compact { vec2(6., 2.) } else { vec2(8., 3.) };
            spacing.interact_size.y = if compact { 24. } else { 25. };
            spacing.item_spacing = vec2(6., if compact { 4. } else { 6. });
            self.header(ui);
            if self.audio.is_none() {
                self.offline(ui);
                return;
            }
            let pad_height = if compact { 38. } else { 45. };
            let step_height = if compact { 38. } else { 42. };
            // Reserve a stable lane for the largest tool group. Switching tools
            // mustn't move the tabs or the waveform under the pointer.
            let gap = ui.spacing().item_spacing.y;
            let row = ui.spacing().interact_size.y + gap;
            let reserve = if self.keys {
                (if compact { 3. } else { 5. }) * row + pad_height + gap
            } else if compact {
                pad_height + 3. * row + gap
            } else {
                pad_height + step_height + 6. * row + 2. * gap
            };
            let height = (ui.available_height() - reserve).clamp(44., 280.);
            self.waveform(ui, bpm, playhead, height);
            if self.keys {
                self.keyboard(ui, pad_height);
                if !compact {
                    self.controls(ui);
                }
                let p = &self.patch;
                if !p.beat
                    && (p.fit_steps.is_some() || p.stretch.is_some())
                    && let Some(audio) = &self.audio
                {
                    match self.fit.prepare(audio, p, bpm) {
                        Ok(false) => ui
                            .ctx()
                            .request_repaint_after(std::time::Duration::from_millis(16)),
                        Err(reason) => {
                            ui.colored_label(WARNING, reason);
                        }
                        Ok(true) => {}
                    }
                }
            } else if compact {
                self.pads(ui, pad_height);
                self.output(ui, bpm, true);
                ui.push_id(self.tools, |ui| match self.tools {
                    Tools::Cuts => self.markers(ui),
                    Tools::Sound => self.controls(ui),
                    Tools::Timing => self.timing(ui, bpm),
                    Tools::Grid => self.grid(ui, playhead, step_height),
                });
            } else {
                self.timing(ui, bpm);
                self.markers(ui);
                self.controls(ui);
                self.pads(ui, pad_height);
                self.output(ui, bpm, false);
                self.grid(ui, playhead, step_height);
            }
        });
        if self.patch != before {
            self.rotation.get_mut().clear();
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn header(&mut self, ui: &mut Ui) {
        let mut stacked = false;
        ui.horizontal(|ui| {
            if ui
                .add(Button::new(signal::field("Open sample…").color(AQUA)))
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Audio", &["wav", "flac", "mp3", "ogg"])
                    .pick_file()
            {
                self.load(path);
            }
            if ui
                .button("Demo")
                .on_hover_text("Reset to the built-in percussion loop")
                .clicked()
            {
                let demo = Self::default();
                self.pending = None;
                self.discard = self.worker.is_some();
                self.install(demo.patch, demo.audio);
            }
            if self.audio.is_none() {
                return;
            }
            ui.toggle_value(&mut self.keys, "Keys + layers")
                .on_hover_text("Play chromatically, add sources, split velocity and set gate loops. Ctrl-drag a timeline clip onto the waveform to add a layer.");
            if self.worker.is_some() {
                ui.spinner();
                ui.label(signal::hint("Decoding…"));
            }
            signal::section(ui, "SOURCE", AQUA);
            let source = &self.patch.source;
            let name = source
                .path()
                .and_then(|p| p.file_name()?.to_str())
                .unwrap_or("Glass & Gravity");
            // Reserve the readouts before truncating a long filename. Small
            // floating panels use a second line instead of hiding the values.
            let width = ui.available_width().max(0.);
            stacked = width < 500.;
            let title_width = if stacked { width } else { width - 370. };
            ui.allocate_ui_with_layout(
                vec2(title_width, ui.spacing().interact_size.y),
                *ui.layout(),
                |ui| {
                    ui.set_min_width(title_width);
                    ui.add(egui::Label::new(signal::title(name)).truncate())
                        .on_hover_text(source.path().map_or_else(
                            || "Synthesized percussion".into(),
                            |p| p.display().to_string(),
                        ));
                },
            );
            if !stacked {
                self.source_facts(ui);
            }
        });
        if stacked {
            ui.horizontal_wrapped(|ui| self.source_facts(ui));
        }
        if let Some(audio) = &self.audio {
            if !self.message.is_empty() {
                ui.colored_label(WARNING, &self.message);
            }
            if !audio.warning.is_empty() {
                ui.colored_label(WARNING, &audio.warning);
            }
        }
    }

    fn source_facts(&self, ui: &mut Ui) {
        let p = &self.patch;
        let rate = p.source.rate();
        let seconds = p.source.frames() as f64 / f64::from(rate);
        let span = p.edges[p.selected + 1] - p.edges[p.selected];
        let ms = span as f64 * 1000. / f64::from(rate);
        ui.label(signal::value(format!("{seconds:.2} s · {rate} Hz")));
        ui.separator();
        ui.label(signal::hint("Selection"));
        ui.label(
            signal::value(format!(
                "{:02}/{:02} · {ms:.1} ms",
                p.selected + 1,
                p.count()
            ))
            .color(AQUA),
        )
        .on_hover_text("Selected slice at source speed, before pitch or fit");
    }

    fn offline(&mut self, ui: &mut Ui) {
        if self.clip_pending() {
            ui.horizontal(|ui| {
                ui.spinner();
                signal::summary(ui, &self.message);
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if self.loading() {
                ui.spinner();
                ui.label(signal::title("Decoding sample"));
            } else {
                signal::tag(ui, "OFFLINE", WARNING);
                ui.label(signal::title("Source required before playback or commit"));
            }
        });
        if !self.message.is_empty() {
            ui.colored_label(WARNING, &self.message);
        }
        // Never identify the previous patch as the clip being decoded.
        if !self.clip_offline
            && let Some(path) = (0..=self.others.len()).find_map(|i| self.layer(i).0.source.path())
        {
            ui.horizontal(|ui| {
                ui.label(signal::field("Saved source"));
                signal::summary(ui, &path.display().to_string());
            });
            if !self.loading()
                && ui
                    .add(signal::primary("Retry saved source", AQUA))
                    .clicked()
            {
                self.load(path.to_owned());
            }
        }
        if !self.loading() {
            ui.label(signal::hint(
                "Open a sample to replace this source, or load the demo loop.",
            ));
        }
    }

    fn timing(&mut self, ui: &mut Ui, bpm: f64) {
        let pulse = self.audio.as_ref().and_then(|a| a.pulse);
        let p = &mut self.patch;
        ui.horizontal_wrapped(|ui| {
            let label = signal::section(ui, "SOURCE BPM", AQUA).id;
            if let Some(mut tempo) = p.source_bpm.or(pulse.map(|x| x.bpm)) {
                if ui
                    .add(
                        DragValue::new(&mut tempo)
                            .speed(0.1)
                            .fixed_decimals(1)
                            .range(20.0..=999.0),
                    )
                    .labelled_by(label)
                    .changed()
                {
                    p.source_bpm = Some(tempo);
                }
                for (label, factor) in [("½", 0.5), ("×2", 2.)] {
                    let corrected = tempo * factor;
                    if ui
                        .add_enabled((20.0..=999.0).contains(&corrected), Button::new(label))
                        .clicked()
                    {
                        p.source_bpm = Some(corrected);
                    }
                }
            } else if ui.button("Set BPM").clicked() {
                p.source_bpm = Some(bpm);
            }
            if p.source_bpm.is_some() {
                if ui
                    .button("Auto")
                    .on_hover_text("Clear manual correction")
                    .clicked()
                {
                    p.source_bpm = None;
                }
            } else if let Some(x) = pulse {
                ui.label(signal::hint("Confidence"));
                ui.label(signal::value(format!("{:.0}%", x.confidence * 100.)).color(SUCCESS))
                    .on_hover_text("Pulse confidence · Check half or double time by ear");
            } else {
                ui.label(signal::hint("No steady pulse"));
            }
            let tempo = p.source_bpm.or(pulse.map(|x| x.bpm));
            let span = p.edges[p.selected + 1] - p.edges[p.selected];
            let beats = span as f64 * tempo.unwrap_or(bpm) / (60. * p.source.rate() as f64);
            if tempo.is_some() {
                ui.label(signal::value(format!("{beats:.2} beats")));
            }
            ui.separator();
            let active = !p.beat && p.fit_steps.is_some();
            let range = super::fit::available_steps(p, bpm);
            let fit = ui.add_enabled(
                active || range.is_some(),
                Button::selectable(active, "Fit region"),
            );
            if fit
                .on_disabled_hover_text("Use 80 ms–24 s of tuned audio and ¼–4× stretch")
                .on_hover_text("Fit to project beats, independently of Pitch. Pads and grid keep their natural tuning.")
                .clicked()
            {
                p.beat = false;
                p.stretch = None;
                p.fit_steps = if active {
                    None
                } else {
                    range.as_ref().map(|r| {
                        ((beats * 4.).round() as u8).clamp(*r.start(), *r.end())
                    })
                };
            }
            if !p.beat
                && let Some(steps) = &mut p.fit_steps
                && let Some(range) = range
            {
                let mut target = f64::from(*steps) / 4.;
                let bounds = f64::from(*range.start()) / 4.0..=f64::from(*range.end()) / 4.0;
                let label = ui.label(signal::field("Beats")).id;
                let drag = DragValue::new(&mut target)
                    .speed(0.25)
                    .range(bounds)
                    .clamp_existing_to_range(false)
                    .fixed_decimals(2);
                if ui.add(drag).labelled_by(label).changed() {
                    *steps = (target * 4.).round() as u8;
                }
            }
            let free = !p.beat && p.stretch.is_some();
            if ui.selectable_label(free, "Stretch").on_hover_text("Region duration as % of original, independent of pitch and tempo").clicked() {
                p.beat = false;
                p.fit_steps = None;
                p.stretch = (!free).then_some(100);
            }
            if !p.beat && let Some(percent) = &mut p.stretch {
                field(ui, "Duration", DragValue::new(percent).range(25..=400).suffix("%"));
            }
        });
    }

    fn waveform(&mut self, ui: &mut Ui, bpm: f64, playhead: Option<u32>, height: f32) {
        let Some(audio) = &self.audio else {
            return;
        };
        let p = &mut self.patch;
        let (rect, r) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
        let inner = rect.shrink(5.);
        let n = p.source.frames() as f32;
        let x = |frame: usize| inner.left() + frame as f32 / n * inner.width();
        let primary = egui::PointerButton::Primary;
        if r.drag_started_by(primary)
            && let Some(pos) = r.interact_pointer_pos()
            && let Some(delta) = r.total_drag_delta()
        {
            let origin = pos - delta;
            self.dragging = p
                .edges
                .iter()
                .enumerate()
                .filter_map(|(i, &edge)| {
                    let d = (origin.x - x(edge)).abs();
                    (d < 10.).then_some((i, d))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|a| a.0);
        }
        if (r.clicked() || r.dragged_by(primary) || r.drag_stopped_by(primary))
            && let Some(pos) = r.interact_pointer_pos()
        {
            self.cursor =
                (((pos.x - inner.left()) / inner.width()).clamp(0., 1.) * n).round() as usize;
            if let Some(i) = self.dragging {
                p.move_edge(i, self.cursor);
            } else if r.double_clicked() {
                p.split(self.cursor);
            } else if let Some(i) = p
                .edges
                .windows(2)
                .position(|e| self.cursor >= e[0] && self.cursor < e[1])
            {
                p.selected = i;
            }
        }
        if !r.dragged_by(primary) {
            self.dragging = None;
        }
        let hovering = r.dnd_hover_payload::<rizz_core::ClipId>().is_some();
        // A release consumes the drag payload even if its downcast fails.
        // Leave browser WAV releases for the Studio-wide drop handler.
        if hovering && let Some(id) = r.dnd_release_payload::<rizz_core::ClipId>() {
            self.timeline_drop = Some(*id);
        }
        r.on_hover_cursor(egui::CursorIcon::Crosshair).on_hover_text("Click to select and position the cut cursor. Double-click to split. Drag a handle to trim. Ctrl-drag a timeline clip here to add its audio as a layer.");
        let paint = ui.painter_at(rect);
        paint.rect_filled(rect, 6, BG);
        let left = x(p.edges[p.selected]);
        let right = x(p.edges[p.selected + 1]);
        paint.rect_filled(
            Rect::from_x_y_ranges(left..=right, rect.y_range()),
            0,
            theme::ACCENT_A.gamma_multiply(0.23),
        );
        let mid = inner.center().y;
        let scale = inner.height() * 0.47;
        paint.hline(inner.x_range(), mid, (1., STROKE));
        let width = inner.width() / audio.peaks.len() as f32;
        for (i, &(lo, hi)) in audio.peaks.iter().enumerate() {
            let px = inner.left() + (i as f32 + 0.5) * width;
            let color = if px < x(p.edges[0]) || px > x(p.edges[p.count()]) {
                STROKE
            } else if (left..right).contains(&px) {
                TEXT
            } else {
                theme::rizz_gradient(i as f32 / audio.peaks.len() as f32)
            };
            paint.vline(
                px,
                mid - scale * hi.min(1.)..=mid - scale * lo.max(-1.),
                (width.max(1.), color),
            );
        }
        paint.vline(x(self.cursor), inner.y_range(), (1., WARNING));
        for (i, &edge) in p.edges.iter().enumerate() {
            let px = x(edge);
            let color = if i == 0 || i == p.count() {
                SUCCESS
            } else {
                TEXT_DIM
            };
            paint.vline(px, inner.y_range(), (1., color));
            paint.rect_filled(
                Rect::from_center_size(pos2(px, inner.top() + 3.), vec2(8., 10.)),
                2,
                color,
            );
            if i < p.count() && x(p.edges[i + 1]) - px > 30. {
                paint.text(
                    pos2(px + 7., inner.top()),
                    Align2::LEFT_TOP,
                    format!("{:02}", i + 1),
                    FontId::monospace(11.),
                    TEXT,
                );
            }
        }
        if !p.beat
            && let Some(t) = playhead
        {
            let ratio = p.stretch.map_or_else(
                || 2f64.powf(p.pitch as f64 / 12.),
                |percent| 100. / f64::from(percent),
            );
            let span = p.edges[p.selected + 1] - p.edges[p.selected];
            let offset = match p.fit_steps {
                Some(steps) => f64::from(t) * span as f64 / f64::from(u32::from(steps) * STEP),
                None => t as f64 * 60. * p.source.rate() as f64 * ratio / (960. * bpm),
            };
            if offset >= 0. && offset < span as f64 {
                let dx = (right - left) * offset as f32 / span as f32;
                paint.vline(
                    if p.reverse { right - dx } else { left + dx },
                    inner.y_range(),
                    (2., SUCCESS),
                );
            }
        }
        if hovering {
            paint.rect_filled(rect, 6, BG.gamma_multiply(0.85));
            paint.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Add timeline range as a layer",
                FontId::proportional(15.),
                AQUA,
            );
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        let p = &mut self.patch;
        ui.horizontal_wrapped(|ui| {
            signal::section(ui, "MAPPING", AQUA);
            ui.selectable_value(&mut p.pitched, false, "Slices")
                .on_hover_text("One key per slice, starting at root. Unmapped steps are removed.");
            ui.selectable_value(&mut p.pitched, true, "Pitch map")
                .on_hover_text("Transpose the selected slice chromatically across the keyboard");
            p.prune();
            field(ui, "Root key", DragValue::new(&mut p.root).range(0..=112));
            ui.separator();
            field(
                ui,
                "Pitch",
                DragValue::new(&mut p.pitch)
                    .range(-24.0..=24.)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .suffix(" st"),
            );
            field(
                ui,
                "Gain",
                DragValue::new(&mut p.gain_db)
                    .range(-60.0..=12.)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .suffix(" dB"),
            );
            ui.checkbox(&mut p.reverse, "Reverse");
        });
        ui.horizontal_wrapped(|ui| {
            signal::section(ui, "ENVELOPE", AQUA);
            field(
                ui,
                "Fade in",
                DragValue::new(&mut p.attack_ms)
                    .range(0.0..=500.)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .suffix(" ms"),
            );
            field(
                ui,
                "Fade out",
                DragValue::new(&mut p.release_ms)
                    .range(0.0..=500.)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .suffix(" ms"),
            );
            ui.checkbox(&mut p.sustain, "Loop gate").on_hover_text(
                "Repeat until the next hit or MIDI note end. Region and pad auditions play once.",
            );
            ui.separator();
            ui.label(signal::hint(if p.pitched {
                "Pads transpose the selected slice"
            } else {
                "Pads select and play slices"
            }));
        });
    }

    fn pads(&mut self, ui: &mut Ui, height: f32) {
        let p = &mut self.patch;
        if !p.pitched {
            self.pad = p.selected as u8;
        }
        ui.horizontal_wrapped(|ui| {
            let w = cell_width(ui);
            for i in 0..PADS {
                let active = i < p.pad_count();
                let key = p.root + i as u8;
                let label = if active {
                    format!("{:02}\n{}", i + 1, note_name(key))
                } else {
                    "–".to_owned()
                };
                let selected = i == self.pad as usize;
                let button = Button::new(RichText::new(label).monospace().color(TEXT))
                    .selected(selected)
                    .stroke(Stroke::new(
                        if selected { 2. } else { 1. },
                        if active {
                            theme::rizz_gradient(i as f32 / 15.)
                        } else {
                            STROKE
                        },
                    ))
                    .min_size(vec2(w, height));
                if ui
                    .add_enabled(active, button)
                    .on_hover_text(format!("Play pad {} · MIDI key {key}", i + 1))
                    .clicked()
                {
                    self.pad = i as u8;
                    if !p.pitched {
                        p.selected = i;
                    }
                    if self.triggers.len() < 32 {
                        self.triggers.push((key, 127));
                    }
                }
            }
        });
    }

    fn output(&mut self, ui: &mut Ui, bpm: f64, compact: bool) {
        let p = &mut self.patch;
        ui.horizontal_wrapped(|ui| {
            if compact {
                for (tools, label) in [
                    (Tools::Cuts, "Cuts"),
                    (Tools::Sound, "Sound"),
                    (Tools::Timing, "Timing"),
                    (Tools::Grid, "Grid"),
                ] {
                    ui.selectable_value(&mut self.tools, tools, label);
                }
                ui.separator();
            }
            signal::section(ui, "OUTPUT", LILAC);
            ui.selectable_value(&mut p.beat, false, "Region")
                .on_hover_text(
                    "Render the selection at its natural tuned length or use Fit region",
                );
            ui.selectable_value(&mut p.beat, true, "Beat loop")
                .on_hover_text("Render one 4/4 bar. Each hit cuts off the previous one.");
            ui.separator();
            // Prepare fitted audio even when the Timing tools are hidden.
            if !p.beat
                && (p.fit_steps.is_some() || p.stretch.is_some())
                && let Some(audio) = &self.audio
            {
                match self.fit.prepare(audio, p, bpm) {
                    Ok(false) => {
                        ui.spinner();
                        ui.label(signal::hint("Preparing…"));
                    }
                    Ok(true) => {
                        signal::tag(ui, "READY", SUCCESS);
                        ui.label(signal::value(format!("{bpm:.1} BPM")));
                    }
                    Err(reason) => {
                        ui.colored_label(WARNING, reason);
                    }
                }
            } else {
                ui.label(signal::value(format!("{bpm:.1} BPM")));
            }
            if compact && self.tools != Tools::Grid {
                return;
            }
            ui.separator();
            ui.label(signal::hint("1/16 · Click to place"));
            ui.label(signal::value(format!("Pad {:02}", self.pad + 1)).color(AQUA));
            if ui
                .button("Fill")
                .on_hover_text("Play available pads in order across one bar")
                .clicked()
            {
                let count = p.pad_count();
                p.steps = [None; STEPS];
                for i in 0..count {
                    p.steps[i * STEPS / count] = Some(i as u8);
                }
                p.beat = true;
            }
            if ui.button("Clear grid").clicked() {
                p.steps = [None; STEPS];
            }
        });
    }

    fn grid(&mut self, ui: &mut Ui, playhead: Option<u32>, height: f32) {
        let p = &mut self.patch;
        ui.horizontal_wrapped(|ui| {
            let w = cell_width(ui);
            for (i, hit) in p.steps.iter_mut().enumerate() {
                let now = p.beat && playhead.is_some_and(|t| (t / STEP) as usize == i);
                let fill = hit.map_or(if (i / 4) % 2 == 0 { RAISED } else { PANEL }, |pad| {
                    theme::rizz_gradient(pad as f32 / 15.).gamma_multiply(0.5)
                });
                let label = hit.map_or_else(|| "·".into(), |pad| format!("{:02}", pad + 1));
                let step = i + 1;
                let button = Button::new(
                    RichText::new(format!("{step}\n{label}"))
                        .monospace()
                        .color(TEXT),
                )
                .fill(fill)
                .stroke(if now {
                    (2., SUCCESS)
                } else if i % 4 == 0 {
                    (1., TEXT_DIM)
                } else {
                    (1., STROKE)
                })
                .min_size(vec2(w, height));
                if ui
                    .add(button)
                    .on_hover_text(format!(
                        "Step {step} · click to assign pad {} or toggle it off",
                        self.pad + 1
                    ))
                    .clicked()
                {
                    *hit = (*hit != Some(self.pad)).then_some(self.pad);
                    p.beat = true;
                }
            }
        });
    }

    fn markers(&mut self, ui: &mut Ui) {
        let p = &mut self.patch;
        ui.horizontal_wrapped(|ui| {
            signal::section(ui, "FRAMES", AQUA);
            let count = p.count();
            let mut slice = p.selected + 1;
            field(ui, "Slice", DragValue::new(&mut slice).range(1..=count));
            p.selected = slice - 1;
            for (i, label) in [(p.selected, "Start"), (p.selected + 1, "End")] {
                let mut f = p.edges[i];
                field(
                    ui,
                    label,
                    DragValue::new(&mut f).range(0..=p.source.frames()),
                );
                p.move_edge(i, f);
            }
            field(
                ui,
                "Cursor",
                DragValue::new(&mut self.cursor).range(0..=p.source.frames()),
            );
            let can_split = count < PADS
                && self.cursor > p.edges[0]
                && self.cursor < p.edges[count]
                && !p.edges.contains(&self.cursor);
            if ui
                .add_enabled(can_split, Button::new("Add cut"))
                .on_hover_text("Split at the cursor")
                .on_disabled_hover_text(if count == PADS {
                    "All 16 slices are in use"
                } else {
                    "Place the cursor inside a slice"
                })
                .clicked()
            {
                p.split(self.cursor);
            }
            let start = p.edges[p.selected];
            let span = p.edges[p.selected + 1] - start;
            if ui
                .add_enabled(p.count() < PADS && span > 1, Button::new("Halve slice"))
                .on_hover_text(
                    "Split the selected slice at its midpoint and select the second half",
                )
                .on_disabled_hover_text("Requires a free pad and at least two frames")
                .clicked()
            {
                self.cursor = start + span / 2;
                p.split(self.cursor);
            }
            if ui
                .add_enabled(count > 1, Button::new("Remove cut"))
                .on_hover_text("Merge with the preceding slice, or the next for slice 1")
                .clicked()
            {
                let i = p.selected.max(1);
                p.edges.remove(i);
                p.selected = i - 1;
                p.prune();
            }
        });
        ui.horizontal_wrapped(|ui| {
            signal::section(ui, "AUTO CUT", AQUA);
            field(
                ui,
                "Sensitivity",
                DragValue::new(&mut self.sensitivity)
                    .range(0.0..=100.)
                    .suffix("%"),
            );
            if ui
                .button("Detect transients")
                .on_hover_text("Replace cuts inside the trimmed range; peaks at least 55 ms apart")
                .clicked()
                && let Some(audio) = &self.audio
            {
                p.cuts(audio.detect(
                    p.edges[0],
                    p.edges[p.count()],
                    p.source.rate(),
                    self.sensitivity,
                ));
            }
            ui.separator();
            field(
                ui,
                "Divisions",
                DragValue::new(&mut self.divisions).range(1..=16),
            );
            if ui.button("Even cuts").clicked() {
                p.divide(self.divisions);
            }
            ui.separator();
            if ui
                .button("Full sample")
                .on_hover_text("Remove all cuts and reset trim")
                .clicked()
            {
                p.edges = vec![0, p.source.frames()];
                p.prune();
            }
            if ui.add_enabled(self.worker.is_none(), Button::new("Slice to Drums"))
                .on_hover_text("Replace the drum draft and session bank with these slices. Undo in Drums restores the previous rack.")
                .clicked() {
                self.drum_request = true;
            }
        });
    }
}

fn field(ui: &mut Ui, label: &str, value: DragValue<'_>) {
    let id = ui.label(signal::field(label)).id;
    ui.add(value).labelled_by(id);
}

fn cell_width(ui: &mut Ui) -> f32 {
    ui.spacing_mut().item_spacing.x = 4.;
    ui.spacing_mut().button_padding.x = 2.;
    let columns = if ui.available_width() >= 668. {
        16.
    } else {
        8.
    };
    ((ui.available_width() + 4.) / columns).floor().max(36.) - 4.
}

fn note_name(key: u8) -> String {
    let name = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ][usize::from(key % 12)];
    format!("{name}{}", (key / 12) as i16 - 1)
}
