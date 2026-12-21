//! A scratchpad, separate from both the saved pattern and its edit history.
use super::roll::{NAMES, pitch};
use super::{BAR, MAX_BARS, MidiStudio, Note, Pattern, Scale, Tone};
use egui::{Align, Button, ComboBox, Layout, Margin, Rect, Sense, Slider, Ui, pos2, vec2};
use rizz_engine::compose::generate;
use rizz_ui::theme::{
    signal::{self, AQUA, LILAC},
    tokens::*,
};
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
            ui.label(signal::title("Pattern generator"));
            ui.separator();
            for (name, style) in [("Chords", "chords"), ("Arpeggio", "arp"), ("Bass", "bass")] {
                ui.selectable_value(&mut self.style, style, name);
            }
            ui.separator();
            ui.label(signal::hint(match self.style {
                "arp" => "Climb and descend in eighth notes.",
                "bass" => "Start an octave down and accent the offbeats.",
                _ => "Hold one three-note chord per bar.",
            }));
        });
        signal::inset()
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_width(ui.available_width());
                    let key = ui.label(signal::field("Root"));
                    ComboBox::from_id_salt("tonic")
                        .width(62.)
                        .selected_text(signal::value(pitch(self.root)))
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
                    let bars = ui.label(signal::field("Bars"));
                    ComboBox::from_id_salt("length")
                        .width(54.)
                        .selected_text(signal::value(self.bars.to_string()))
                        .show_ui(ui, |ui| {
                            for count in 1..=self.degrees.len() {
                                ui.selectable_value(&mut self.bars, count, count.to_string());
                            }
                        })
                        .response
                        .labelled_by(bars.id);
                    self.selected = self.selected.min(self.bars - 1);
                    ui.separator();
                    let tone = ui.label(signal::field("Voice"));
                    ComboBox::from_id_salt("tone")
                        .width(86.)
                        .selected_text(format!("{:?}", self.tone))
                        .show_ui(ui, |ui| {
                            for tone in Tone::presets() {
                                ui.selectable_value(&mut self.tone, tone, format!("{tone:?}"));
                            }
                        })
                        .response
                        .labelled_by(tone.id);
                    ui.separator();
                    let swing = ui.label(signal::field("Swing"));
                    if self.style == "chords" {
                        ui.label(signal::hint("Arpeggio or Bass only"));
                    } else {
                        ui.add(Slider::new(&mut self.swing, 0..=60).suffix("%"))
                            .labelled_by(swing.id)
                            .on_hover_text(
                                "Delay every other eighth note. Try 33% for a triplet feel.",
                            );
                    }
                });
            });
    }

    fn progression(&mut self, ui: &mut Ui, chords: &Pattern) -> Option<[Note; 3]> {
        let triad = |degree: u8| {
            let offset = (degree as usize - 1) * 3;
            std::array::from_fn(|i| chords.notes[offset + i])
        };
        ui.horizontal(|ui| {
            signal::section(ui, "PROGRESSION", AQUA);
            for (label, cycle) in [
                ("Lift", LIFT),
                ("Drift", [6, 4, 1, 5]),
                ("Return", [1, 6, 2, 5]),
            ] {
                let degrees = std::array::from_fn(|i| cycle[i % 4]);
                if ui
                    .selectable_label(self.degrees == degrees, label)
                    .on_hover_text(format!(
                        "Repeat {}",
                        cycle.map(|d| chord_name(triad(d))).join(" · ")
                    ))
                    .clicked()
                {
                    self.degrees = degrees;
                }
            }
            ui.separator();
            ui.label(signal::hint(
                "Select a bar to hear its chord. Choose a new chord below.",
            ));
        });
        let mut audition = None;
        // Keep the chord buttons usable in long patterns without widening
        // the editor. Short patterns still fill the strip in one row.
        let width = ((ui.available_width() + GRID) / self.bars as f32 - GRID).max(46.);
        egui::ScrollArea::horizontal()
            .id_salt("chord-strip")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GRID;
                    ui.spacing_mut().button_padding.x = 1.;
                    for (i, &degree) in self.degrees[..self.bars].iter().enumerate() {
                        let chord = triad(degree);
                        let active = self.selected == i;
                        let mut title = egui::text::LayoutJob::default();
                        for part in [
                            signal::value(format!("{:02}\n", i + 1)).color(if active {
                                BG
                            } else {
                                TEXT_DIM
                            }),
                            signal::field(chord_name(chord)).color(if active { BG } else { TEXT }),
                        ] {
                            part.append_to(
                                &mut title,
                                ui.style(),
                                egui::FontSelection::Default,
                                Align::Center,
                            );
                        }
                        let button = Button::new(title).selected(active).fill(if active {
                            AQUA
                        } else {
                            RAISED
                        });
                        if ui
                            .add_sized([width, 40.], button)
                            .on_hover_text(spell(chord))
                            .clicked()
                        {
                            self.selected = i;
                            audition = Some(chord);
                        }
                    }
                })
            });
        ui.horizontal(|ui| {
            ui.label(signal::field(format!("Bar {:02} chord", self.selected + 1)).color(AQUA));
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
            ui.label(signal::value(spell(triad(*current))));
            let next = self.selected + 1;
            if ui
                .add_enabled(next < self.bars, Button::new("Copy to next bar"))
                .on_hover_text("Replace the next chord and move there to hear it")
                .clicked()
            {
                let degree = *current;
                self.degrees[next] = degree;
                self.selected = next;
                audition = Some(triad(degree));
            }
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
    ui.horizontal(|ui| {
        signal::section(ui, "PREVIEW", AQUA);
        ui.label(signal::value(p.notes.len().to_string()));
        ui.label(signal::hint("notes"));
        ui.separator();
        ui.label(signal::value(format!("{} – {}", pitch(low), pitch(high))));
        ui.separator();
        ui.label(signal::hint(
            "Studio plays the current roll until you apply this pattern.",
        ));
    });
    let size = vec2(
        ui.available_width(),
        (ui.available_height() - 36.).clamp(64., 180.),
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
        AQUA.gamma_multiply(0.09),
    );
    for beat in 1..4 * p.bars {
        let color = if beat % 4 == 0 {
            lerp_color(STROKE, TEXT_DIM, 0.45)
        } else {
            STROKE
        };
        painter.vline(x(beat * BAR / 4), area.y_range(), (1., color));
    }
    let height = (area.height() - 16.) / (high - low + 1) as f32;
    for n in &p.notes {
        let y = area.top() + 8. + height * ((high - n.key) as f32 + 0.5);
        let left = x(n.start) + 1.;
        let right = x(n.start + n.duration).max(left + 1.5);
        let color = if (n.start / BAR) as usize == selected {
            AQUA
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
}

impl MidiStudio {
    pub(super) fn generator_panel(&mut self, ui: &mut Ui) {
        let Some(mut g) = self.generator.take() else {
            return;
        };
        ui.spacing_mut().item_spacing = vec2(6., GRID);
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
            signal::section(ui, "PIANO ROLL", LILAC);
            if next.as_ref() == Ok(&self.pattern) {
                ui.label(signal::hint("This pattern already matches the roll."));
            } else {
                ui.label(signal::hint(
                    "Only the roll changes. Undo restores the full pattern.",
                ));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let count = self.pattern.notes.len();
                let (label, color) = match count {
                    0 => ("Create pattern".into(), LILAC),
                    1 => ("Replace 1 note".into(), WARNING),
                    _ => (format!("Replace {count} notes"), WARNING),
                };
                let button = signal::primary(&label, color).min_size(vec2(148., 28.));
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

#[test]
fn copy_advances_and_auditions_only_in_the_draft() {
    use egui_kittest::{
        Harness,
        kittest::{NodeT, Queryable},
    };

    let mut studio = MidiStudio::default();
    let before = studio.save();
    studio.generator = Some(Generator::new(&studio.pattern));
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(vec2(840., 320.))
        .build_ui_state(|ui, s: &mut MidiStudio| s.ui(ui, 120., None), studio);
    h.get_by_label("03\nAm").click();
    h.run();
    let audition = h.state_mut().take_triggers();
    assert_eq!(audition.len(), 3);
    h.get_by_label("Copy to next bar").click();
    h.run();
    assert_eq!(h.state_mut().take_triggers(), audition);
    assert_eq!(h.state().generator.as_ref().unwrap().selected, 3);
    assert!(
        h.get_by_label("Copy to next bar")
            .accesskit_node()
            .is_disabled()
    );
    assert_eq!(h.state().save(), before);
    assert_eq!(h.state().revision(), 0);
    let apply = h.get_by_label("Create pattern");
    assert!(apply.rect().bottom() <= 320. && apply.rect().right() <= 840.);
    apply.click();
    h.run();
    let spec = json!({"style":"chords", "progression":[1,5,6,6]});
    assert_eq!(h.state().save(), generate(&spec).unwrap());
    assert_eq!(h.state().revision(), 1);
}
