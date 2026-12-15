//! Non-destructive step projection over the v1 note list. Exact gate ticks
//! survive a read even when no whole percentage represents them.
use super::{BAR, MidiStudio, Note, Pattern, roll::pitch};

#[derive(Clone, Copy)]
struct Cell {
    on: bool,
    key: u8,
    ticks: u32,
    base: u8,
    accent: bool,
    chance: u8,
}

impl Cell {
    fn velocity(self) -> u8 {
        (self.base + if self.accent { 30 } else { 0 }).min(127)
    }
    fn gate(&mut self, width: u32, percent: u32) {
        self.ticks = ((width * percent + 50) / 100).clamp(1, width);
    }
    fn plays(self, index: usize, seed: u32) -> bool {
        // Independent deterministic draws: changing one cell never rerolls its neighbours.
        let mut x = seed.wrapping_add((index as u32 + 1).wrapping_mul(0x9e3779b9));
        x = (x ^ (x >> 16)).wrapping_mul(0x7feb352d);
        x = (x ^ (x >> 15)).wrapping_mul(0x846ca68b);
        self.on && (x ^ (x >> 16)) % 100 < u32::from(self.chance)
    }
}

pub(super) struct Sequence {
    original: Pattern,
    revision: u64,
    width: u32,
    cells: Vec<Cell>,
    // Keep source indices to preserve order, polyphony and off-grid notes.
    owners: Vec<Option<usize>>,
    selected: usize,
    seed: u32,
}

impl Sequence {
    fn read(studio: &MidiStudio, count: usize) -> Self {
        let original = studio.pattern.clone();
        let width = original.bars * BAR / count as u32;
        let blank = Cell {
            on: false,
            key: 60 + original.root,
            ticks: width,
            base: 96,
            accent: false,
            chance: 100,
        };
        let mut cells = vec![blank; count];
        let mut owners = vec![None; count];
        for (i, n) in original.notes.iter().enumerate() {
            let j = (n.start / width) as usize;
            if !n.start.is_multiple_of(width)
                || n.duration > width
                || owners[j].is_some()
                || !original.in_scale(n.key)
            {
                continue;
            }
            // v1 stores only rendered velocity. Canonicalize the default accent.
            let accent = n.velocity == 126;
            cells[j] = Cell {
                on: true,
                key: n.key,
                ticks: n.duration,
                base: if accent { 96 } else { n.velocity },
                accent,
                chance: 100,
            };
            owners[j] = Some(i);
        }
        Self {
            original,
            revision: studio.revision(),
            width,
            cells,
            owners,
            selected: 0,
            seed: 0,
        }
    }

    fn render(&self) -> Result<Pattern, &'static str> {
        let mut notes: Vec<_> = self.original.notes.iter().copied().map(Some).collect();
        for (i, &cell) in self.cells.iter().enumerate() {
            if !self.original.in_scale(cell.key)
                || cell.ticks == 0
                || cell.ticks > self.width
                || cell.chance > 100
            {
                return Err("Check step pitch, gate and probability");
            }
            let value = cell.plays(i, self.seed).then(|| Note {
                key: cell.key,
                start: i as u32 * self.width,
                duration: cell.ticks,
                velocity: cell.velocity(),
            });
            if let Some(owner) = self.owners[i] {
                notes[owner] = value;
            } else if value.is_some() {
                notes.push(value);
            }
        }
        let mut result = self.original.clone();
        result.notes = notes.into_iter().flatten().collect();
        result
            .valid()
            .then_some(result)
            .ok_or("Too many notes for this clip")
    }

    fn commit(&self, studio: &mut MidiStudio) -> Result<(), &'static str> {
        if studio.recording()
            || studio.editor_inactive
            || !studio.keys_ready()
            || studio.revision() != self.revision
            || studio.pattern != self.original
        {
            return Err("Clip changed · reload the steps");
        }
        let next = self.render()?;
        let before = std::mem::replace(&mut studio.pattern, next);
        studio.checkpoint(before);
        studio.focus_notes();
        Ok(())
    }
}

impl MidiStudio {
    // The egui context outlives project replacement. Keep pending edits with
    // their editor even when two projects share a revision and notes.
    fn resume_steps(&mut self) -> Sequence {
        self.step_draft
            .take()
            .filter(|s| s.revision == self.revision() && s.original == self.pattern)
            .unwrap_or_else(|| Sequence::read(self, 16))
    }

    pub(super) fn steps_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Steps", |ui| {
            ui.set_width(306.);
            let mut seq = self.resume_steps();
            ui.label("Steps across clip · switching size reloads notes");
            ui.horizontal(|ui| {
                for count in [16, 32, 64] {
                    if ui
                        .selectable_label(seq.cells.len() == count, count.to_string())
                        .clicked()
                    {
                        seq = Sequence::read(self, count);
                    }
                }
            });
            let untouched = seq.original.notes.len() - seq.owners.iter().flatten().count();
            if untouched > 0 {
                ui.label(format!(
                    "{untouched} other notes kept · first short in-key note per step editable"
                ));
            }
            egui::Grid::new("step cells")
                .spacing([3., 3.])
                .show(ui, |ui| {
                    for (i, c) in seq.cells.iter().enumerate() {
                        let label = if c.on {
                            pitch(c.key)
                        } else {
                            format!("·{}", i + 1)
                        };
                        if ui.selectable_label(i == seq.selected, label).clicked() {
                            seq.selected = i;
                        }
                        if i % 8 == 7 {
                            ui.end_row();
                        }
                    }
                });
            let i = seq.selected;
            let c = &mut seq.cells[i];
            ui.horizontal(|ui| {
                ui.checkbox(&mut c.on, format!("Step {}", i + 1));
                egui::ComboBox::from_label("Pitch")
                    .selected_text(pitch(c.key))
                    .show_ui(ui, |ui| {
                        for k in (0..128).filter(|&k| seq.original.in_scale(k)) {
                            ui.selectable_value(&mut c.key, k, pitch(k));
                        }
                    });
            });
            let mut gate = ((c.ticks * 100 + seq.width / 2) / seq.width).max(1);
            if ui
                .add(egui::Slider::new(&mut gate, 1..=100).text("Gate %"))
                .changed()
            {
                c.gate(seq.width, gate);
            }
            ui.add(egui::Slider::new(&mut c.base, 1..=127).text("Velocity"));
            ui.checkbox(&mut c.accent, "Accent +30");
            ui.add(egui::Slider::new(&mut c.chance, 0..=100).text("Probability %"));
            if ui.button("Reroll").clicked() {
                seq.seed = seq.seed.wrapping_add(1);
            }
            ui.label(format!(
                "{} · {} ticks · velocity {}",
                if c.plays(i, seq.seed) { "Hit" } else { "Rest" },
                c.ticks,
                c.velocity()
            ));
            ui.label("Apply writes this draw as notes. Slide requires pattern v2.");
            let preview = seq.render();
            match &preview {
                Ok(p) => {
                    ui.label(format!("{} notes after apply", p.notes.len()));
                }
                Err(e) => {
                    ui.label(*e);
                }
            }
            let mut close = false;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        preview.is_ok_and(|p| p != self.pattern),
                        egui::Button::new("Apply steps"),
                    )
                    .clicked()
                {
                    match seq.commit(self) {
                        Ok(()) => close = true,
                        Err(e) => self.message = e.into(),
                    }
                }
                close |= ui.button("Cancel").clicked();
            });
            if close {
                ui.close();
            } else {
                self.step_draft = Some(seq);
            }
        });
    }
}

#[cfg(test)]
mod tests;
