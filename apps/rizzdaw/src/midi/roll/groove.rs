//! A transient edit session, never serialized. Studio auditions the exact candidate
//! painted here; only Commit swaps it into the normal undoable pattern.
use super::{
    BAR, LILAC, MAX_NOTES, MINT, MidiStudio, NAMES, Note, Pattern, STEPS, Scale, nearest, pitch,
};
use egui::{Button, ComboBox, DragValue, RichText, Ui};
use rizz_ui::theme::tokens::{BG, TEXT_DIM, WARNING};
#[cfg(test)]
mod tests;
mod transform;
use transform::{Scope, Settings, Tool};

pub(in crate::midi) struct Edit {
    settings: Settings,
    pub(super) candidate: Result<Pattern, &'static str>,
    generation: u64,
}

impl Edit {
    fn new(pattern: &Pattern, anchor: usize) -> Self {
        let settings = Settings::new(pattern, anchor);
        Self {
            settings,
            candidate: settings.apply(pattern),
            generation: 0,
        }
    }

    fn refresh(&mut self, pattern: &Pattern, settings: Settings) {
        if self.settings != settings {
            self.settings = settings;
            self.candidate = settings.apply(pattern);
            self.generation = self.generation.wrapping_add(1);
        }
    }
}

fn select<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    options: &[(T, &str)],
    width: f32,
) {
    let text = options
        .iter()
        .find(|(item, _)| item == value)
        .map_or("", |item| item.1);
    let caption = ui.colored_label(TEXT_DIM, label);
    ComboBox::from_id_salt(label)
        .width(width)
        .selected_text(text)
        .show_ui(ui, |ui| {
            for &(item, name) in options {
                ui.selectable_value(value, item, name);
            }
        })
        .response
        .labelled_by(caption.id);
}

fn number<T: egui::emath::Numeric>(
    ui: &mut Ui,
    title: &str,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
) {
    let caption = ui.colored_label(TEXT_DIM, title);
    ui.add(DragValue::new(value).range(range))
        .labelled_by(caption.id);
}

impl Settings {
    fn controls(&mut self, ui: &mut Ui, p: &Pattern) {
        use Tool::*;
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(MINT, RichText::new("Groove").strong());
            select(
                ui,
                "Tool",
                &mut self.tool,
                &[
                    (Pocket, "Pocket"),
                    (Swing, "Swing"),
                    (Humanize, "Humanize"),
                    (Timing, "Timing"),
                    (Velocity, "Velocity ramp"),
                    (Probability, "Probability"),
                    (Repeats, "Repeats"),
                    (Ghost, "Ghost notes"),
                    (ScaleFit, "Fit scale"),
                    (Chord, "Chords"),
                    (Inversion, "Inversion"),
                    (Strum, "Strum"),
                    (Arp, "Arpeggio"),
                ],
                118.,
            );
            select(
                ui,
                "Scope",
                &mut self.scope,
                &[
                    (Scope::All, "All notes"),
                    (Scope::Note, "One note"),
                    (Scope::Pitch, "Same pitch"),
                    (Scope::Onset, "Same start"),
                    (Scope::Bar, "Same bar"),
                ],
                105.,
            );
            if self.scope != Scope::All {
                let mut anchor = self.anchor + 1;
                number(ui, "Note #", &mut anchor, 1..=p.notes.len());
                self.anchor = anchor - 1;
                let n = p.notes[self.anchor];
                ui.monospace(format!(
                    "{} · tick {} · vel {}",
                    pitch(n.key),
                    n.start,
                    n.velocity
                ));
            }
        });
        ui.horizontal_wrapped(|ui| {
            if matches!(self.tool, Pocket | Swing | Ghost | Arp) {
                select(ui, "Division", &mut self.step, &STEPS, 76.);
            }
            if matches!(self.tool, Swing | Pocket) {
                number(ui, "Swing %", &mut self.swing, 50..=75);
                number(ui, "Snap %", &mut self.strength, 0..=100);
            }
            if self.tool == Pocket {
                number(ui, "Beat accent", &mut self.accent, -48..=48);
            }
            if matches!(self.tool, Pocket | Humanize) {
                number(ui, "± ticks", &mut self.jitter, 0..=120);
                number(ui, "± velocity", &mut self.dynamics, 0..=48);
            }
            match self.tool {
                Timing => number(ui, "Shift ticks", &mut self.shift, -960..=960),
                Velocity => {
                    number(ui, "First velocity", &mut self.from, 1..=127);
                    number(ui, "Last velocity", &mut self.to, 1..=127);
                }
                Probability => number(ui, "Keep %", &mut self.chance, 0..=100),
                Ghost => number(ui, "Pickup level %", &mut self.ghost_level, 1..=90),
                Repeats => number(ui, "Hits", &mut self.count, 2..=16),
                Strum => number(ui, "Spacing ticks", &mut self.spacing, 1..=240),
                ScaleFit | Chord => {
                    let roots: Vec<_> = NAMES
                        .iter()
                        .enumerate()
                        .map(|(i, &name)| (i as u8, name))
                        .collect();
                    select(ui, "Root", &mut self.root, &roots, 54.);
                    select(
                        ui,
                        "Scale",
                        &mut self.scale,
                        &[
                            (Scale::Major, "Major"),
                            (Scale::Minor, "Minor"),
                            (Scale::Dorian, "Dorian"),
                            (Scale::Pentatonic, "Pentatonic"),
                        ],
                        110.,
                    );
                    if self.tool == Chord {
                        ui.checkbox(&mut self.seventh, "Seventh");
                        number(ui, "Inversion", &mut self.inversion, 0..=2);
                    }
                }
                _ => (),
            }
            if matches!(self.tool, Repeats | Timing | Arp) {
                number(
                    ui,
                    "Gate %",
                    &mut self.gate,
                    1..=if self.tool == Timing { 200 } else { 100 },
                );
            }
            if matches!(self.tool, Inversion | Strum | Arp) {
                select(
                    ui,
                    "Direction",
                    &mut self.down,
                    &[(false, "Up"), (true, "Down")],
                    76.,
                );
            }
            if matches!(self.tool, Pocket | Humanize | Probability) {
                ui.checkbox(&mut self.grouped, "Link starts").on_hover_text(
                    "Notes starting together share chance and timing; dynamics stay independent",
                );
                number(ui, "Seed", &mut self.seed, 0..=u16::MAX);
                if ui.button("Reroll").clicked() {
                    self.seed = self.seed.wrapping_add(1);
                }
            }
        });
    }

    fn hint(self) -> &'static str {
        use Tool::*;
        match self.tool {
            Pocket => "Swing + beat accents + humanization",
            Swing => "50% straight · delay alternate divisions",
            Probability => "Commit removes skipped notes · fixed each loop",
            Repeats => "Split each note within its original length",
            Timing => "Shift and scale lengths · 960 ticks per beat",
            Humanize => "Seeded timing and velocity drift",
            Velocity => "Ramp by start time · one onset uses first velocity",
            Ghost => "Soft pickup one division earlier where space permits",
            ScaleFit => "Nearest scale degree · ties go lower",
            Chord => "Build from single notes · stacked scale thirds",
            Inversion => "Move the outer voice one octave",
            Strum => "Spread simultaneous starts · keep note ends",
            Arp => "Cycle simultaneous pitches over longest gate",
        }
    }
}

