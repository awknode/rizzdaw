use super::{Drums, grid::HEADER};
use egui::{Align, Button, DragValue, Layout, Ui, vec2};
use rizz_engine::rack::Groove;

impl Drums {
    pub(super) fn clamp_selection(&mut self) {
        self.row = self.row.min(self.rack.pads.len() - 1);
        self.step = self.step.min(self.rack.steps() - 1);
    }

    pub(super) fn bank(&self) -> usize {
        self.row / 4 * 4
    }

    pub(super) fn pages(&mut self, ui: &mut Ui, width: f32) {
        ui.allocate_ui_with_layout(
            vec2(width, HEADER),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().interact_size.y = 18.;
                ui.spacing_mut().button_padding = vec2(3., 0.);
                let bank = self.bank();
                if ui
                    .add_enabled(
                        self.rack.pads.len() > 4,
                        Button::new(format!(
                            "Pads {}–{} ›",
                            bank + 1,
                            (bank + 4).min(self.rack.pads.len())
                        )),
                    )
                    .on_hover_text("Next pad bank")
                    .clicked()
                {
                    self.row = if bank + 4 >= self.rack.pads.len() {
                        0
                    } else {
                        bank + 4
                    };
                }
                let bars = self.rack.bars() as usize;
                if ui
                    .add_enabled(
                        bars > 1,
                        Button::new(format!("Bar {}/{} ›", self.step / 16 + 1, bars)),
                    )
                    .on_hover_text("Next page of 16 steps")
                    .clicked()
                {
                    self.step = (self.step + 16) % self.rack.steps();
                }
            },
        );
    }

    fn promote(&mut self) {
        if self.rack.version == 1 {
            self.rack.version = 2;
            self.rack.length = 16;
        }
    }

    pub(super) fn expression(&mut self, ui: &mut Ui) {
        let expr = &mut self.rack.pads[self.row].expression[self.step / 16];
        let before = *expr;
        let col = self.step % 16;
        ui.horizontal(|ui| {
            ui.label("Chance");
            ui.add(
                DragValue::new(&mut expr.probability[col])
                    .range(0..=100)
                    .suffix("%"),
            )
            .accessible_name("Step probability");
            ui.label("Ratchets");
            ui.add(
                DragValue::new(&mut expr.ratchets[col])
                    .range(1..=4)
                    .speed(0.1),
            )
            .accessible_name("Step ratchets");
            ui.label("Shift");
            ui.add(
                DragValue::new(&mut expr.shift[col])
                    .range(-45..=45)
                    .suffix("%"),
            )
            .accessible_name("Step microtiming")
            .on_hover_text("Earlier (−) or later (+) by a fraction of one step");
        });
        ui.horizontal(|ui| {
            ui.label("Pitch");
            ui.add(
                DragValue::new(&mut expr.pitch[col])
                    .range(-12..=12)
                    .suffix(" st"),
            )
            .accessible_name("Step pitch");
            ui.label("Pan");
            ui.add(
                DragValue::new(&mut expr.pan[col])
                    .range(-100..=100)
                    .suffix("%"),
            )
            .accessible_name("Step pan");
        });
        if *expr != before {
            self.promote();
        }
    }

    pub(super) fn rhythm(&mut self, ui: &mut Ui, status: &mut String) {
        ui.spacing_mut().interact_size.y = 23.;
        ui.spacing_mut().item_spacing = vec2(5., 4.);
        ui.horizontal(|ui| {
            ui.strong("Pattern");
            let mut steps = self.rack.steps();
            for length in [16, 32, 64] {
                ui.selectable_value(&mut steps, length, format!("{length} steps"))
                    .on_hover_text("Extend by repeating · Shorten to trim · Undo beat to restore");
            }
            ui.label("Pads");
            let mut count = self.rack.pads.len();
            ui.add(DragValue::new(&mut count).speed(0.15).range(4..=16))
                .accessible_name("Pad count")
                .on_hover_text("Drag or type · Removing lanes can be undone");
            if steps != self.rack.steps() || count != self.rack.pads.len() {
                if let Err(e) = self.rack.resize(count, steps) {
                    *status = e;
                }
                self.clamp_selection();
            }
        });
        let before = self.rack.clone();
        ui.horizontal(|ui| {
            ui.label("Feel");
            for groove in [
                Groove::Straight,
                Groove::Shuffle,
                Groove::Push,
                Groove::Pocket,
            ] {
                ui.selectable_value(&mut self.rack.groove, groove, format!("{groove:?}"));
            }
        });
        ui.horizontal(|ui| {
            ui.label("Humanize");
            ui.add(
                DragValue::new(&mut self.rack.humanize)
                    .range(0..=100)
                    .suffix("%"),
            )
            .accessible_name("Humanize")
            .on_hover_text("At 100%, vary timing by ±10% and velocity by ±10");
            ui.label("Seed");
            ui.add(DragValue::new(&mut self.rack.seed))
                .accessible_name("Rhythm seed")
                .on_hover_text("Change probability and humanization draws");
        });
        ui.separator();
        let steps = self.rack.steps();
        let pad = &mut self.rack.pads[self.row];
        ui.horizontal(|ui| {
            ui.strong(format!("Pad {}", self.row + 1));
            ui.toggle_value(&mut pad.mute, "Mute");
            ui.toggle_value(&mut pad.solo, "Solo");
            ui.label("Cycle");
            ui.add(DragValue::new(&mut pad.cycle).range(0..=steps).speed(0.2))
                .accessible_name("Lane cycle")
                .on_hover_text("Loop the first N steps across all bars · 0 follows pattern");
            ui.weak("0 = full");
        });
        ui.horizontal(|ui| {
            ui.label("Pan");
            ui.add(DragValue::new(&mut pad.pan).range(-100..=100))
                .accessible_name("Pad pan");
            ui.label("Pitch");
            ui.add(
                DragValue::new(&mut pad.pitch)
                    .range(-12..=12)
                    .speed(0.1)
                    .suffix(" st"),
            )
            .accessible_name("Pad pitch");
        });
        ui.horizontal(|ui| {
            ui.label("Attack");
            ui.add(
                DragValue::new(&mut pad.attack_ms)
                    .range(0..=200)
                    .suffix(" ms"),
            )
            .accessible_name("Pad attack");
            ui.label("Decay");
            ui.add(
                DragValue::new(&mut pad.decay_ms)
                    .range(0..=2000)
                    .suffix(" ms"),
            )
            .accessible_name("Pad decay");
            ui.weak("0 = natural");
        });
        if self.rack != before {
            self.promote();
        }
        ui.separator();
        ui.strong(format!("Step {} · pad {}", self.step + 1, self.row + 1));
        self.expression(ui);
        ui.separator();
        ui.horizontal(|ui| {
            if ui
                .button("Fill lane")
                .on_hover_text("Roll on the last beat of this lane’s cycle")
                .clicked()
            {
                if let Err(e) = self.rack.fill(self.row) {
                    *status = e;
                }
                ui.close();
            }
            if ui
                .button("Variation")
                .on_hover_text("Vary offbeats across the rack · keep quarter-note anchors")
                .clicked()
            {
                if let Err(e) = self.rack.variation() {
                    *status = e;
                }
                ui.close();
            }
            ui.weak("Preview · Undo beat to revert");
        });
    }
}
