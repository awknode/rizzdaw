mod paint;

use super::Drums;
use egui::{Button, Color32, EventFilter, Key, Modifiers, Popup, Pos2, Rect, Sense, Ui, vec2};
use rizz_ui::theme::{TEXT_DIM, TRACK_COLORS, WARNING};

pub(super) const COLORS: [Color32; 4] =
    [TRACK_COLORS[9], WARNING, TRACK_COLORS[4], TRACK_COLORS[7]];
pub(super) const HEADER: f32 = 21.;
const REGULAR: u8 = 100;
pub(super) const VELOCITIES: [(&str, u8); 3] =
    [("Soft", 48), ("Regular", REGULAR), ("Accent", 127)];

struct Grid(Rect);

impl Grid {
    // Keep the whole slot clickable, including the inset around its keycap.
    // Only the three gutters separating quarter notes are inert.
    fn slot(&self, row: usize, step: usize) -> Rect {
        let gutter = (self.0.width() / 120.).clamp(4., 12.);
        let pitch = (self.0.width() - 3. * gutter) / 16.;
        let x = pitch * step as f32 + gutter * (step / 4) as f32;
        let height = self.0.height() / 4.;
        Rect::from_min_size(
            self.0.min + vec2(x, row as f32 * height),
            vec2(pitch, height),
        )
    }

    fn cell(&self, row: usize, step: usize) -> Rect {
        let slot = self.slot(row, step);
        slot.shrink2(vec2(2., (slot.height() * 0.06).clamp(2., 5.).round()))
    }

    fn at(&self, pos: Pos2) -> Option<(usize, usize)> {
        if !self.0.contains(pos) {
            return None;
        }
        let row = ((pos.y - self.0.top()) * 4. / self.0.height()) as usize;
        let step = (0..16).find(|&step| self.slot(row, step).contains(pos))?;
        (row < 4).then_some((row, step))
    }
}

impl Drums {
    fn toggle(&mut self) {
        let velocity = &mut self.rack.pads[self.row].page_mut(self.step / 16)[self.step % 16];
        *velocity = if *velocity == 0 { REGULAR } else { 0 };
    }

    fn step_menu(&mut self, ui: &mut Ui, keyboard: bool) -> bool {
        ui.set_min_width(164.);
        ui.spacing_mut().interact_size.y = 24.;
        ui.spacing_mut().item_spacing.y = 2.;
        let page = self.step / 16;
        let current = self.rack.pads[self.row].page(page)[self.step % 16];
        ui.colored_label(
            COLORS[self.row % 4],
            format!(
                "Pad {}  ·  Step {:02}  ·  {}",
                self.row + 1,
                self.step + 1,
                current
            ),
        );
        let toggle = ui.button(if current > 0 {
            "Clear step"
        } else {
            "Turn on step"
        });
        if keyboard {
            toggle.request_focus();
        }
        if toggle.clicked() {
            self.toggle();
            return true;
        }
        ui.separator();
        ui.colored_label(TEXT_DIM, "Velocity");
        let pad = &mut self.rack.pads[self.row];
        let mut expr = pad.expression[page];
        let steps = pad.page_mut(page);
        for (label, value) in VELOCITIES {
            if ui
                .add(Button::new(format!("{label} · {value}")).selected(current == value))
                .clicked()
            {
                steps[self.step % 16] = value;
                return true;
            }
        }
        ui.separator();
        ui.colored_label(TEXT_DIM, "Row · this bar");
        let can_rotate = steps.iter().any(|&v| v != steps[0]) || expr != Default::default();
        if ui
            .add_enabled(can_rotate, Button::new("Rotate left 1 step"))
            .clicked()
        {
            steps.rotate_left(1);
            expr.probability.rotate_left(1);
            expr.ratchets.rotate_left(1);
            expr.shift.rotate_left(1);
            expr.pitch.rotate_left(1);
            expr.pan.rotate_left(1);
            pad.expression[page] = expr;
            return true;
        }
        if ui
            .add_enabled(can_rotate, Button::new("Rotate right 1 step"))
            .clicked()
        {
            steps.rotate_right(1);
            expr.probability.rotate_right(1);
            expr.ratchets.rotate_right(1);
            expr.shift.rotate_right(1);
            expr.pitch.rotate_right(1);
            expr.pan.rotate_right(1);
            pad.expression[page] = expr;
            return true;
        }
        if ui
            .add_enabled(
                steps[..8] != steps[8..] || expr != Default::default(),
                Button::new("Copy 1–8 to 9–16"),
            )
            .on_hover_text("Repeat the first two beats, replacing the last two including rests")
            .clicked()
        {
            steps.copy_within(..8, 8);
            expr.probability.copy_within(..8, 8);
            expr.ratchets.copy_within(..8, 8);
            expr.shift.copy_within(..8, 8);
            expr.pitch.copy_within(..8, 8);
            expr.pan.copy_within(..8, 8);
            pad.expression[page] = expr;
            return true;
        }
        if ui
            .add_enabled(
                steps.iter().step_by(4).any(|&v| v == 0),
                Button::new("Add missing beats"),
            )
            .on_hover_text("Add regular hits on 1, 5, 9 and 13 in this row · keep existing hits")
            .clicked()
        {
            for v in steps.iter_mut().step_by(4) {
                if *v == 0 {
                    *v = REGULAR;
                }
            }
            return true;
        }
        if ui
            .add_enabled(
                steps.iter().any(|&v| v > 0) || expr != Default::default(),
                Button::new("Clear row"),
            )
            .clicked()
        {
            steps.fill(0);
            pad.expression[page] = Default::default();
            return true;
        }
        ui.menu_button("Expression…", |ui| self.expression(ui));
        false
    }