impl MidiStudio {
    pub(crate) fn groove_generation(&self) -> Option<u64> {
        self.groove.as_ref().map(|edit| edit.generation)
    }

    pub(crate) fn groove_preview(&self) -> Result<Option<Self>, String> {
        self.groove
            .as_ref()
            .map(|edit| {
                let pattern = edit.candidate.clone().map_err(String::from)?;
                Ok(Self {
                    pattern,
                    ..Self::default()
                })
            })
            .transpose()
    }

    pub(super) fn groove_button(&mut self, ui: &mut Ui) {
        if ui
            .add_enabled(
                !self.pattern.notes.is_empty() && self.keys_ready() && !self.recording(),
                Button::new(RichText::new("Groove").strong().color(BG)).fill(LILAC),
            )
            .on_hover_text("Preview swing, humanization, probability, repeats, chords and more")
            .on_disabled_hover_text("Add notes and finish recording to edit the groove")
            .clicked()
        {
            self.groove = Some(Edit::new(
                &self.pattern,
                self.view
                    .selected
                    .unwrap_or(0)
                    .min(self.pattern.notes.len() - 1),
            ));
        }
    }

    fn commit_groove(&mut self) {
        if !self.recording()
            && self.view.drag.is_none()
            && let Some(Edit {
                candidate: Ok(pattern),
                ..
            }) = self.groove.take()
        {
            let before = std::mem::replace(&mut self.pattern, pattern);
            self.checkpoint(before);
            self.view.selected = None;
        }
    }

    pub(super) fn groove_panel(&mut self, ui: &mut Ui, head: Option<u32>) {
        let Some(edit) = &mut self.groove else { return };
        let mut settings = edit.settings;
        settings.controls(ui, &self.pattern);
        edit.refresh(&self.pattern, settings);
        let mut commit = false;
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            let changed = edit.candidate.as_ref().is_ok_and(|p| p != &self.pattern);
            commit = ui
                .add_enabled(
                    changed,
                    Button::new(RichText::new("Commit groove").strong().color(BG)).fill(MINT),
                )
                .on_hover_text("Apply to piano roll draft as one undoable edit")
                .clicked();
            cancel = ui.button("Cancel").clicked();
            match &edit.candidate {
                Ok(p) if changed => {
                    ui.colored_label(
                        MINT,
                        format!("{} → {} notes", self.pattern.notes.len(), p.notes.len()),
                    );
                }
                Ok(_) => {
                    ui.label("No change");
                }
                Err(reason) => {
                    ui.colored_label(WARNING, *reason);
                }
            }
            ui.label(settings.hint());
        });
        if cancel {
            self.groove = None;
            return;
        }
        if commit {
            self.commit_groove();
            return;
        }
        ui.horizontal_wrapped(|ui| {
            self.pages(ui, true);
            ui.colored_label(TEXT_DIM, "Outlines: original · Preview to listen");
        });
        self.canvas(ui, head, false, false);
    }
}
