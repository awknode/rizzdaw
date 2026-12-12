//! A scratchpad, separate from both the saved pattern and its edit history.
use super::roll::{LILAC, MINT, NAMES, pitch};
use super::{BAR, MAX_BARS, MidiStudio, Note, Pattern, Scale, Tone};
use egui::{Align, Button, ComboBox, Frame, Layout, Rect, RichText, Sense, Slider, Ui, pos2, vec2};
use rizz_engine::compose::generate;
use rizz_ui::theme::tokens::*;
use serde_json::json;

const LIFT: [u8; 4] = [1, 5, 6, 4];

pub(super) struct Generator {
    pub(super) style: &'static str,
    root: u8,
    scale: &'static str,
    pub(super) tone: Tone,
    bars: usize,
    pub(super) degrees: [u8; MAX_BARS as usize],
    selected: usize,
    swing: u8,
}

impl Generator {
    pub(super) fn new(p: &Pattern) -> Self {
        Self {
            style: "chords",
            root: 60 + p.root,
            scale: if p.scale == Scale::Minor {
                "minor"
            } else {
                "major"
            },
            tone: p.tone,
            bars: if p.notes.is_empty() {
                4
            } else {
                p.bars as usize
            },
            degrees: std::array::from_fn(|i| LIFT[i % 4]),
            selected: 0,
            swing: 0,
        }
    }

    fn pattern(&self, style: &str, degrees: &[u8]) -> Result<Pattern, String> {
        Pattern::decode(&generate(&json!({
            "style":style, "root":self.root, "scale":self.scale, "tone":self.tone,
            "bars":degrees.len(), "progression":degrees, "swing":self.swing,
        }))?)
    }

    fn settings(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("GENERATE").strong().color(MINT).size(16.));
            ui.separator();
            for (name, style) in [("Chords", "chords"), ("Arpeggio", "arp"), ("Bass", "bass")] {
                ui.selectable_value(&mut self.style, style, name);
            }
            ui.separator();
            ui.label(match self.style {
                "arp" => "Play the chord one note at a time, up and back down.",
                "bass" => "Start an octave lower and leave space between beats.",
                _ => "Hold three notes together for each bar.",
            });
        });
        Frame::new()
            .fill(RAISED)
            .corner_radius(7)
            .inner_margin(8)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let key = ui.label("Key");
                    ComboBox::from_id_salt("tonic")
                        .width(62.)
                        .selected_text(pitch(self.root))
                        .show_ui(ui, |ui| {
                            for key in 24..=84 {
                                ui.selectable_value(&mut self.root, key, pitch(key));
                            }
                        })
                        .response
                        .labelled_by(key.id);
                    ui.selectable_value(&mut self.scale, "major", "Major");
                    ui.selectable_value(&mut self.scale, "minor", "Minor");
                    ui.separator();
                    let bars = ui.label("Bars");
                    ComboBox::from_id_salt("length")
                        .width(54.)
                        .selected_text(self.bars.to_string())
                        .show_ui(ui, |ui| {
                            for count in 1..=self.degrees.len() {
                                ui.selectable_value(&mut self.bars, count, count.to_string());
                            }
                        })
                        .response
                        .labelled_by(bars.id);
                    self.selected = self.selected.min(self.bars - 1);
                    ui.separator();
                    let tone = ui.label("Synth");
                    ComboBox::from_id_salt("tone")
                        .width(86.)
                        .selected_text(format!("{:?}", self.tone))
                        .show_ui(ui, |ui| {
                            for tone in [Tone::Silk, Tone::Prism, Tone::Hollow] {
                                ui.selectable_value(&mut self.tone, tone, format!("{tone:?}"));
                            }
                        })
                        .response
                        .labelled_by(tone.id);
                    ui.separator();
                    let swing = ui.label("Swing");
                    if self.style == "chords" {
                        ui.colored_label(TEXT_DIM, "Use Arpeggio or Bass");
                    } else {
                        ui.add(Slider::new(&mut self.swing, 0..=60).suffix("%"))
                            .labelled_by(swing.id)
                            .on_hover_text(
                                "Delay every other eighth note. Try 33% for a triplet feel.",
                            );
                    }
                });
            });
        ui.horizontal(|ui| {
            ui.label("Progression");
            for (label, cycle) in [
                ("Lift", LIFT),
                ("Drift", [6, 4, 1, 5]),
                ("Return", [1, 6, 2, 5]),
            ] {
                let degrees = std::array::from_fn(|i| cycle[i % 4]);
                if ui
                    .selectable_label(self.degrees == degrees, label)
                    .clicked()
                {
                    self.degrees = degrees;
                }
            }
            ui.separator();
            ui.label("Choose a bar to hear its chord, then try a new chord below.");
        });
    }

    fn progression(&mut self, ui: &mut Ui, chords: &Pattern) -> Option<[Note; 3]> {
        let triad = |degree: u8| {
            let offset = (degree as usize - 1) * 3;
            std::array::from_fn(|i| chords.notes[offset + i])
        };
        let mut audition = None;
        ui.horizontal(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let width = (ui.available_width() + gap) / self.bars as f32 - gap;
            ui.spacing_mut().button_padding.x = 1.;
            for (i, &degree) in self.degrees[..self.bars].iter().enumerate() {
                let chord = triad(degree);
                let title = format!("{:02}\n{}", i + 1, chord_name(chord));
                let active = self.selected == i;
                let button = Button::new(RichText::new(title).strong().color(if active {
                    BG
                } else {
                    LILAC
                }))
                .fill(if active { MINT } else { RAISED });
                if ui
                    .add_sized([width, 44.], button)
                    .on_hover_text(spell(chord))
                    .clicked()
                {
                    self.selected = i;
                    audition = Some(chord);
                }
            }
        });
        ui.horizontal(|ui| {
            ui.colored_label(MINT, format!("Bar {} chord", self.selected + 1));
            let current = &mut self.degrees[self.selected];
            for degree in 1..=7 {
                let chord = triad(degree);
                if ui
                    .selectable_value(current, degree, chord_name(chord))
                    .on_hover_text(spell(chord))
                    .clicked()
                {
                    audition = Some(chord);
                }
            }
            ui.separator();
            ui.monospace(spell(triad(*current)));
        });
        audition
    }
}