    fn navigate(&mut self, ui: &Ui) {
        ui.input(|i| {
            for (key, delta) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1)] {
                if i.key_pressed(key) {
                    self.step = self
                        .step
                        .saturating_add_signed(delta)
                        .min(self.rack.steps() - 1);
                }
            }
            for (key, delta) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1)] {
                if i.key_pressed(key) {
                    self.row = self
                        .row
                        .saturating_add_signed(delta)
                        .min(self.rack.pads.len() - 1);
                }
            }
            let v = &mut self.rack.pads[self.row].page_mut(self.step / 16)[self.step % 16];
            if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
                *v = (*v + 8).min(127);
            } else if i.key_pressed(Key::Minus) {
                *v = v.saturating_sub(8);
            }
        });
    }

    /// One tab stop for the sequencer. Enter/Space activate via Response::clicked.
    pub(super) fn grid(
        &mut self,
        ui: &mut Ui,
        playing: Option<usize>,
        height: f32,
        focused: bool,
    ) -> Option<usize> {
        let width = ui.available_width();
        ui.add_space(HEADER);
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        let grid = Grid(rect);
        if let Some(pos) = ui.ctx().pointer_hover_pos().filter(|p| rect.contains(*p)) {
            let height = rect.height() / 4.;
            let row = (((pos.y - rect.top()) / height) as usize).min(3);
            if self.bank() + row < self.rack.pads.len() {
                let top = rect.top() + row as f32 * height;
                self.drop_target = Some((
                    Rect::from_x_y_ranges(rect.x_range(), top..=top + height),
                    self.bank() + row,
                ));
            }
        }
        let hovered = response
            .hover_pos()
            .and_then(|p| grid.at(p))
            .map(|(r, s)| (self.bank() + r, self.step / 16 * 16 + s))
            .filter(|&(r, _)| r < self.rack.pads.len());
        let popup_id = Popup::default_response_id(&response);
        let enabled = focused && ui.is_enabled() && !ui.ctx().text_edit_focused();
        let menu_open = Popup::is_id_open(ui.ctx(), popup_id);
        let ready = enabled && !Popup::is_any_open(ui.ctx()) && !ui.ctx().any_popup_open();
        let keyboard = ready
            && response.has_focus()
            && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F10));
        let secondary =
            enabled && (ready || menu_open) && response.secondary_clicked() && hovered.is_some();
        let primary = response.clicked_by(egui::PointerButton::Primary);
        let unmodified =
            ui.input(|i| !i.modifiers.command && !i.modifiers.alt && !i.modifiers.ctrl);
        if !enabled && response.has_focus() {
            response.surrender_focus();
        }
        if secondary || (ready && response.clicked() && (primary || unmodified)) {
            response.request_focus();
            if (primary || secondary)
                && let Some(cell) = hovered
            {
                (self.row, self.step) = cell;
            }
            if !secondary && (!primary || hovered.is_some()) {
                self.toggle();
            }
        }
        // Keep the selected cell fixed until the menu is dismissed. In particular,
        // a click on the grid to dismiss it must not toggle a second step.
        if !enabled {
            Popup::close_id(ui.ctx(), popup_id);
        } else if (menu_open || secondary || keyboard)
            && let Some(result) = Popup::menu(&response)
                .open_memory((secondary || keyboard).then_some(egui::SetOpenCommand::Bool(true)))
                .at_position(grid.cell(self.row % 4, self.step % 16).left_bottom())
                .show(|ui| self.step_menu(ui, keyboard))
        {
            if result.inner {
                Popup::close_id(ui.ctx(), popup_id);
            }
            if result.inner || ui.input(|i| i.key_pressed(Key::Escape)) {
                response.request_focus();
            }
        }
        let mut hit = None;
        if ready && !keyboard && !secondary && response.has_focus() && unmodified {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            self.navigate(ui);
            hit = ui.input(|i| {
                [Key::Num1, Key::Num2, Key::Num3, Key::Num4]
                    .iter()
                    .position(|&k| i.key_pressed(k))
                    .map(|r| self.bank() + r)
                    .filter(|&r| r < self.rack.pads.len())
            });
        }
        let label = format!(
            "Pad {} step {} velocity {}",
            self.row + 1,
            self.step + 1,
            self.rack.pads[self.row].page(self.step / 16)[self.step % 16]
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
        grid.paint(
            ui.painter(),
            self,
            playing,
            response.has_focus(),
            hovered.filter(|_| ready),
        );
        if ready && let Some((row, step)) = hovered {
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_ui_at_pointer(|ui| {
                    ui.label(format!(
                        "Pad {} · Step {} · Velocity {}",
                        row + 1,
                        step + 1,
                        self.rack.pads[row].page(step / 16)[step % 16]
                    ));
                    let pad = &self.rack.pads[row];
                    let expr = &pad.expression[step / 16];
                    ui.label(format!(
                        "{}% chance · ×{} · {:+}% timing",
                        expr.probability[step % 16],
                        expr.ratchets[step % 16],
                        expr.shift[step % 16]
                    ));
                    if pad.cycle != 0 && step >= usize::from(pad.cycle) {
                        ui.weak(format!(
                            "Outside cycle · plays step {} instead",
                            step % usize::from(pad.cycle) + 1
                        ));
                    }
                    ui.weak("Click to toggle · Right-click for step and row actions");
                });
        }
        hit
    }
}

