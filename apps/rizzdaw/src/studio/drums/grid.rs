use super::Drums;
use egui::{
    Align2, Button, Color32, EventFilter, FontId, Key, Modifiers, Popup, Pos2, Rect, Sense,
    StrokeKind, Ui, pos2, vec2,
};
use rizz_ui::theme::{BG, PANEL, STROKE, SUCCESS, TEXT, TEXT_DIM, TRACK_COLORS, WARNING};

pub(super) const COLORS: [Color32; 4] =
    [TRACK_COLORS[9], WARNING, TRACK_COLORS[4], TRACK_COLORS[7]];
pub(super) const HEADER: f32 = 21.;
const REGULAR: u8 = 100;
pub(super) const VELOCITIES: [(&str, u8); 3] =
    [("Soft", 48), ("Regular", REGULAR), ("Accent", 127)];

struct Grid(Rect);

impl Grid {
    fn cell(&self, row: usize, step: usize) -> Rect {
        let group = self.0.width() / 4.;
        let pitch = (group - 6.) / 4.;
        let x = group * (step / 4) as f32 + pitch * (step % 4) as f32;
        let height = self.0.height() / 4.;
        Rect::from_min_size(
            self.0.min + vec2(x, row as f32 * height),
            vec2(pitch, height),
        )
        .shrink2(vec2(2., (height * 0.07).round()))
    }

    fn at(&self, pos: Pos2) -> Option<(usize, usize)> {
        let row = ((pos.y - self.0.top()) * 4. / self.0.height()) as usize;
        let step = (0..16).find(|&step| self.cell(row, step).contains(pos))?;
        (row < 4).then_some((row, step))
    }
}

impl Drums {
    fn toggle(&mut self) {
        let velocity = &mut self.rack.pads[self.row].steps[self.step];
        *velocity = if *velocity == 0 { REGULAR } else { 0 };
    }

    fn step_menu(&mut self, ui: &mut Ui, keyboard: bool) -> bool {
        ui.set_min_width(164.);
        ui.spacing_mut().interact_size.y = 23.;
        let current = self.rack.pads[self.row].steps[self.step];
        ui.colored_label(
            COLORS[self.row],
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
        let steps = &mut self.rack.pads[self.row].steps;
        for (label, value) in VELOCITIES {
            if ui
                .add(Button::new(format!("{label} · {value}")).selected(current == value))
                .clicked()
            {
                steps[self.step] = value;
                return true;
            }
        }
        ui.separator();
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
            .add_enabled(steps.iter().any(|&v| v > 0), Button::new("Clear row"))
            .clicked()
        {
            steps.fill(0);
            return true;
        }
        false
    }

    fn navigate(&mut self, ui: &Ui) {
        ui.input(|i| {
            for (key, delta) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1)] {
                if i.key_pressed(key) {
                    self.step = self.step.saturating_add_signed(delta).min(15);
                }
            }
            for (key, delta) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1)] {
                if i.key_pressed(key) {
                    self.row = self.row.saturating_add_signed(delta).min(3);
                }
            }
            let v = &mut self.rack.pads[self.row].steps[self.step];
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
        let hovered = response.hover_pos().and_then(|p| grid.at(p));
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
                .at_position(grid.cell(self.row, self.step).left_bottom())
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
            });
        }
        let label = format!(
            "Pad {} step {} velocity {}",
            self.row + 1,
            self.step + 1,
            self.rack.pads[self.row].steps[self.step]
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
        let painter = ui.painter();
        for step in 0..16 {
            let column = grid.cell(0, step);
            let x = column.center().x;
            let live = playing == Some(step);
            let beat = step % 4 == 0;
            let ink = if live {
                SUCCESS
            } else if beat {
                TEXT
            } else {
                TEXT_DIM
            };
            painter.text(
                pos2(x, rect.top() - HEADER / 2.),
                Align2::CENTER_CENTER,
                step + 1,
                FontId::monospace(13.),
                ink,
            );
            if live {
                painter.line_segment(
                    [
                        pos2(column.left(), rect.top()),
                        pos2(column.right(), rect.top()),
                    ],
                    (3., SUCCESS),
                );
            }
            for (row, &color) in COLORS.iter().enumerate() {
                let cell = grid.cell(row, step);
                let velocity = self.rack.pads[row].steps[step];
                let fill = if velocity > 0 {
                    color
                } else if beat {
                    Color32::from_rgb(53, 60, 76)
                } else {
                    STROKE
                };
                painter.rect_filled(cell, 6., fill);
                if velocity > 0 {
                    painter.text(
                        cell.center() - vec2(0., 3.),
                        Align2::CENTER_CENTER,
                        velocity,
                        FontId::monospace(13.),
                        BG,
                    );
                    let start = cell.left_bottom() + vec2(6., -4.);
                    painter.line_segment(
                        [
                            start,
                            start + vec2((cell.width() - 12.) * velocity as f32 / 127., 0.),
                        ],
                        (3., PANEL),
                    );
                }
                if (self.row, self.step) == (row, step) {
                    painter.rect_stroke(
                        cell.expand(1.),
                        7.,
                        (2., if response.has_focus() { TEXT } else { TEXT_DIM }),
                        StrokeKind::Outside,
                    );
                } else if hovered == Some((row, step)) {
                    painter.rect_stroke(cell, 6., (1.5, TEXT), StrokeKind::Inside);
                }
            }
        }
        hit
    }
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