fn chord_name([r, third, fifth]: [Note; 3]) -> String {
    let suffix = match (third.key - r.key, fifth.key - r.key) {
        (3, 6) => "dim",
        (3, 7) => "m",
        _ => "",
    };
    format!("{}{suffix}", NAMES[r.key as usize % 12])
}

fn spell(chord: [Note; 3]) -> String {
    chord.map(|n| pitch(n.key)).join("  +  ")
}

fn preview(ui: &mut Ui, p: &Pattern, selected: usize) {
    let low = p.notes.iter().map(|n| n.key).min().unwrap_or(0);
    let high = p.notes.iter().map(|n| n.key).max().unwrap_or(low);
    let size = vec2(
        ui.available_width(),
        (ui.available_height() - 82.).clamp(90., 165.),
    );
    let (area, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 6., BG);
    let width = area.width() / p.bars as f32;
    let x = |tick: u32| area.left() + tick as f32 * width / BAR as f32;
    painter.rect_filled(
        Rect::from_min_size(
            pos2(area.left() + selected as f32 * width, area.top()),
            vec2(width, area.height()),
        ),
        6.,
        MINT.gamma_multiply(0.09),
    );
    for beat in 1..4 * p.bars {
        let color = if beat % 4 == 0 { TEXT_DIM } else { STROKE };
        painter.vline(x(beat * BAR / 4), area.y_range(), (1., color));
    }
    let height = (area.height() - 16.) / (high - low + 1) as f32;
    for n in &p.notes {
        let y = area.top() + 8. + height * ((high - n.key) as f32 + 0.5);
        let left = x(n.start) + 1.;
        let right = x(n.start + n.duration).max(left + 1.5);
        let color = if (n.start / BAR) as usize == selected {
            MINT
        } else {
            LILAC
        };
        let h = (height * 0.95).clamp(2., 16.);
        let rect = Rect::from_min_max(pos2(left, y - h / 2.), pos2(right, y + h / 2.));
        painter.rect_filled(rect, 3., color);
        if rect.width() > 32. && h >= 9. {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                pitch(n.key),
                egui::FontId::monospace(10.),
                BG,
            );
        }
        if response.hover_pos().is_some_and(|pos| rect.contains(pos)) {
            response.clone().on_hover_text(format!(
                "{}  ·  Bar {}  ·  Velocity {}",
                pitch(n.key),
                n.start / BAR + 1,
                n.velocity
            ));
        }
    }
    ui.horizontal(|ui| {
        ui.colored_label(MINT, format!("{} notes", p.notes.len()));
        ui.monospace(format!("{} – {}", pitch(low), pitch(high)));
        ui.separator();
        ui.colored_label(
            TEXT_DIM,
            "Studio playback uses the current roll until you apply these notes.",
        );
    });
}

impl MidiStudio {
    pub(super) fn generator_panel(&mut self, ui: &mut Ui) {
        let Some(mut g) = self.generator.take() else {
            return;
        };
        ui.spacing_mut().item_spacing = vec2(6., 7.);
        g.settings(ui);
        // Ask the same engine for the seven choices, including minor and diminished voicings.
        let next = g
            .pattern("chords", &[1, 2, 3, 4, 5, 6, 7])
            .and_then(|palette| {
                if palette.notes.len() != 21 {
                    return Err("Expected seven triads".into());
                }
                if let Some(chord) = g.progression(ui, &palette) {
                    for n in chord {
                        self.trigger(n.key, n.velocity);
                    }
                }
                g.pattern(g.style, &g.degrees[..g.bars])
            });
        match &next {
            Ok(p) => preview(ui, p, g.selected),
            Err(e) => {
                ui.colored_label(WARNING, e);
            }
        }
        let mut cancel = false;
        let mut apply = false;
        ui.horizontal(|ui| {
            ui.label("Changes the piano roll only. Undo restores the full pattern.");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let count = self.pattern.notes.len();
                let (label, color) = match count {
                    0 => ("Create pattern".into(), MINT),
                    1 => ("Replace 1 note".into(), WARNING),
                    _ => (format!("Replace {count} notes"), WARNING),
                };
                let button = Button::new(RichText::new(label).color(BG).strong())
                    .fill(color)
                    .min_size(vec2(136., 30.));
                apply = ui
                    .add_enabled(
                        next.as_ref().is_ok_and(|p| p != &self.pattern) && !self.recording(),
                        button,
                    )
                    .clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if apply && let Ok(p) = next {
            let old = std::mem::replace(&mut self.pattern, p);
            self.checkpoint(old);
            self.focus_notes();
        } else if !cancel {
            self.generator = Some(g);
        }
    }
}