#[test]
fn full_slots_are_targets_but_beat_gutters_never_toggle() {
    for size in [vec2(400., 96.), vec2(780., 192.), vec2(1450., 504.)] {
        let grid = Grid(Rect::from_min_size(egui::pos2(17., 25.), size));
        for row in 0..4 {
            for step in 0..16 {
                let slot = grid.slot(row, step);
                assert!(slot.width() >= 24. && slot.height() >= 24.);
                assert_eq!(grid.at(slot.min + vec2(0.5, 0.5)), Some((row, step)));
                assert_eq!(grid.at(slot.max - vec2(0.5, 0.5)), Some((row, step)));
            }
            for step in [3, 7, 11] {
                assert_eq!(
                    grid.at(grid.slot(row, step).right_center() + vec2(2., 0.)),
                    None
                );
            }
        }
        assert_eq!(grid.at(grid.0.center_bottom()), None);
    }
}

#[test]
fn row_tools_wrap_preserve_velocities_and_undo_in_one_edit() {
    use egui_kittest::{Harness, kittest::Queryable};
    let mut drums = Drums::default();
    drums.rack.pads[0].steps = [121, 0, 48, 0, 0, 0, 0, 81, 0, 0, 0, 0, 0, 0, 0, 127];
    let original = drums.rack.clone();
    let mut h = Harness::builder()
        .with_size(vec2(600., 460.))
        .with_context_setup(rizz_ui::theme::install)
        .build_ui_state(
            |ui, drums: &mut Drums| {
                let before = drums.rack.clone();
                drums.grid(ui, Some(0), 120., drums.protected.is_none());
                let undo = ui.button("Undo beat").clicked();
                drums.edited(before, ui.input(|i| i.pointer.primary_down()), undo);
            },
            drums,
        );
    h.run_steps(3);
    for (action, steps) in [
        (
            "Rotate left 1 step",
            [0, 48, 0, 0, 0, 0, 81, 0, 0, 0, 0, 0, 0, 0, 127, 121],
        ),
        (
            "Rotate right 1 step",
            [127, 121, 0, 48, 0, 0, 0, 0, 81, 0, 0, 0, 0, 0, 0, 0],
        ),
        (
            "Copy 1–8 to 9–16",
            [121, 0, 48, 0, 0, 0, 0, 81, 121, 0, 48, 0, 0, 0, 0, 81],
        ),
    ] {
        h.get_by_label("Pad 1 step 1 velocity 121").focus();
        h.run_steps(2);
        h.key_press_modifiers(Modifiers::SHIFT, Key::F10);
        h.run_steps(3);
        h.get_by_label(action).click();
        h.run_steps(4);
        let mut expected = original.clone();
        expected.pads[0].steps = steps;
        assert_eq!(h.state().rack, expected);
        assert_eq!(h.state().history.len(), 1);
        h.get_by_label("Undo beat").click();
        h.run_steps(3);
        assert_eq!(h.state().rack, original);
    }
    h.get_by_label("Pad 1 step 1 velocity 121").focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::SHIFT, Key::F10);
    h.run_steps(3);
    h.get_by_label("Rotate left 1 step");
    h.state_mut().protected = Some("Modal open".into());
    h.run_steps(3);
    assert!(h.query_by_label("Rotate left 1 step").is_none());
    h.key_press(Key::Space);
    h.run_steps(3);
    assert_eq!(h.state().rack, original);
    assert!(h.state().history.is_empty());
}

#[test]
fn step_menu_selects_without_editing_and_groups_row_undo() {
    use egui_kittest::{Harness, kittest::Queryable};
    let mut drums = Drums::default();
    drums.rack.pads[1].steps = [0; 16];
    let original = drums.rack.clone();
    let mut h = Harness::builder()
        .with_size(vec2(920., 460.))
        .with_context_setup(rizz_ui::theme::install)
        .build_ui_state(
            |ui, drums: &mut Drums| {
                let before = drums.rack.clone();
                drums.grid(ui, None, 192., true);
                let undo = ui.button("Undo beat").clicked();
                drums.edited(before, ui.input(|i| i.pointer.primary_down()), undo);
            },
            drums,
        );
    h.run_steps(3);
    let rect = h.get_by_label("Pad 1 step 1 velocity 121").rect();
    let pos = Grid(rect).cell(1, 2).center();
    let open = |h: &mut Harness<'_, Drums>| {
        h.hover_at(pos);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Secondary,
                modifiers: Modifiers::NONE,
            });
        }
        h.run_steps(4);
    };
    open(&mut h);
    h.get_by_label("Turn on step");
    h.key_press(Key::Plus);
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    h.get_by_label("Pad 2 step 3 velocity 0");
    assert_eq!(h.state().rack, original);
    assert!(h.state().history.is_empty());
    h.get_by_label("Soft · 48").click();
    h.run_steps(4);
    h.get_by_label("Pad 2 step 3 velocity 48");
    let soft = h.state().rack.clone();
    open(&mut h);
    h.get_by_label("Add missing beats").click();
    h.run_steps(4);
    assert_eq!(
        h.state().rack.pads[1].steps,
        [100, 0, 48, 0, 100, 0, 0, 0, 100, 0, 0, 0, 100, 0, 0, 0]
    );
    assert_eq!(h.state().history.len(), 2);
    h.get_by_label("Undo beat").click();
    h.run_steps(4);
    assert_eq!(h.state().rack, soft);
    h.get_by_label("Pad 2 step 3 velocity 48").focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::SHIFT, Key::F10);
    h.run_steps(3);
    h.get_by_label("Clear step");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(h.state().rack, soft);
    h.key_press(Key::Space);
    h.run_steps(3);
    assert_eq!(h.state().rack, original);
}
