//! Timeline annotation rows and a single popup for adding, finding and
//! editing cues. Drafts never modify the document until Apply.
use super::*;
use crate::app_shell::transport::format_bbt;
use crate::model::{
    DocView,
    sections::{Cue, CueEdit, LABEL_LIMIT},
};
use egui::{Popup, RichText};

const HEIGHT: f32 = 22.;

#[derive(Default)]
pub(super) struct Rows {
    sections: bool,
    markers: bool,
}

impl Rows {
    pub(super) fn new(doc: &DocView, native: bool, available: f32) -> Self {
        let mut rows = Self::default();
        if native && let Ok(cues) = &doc.cues {
            rows.sections = cues.iter().any(|c| c.end_ticks.is_some());
            rows.markers = cues.iter().any(|c| c.end_ticks.is_none());
        }
        // Keep the first track usable with a tall dock. The popup still
        // lists all cues even when there is no room for the extra rows.
        if available < rows.height() + TRACK_HEIGHT_RANGE.0 {
            return Self::default();
        }
        rows
    }

    pub(super) fn height(&self) -> f32 {
        HEIGHT * f32::from(u8::from(self.sections) + u8::from(self.markers))
    }

    fn paint(
        &self,
        ui: &Ui,
        corner: Rect,
        right: f32,
        cues: &[Cue],
        x_of: &impl Fn(f64) -> f32,
    ) -> Option<Click> {
        let mut top = corner.bottom();
        let mut click = None;
        for (visible, marker, label) in [
            (self.sections, false, "SECTIONS"),
            (self.markers, true, "MARKERS"),
        ] {
            if !visible {
                continue;
            }
            let row = Rect::from_min_max(
                Pos2::new(corner.right(), top),
                Pos2::new(right, top + HEIGHT),
            );
            let p = ui.painter();
            p.rect_filled(
                Rect::from_min_max(Pos2::new(corner.left(), top), row.max),
                0,
                PANEL,
            );
            p.text(
                Pos2::new(corner.left() + 14., row.center().y),
                Align2::LEFT_CENTER,
                label,
                theme::semibold(theme::FONT_SMALL),
                TEXT_DIM,
            );
            let mut next_x = right;
            for cue in cues
                .iter()
                .rev()
                .filter(|c| c.end_ticks.is_none() == marker)
            {
                let x = x_of(cue.start_ticks as f64);
                let end = cue
                    .end_ticks
                    .map_or_else(|| (x + 140.).min(next_x), |t| x_of(t as f64));
                next_x = x;
                if end <= row.left() {
                    break;
                }
                if x >= right || (marker && x < row.left()) {
                    continue;
                }
                let rect =
                    Rect::from_min_max(Pos2::new(x, top + 1.), Pos2::new(end, top + HEIGHT - 1.))
                        .intersect(row);
                let id = ui.scope_id().with(("cue", marker, cue.start_ticks));
                let response = ui
                    .interact(rect, id, Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("{} {}", cue.kind(), cue.label),
                    )
                });
                let color = theme::track_color(usize::from(cue.color));
                let hovered = response.hovered() || response.has_focus();
                let p = ui.painter_at(rect);
                p.rect_filled(
                    rect,
                    3,
                    lerp_color(
                        PANEL,
                        color,
                        if hovered {
                            0.4
                        } else if marker {
                            0.09
                        } else {
                            0.23
                        },
                    ),
                );
                p.rect_filled(
                    Rect::from_min_size(rect.min, Vec2::new(3., rect.height())),
                    1,
                    color,
                );
                if marker {
                    p.add(Shape::convex_polygon(
                        vec![
                            rect.min,
                            rect.min + Vec2::new(11., 0.),
                            rect.min + Vec2::new(0., 11.),
                        ],
                        color,
                        Stroke::NONE,
                    ));
                }
                if rect.width() > 16. {
                    p.text(
                        rect.left_center() + Vec2::new(if marker { 13. } else { 8. }, 0.),
                        Align2::LEFT_CENTER,
                        &cue.label,
                        theme::semibold(11.),
                        TEXT,
                    );
                }
                if response.clicked() {
                    click = Some(Click::Jump(cue.clone(), ui.input(|i| i.modifiers.shift)));
                } else if response.secondary_clicked() {
                    click = Some(Click::Edit(cue.clone()));
                }
                response.on_hover_ui(|ui| {
                    ui.strong(&cue.label);
                    ui.label(range(cue));
                    ui.label(if marker {
                        "Jump · Right-click to edit"
                    } else {
                        "Jump · Shift-click to loop · Right-click to edit"
                    });
                });
            }
            top += HEIGHT;
        }
        click
    }
}

enum Click {
    Jump(Cue, bool),
    Edit(Cue),
}

#[derive(Default, Debug, Clone)]
pub(super) struct Editor {
    at: i64,
    draft: Option<Draft>,
}

impl ArrangeView {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn section_controls(
        &mut self,
        ui: &Ui,
        corner: Rect,
        rows: Rows,
        doc: &DocView,
        intents: &mut Intents,
        at: Option<i64>,
        play_ticks: f64,
        x_of: &impl Fn(f64) -> f32,
    ) {
        let rect = corner_controls(corner)[0];
        let button = ui
            .interact(rect, ui.scope_id().with("sections"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        button.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Sections and markers")
        });
        let id = button.id.with("popup");
        let open = Popup::is_id_open(ui.ctx(), id);
        let highlight = button.hovered() || button.has_focus() || open;
        ui.painter().rect_filled(
            rect,
            4,
            lerp_color(PANEL, ACCENT_A, if highlight { 0.42 } else { 0.19 }),
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Sections",
            theme::semibold(11.),
            TEXT,
        );
        let click = rows.paint(
            ui,
            corner,
            corner.right() + self.view_width,
            doc.cues.as_deref().unwrap_or_default(),
            x_of,
        );
        if !ui.is_enabled() || self.shell_modal_open || ui.memory(|m| m.top_modal_layer().is_some())
        {
            Popup::close_id(ui.ctx(), id);
            return;
        }
        if open {
            intents.commands.clear();
        }
        let trigger = button.clicked() || at.is_some() || matches!(click, Some(Click::Edit(_)));
        if !open {
            if let Some(Click::Jump(cue, loop_it)) = &click {
                self.jump(cue, *loop_it, intents);
            }
            if trigger {
                self.sections.at =
                    at.unwrap_or_else(|| self.snap_tick(play_ticks.max(0.), false) as i64);
                self.sections.draft = match click {
                    Some(Click::Edit(cue)) => Some(Draft::edit(cue)),
                    _ => None,
                };
            }
        }
        let mut jump = None;
        Popup::from_response(&button)
            .id(id)
            .open_memory(trigger.then_some(egui::SetOpenCommand::Bool(!open)))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(352.);
                let cues = match &doc.cues {
                    Ok(cues) => cues,
                    Err(reason) => {
                        ui.label(*reason);
                        return;
                    }
                };
                if let Some(draft) = &mut self.sections.draft {
                    draft.show(ui, cues, doc.loop_range, intents);
                } else {
                    jump = self.sections.list(ui, cues);
                }
            });
        if let Some((cue, loop_it)) = jump {
            self.jump(cue, loop_it, intents);
        }
        button.on_hover_text("Sections and markers · Right-click the ruler to add at a position");
    }

    fn jump(&mut self, cue: &Cue, loop_it: bool, intents: &mut Intents) {
        let start = Ticks(cue.start_ticks);
        if loop_it && let Some(end) = cue.end_ticks {
            intents.action(ModelAction::Edit(EditCommand::SetLoop {
                range: Some((start, Ticks(end))),
                enabled: true,
            }));
        }
        intents.action(ModelAction::Transport(TransportCmd::Seek(start)));
        let span = f64::from(self.view_width) / self.px_per_tick();
        let tick = cue.start_ticks as f64;
        if tick < self.scroll_x || tick >= self.scroll_x + span {
            self.anchor = None;
            self.fling.x = 0.;
            self.scroll_x_target = (tick - span * 0.1).max(0.);
        }
    }
}

fn bbt(tick: i64) -> String {
    format_bbt(tick as f64).trim().to_owned()
}

fn range(cue: &Cue) -> String {
    let start = bbt(cue.start_ticks);
    match cue.end_ticks {
        None => start,
        Some(end) => format!("{start} – {}", bbt(end)),
    }
}

impl Editor {
    fn list<'a>(&mut self, ui: &mut Ui, cues: &'a [Cue]) -> Option<(&'a Cue, bool)> {
        ui.strong(format!("Add at {}", bbt(self.at)));
        ui.horizontal(|ui| {
            for (label, section) in [("Add section", true), ("Add marker", false)] {
                if ui.button(label).clicked() {
                    self.draft = Some(Draft::new(self.at, section, cues.len()));
                }
            }
        });
        let mut jump = None;
        if !cues.is_empty() {
            ui.separator();
            egui::ScrollArea::vertical().max_height(224.).show_rows(
                ui,
                42.,
                cues.len(),
                |ui, rows| {
                    for cue in &cues[rows] {
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(148., 42.),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&cue.label)
                                                .color(theme::track_color(usize::from(cue.color))),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&cue.label);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(range(cue)).font(theme::mono(10.)),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(range(cue));
                                },
                            );
                            if ui.button("Jump").clicked() {
                                jump = Some((cue, false));
                                ui.close();
                            }
                            if cue.end_ticks.is_some() && ui.button("Loop section").clicked() {
                                jump = Some((cue, true));
                                ui.close();
                            }
                            if ui.button("Edit").clicked() {
                                self.draft = Some(Draft::edit(cue.clone()));
                            }
                        });
                    }
                },
            );
        }
        jump
    }
}

#[derive(Debug, Clone)]
struct Draft {
    before: Option<Cue>,
    cue: Cue,
}

impl Draft {
    fn new(at: i64, section: bool, n: usize) -> Self {
        let mut cue = Cue {
            label: String::new(),
            color: (n % 12) as u8,
            start_ticks: at,
            end_ticks: section.then_some(at.saturating_add(4 * 3840)),
        };
        cue.label = format!("{} {}", cue.kind(), n + 1);
        Self { before: None, cue }
    }

    fn edit(cue: Cue) -> Self {
        Self {
            before: Some(cue.clone()),
            cue,
        }
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        cues: &[Cue],
        loop_range: Option<(i64, i64)>,
        intents: &mut Intents,
    ) {
        ui.strong(self.cue.kind());
        let label = ui.label("Label");
        ui.add(egui::TextEdit::singleline(&mut self.cue.label).char_limit(LABEL_LIMIT))
            .labelled_by(label.id);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            for (i, color) in theme::TRACK_COLORS.iter().enumerate() {
                let button = egui::Button::new("")
                    .fill(*color)
                    .min_size(Vec2::splat(22.))
                    .stroke(if i == usize::from(self.cue.color) {
                        Stroke::new(2., TEXT)
                    } else {
                        Stroke::NONE
                    });
                let r = ui.add(button);
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Color {}", i + 1))
                });
                if r.clicked() {
                    self.cue.color = i as u8;
                }
            }
        });
        ui.label("Bar · Beat · Tick");
        position(ui, "Start", &mut self.cue.start_ticks);
        if let Some(end) = &mut self.cue.end_ticks {
            position(ui, "End", end);
            if let Some((a, b)) = loop_range
                && ui.button("Use loop range").clicked()
            {
                self.cue.start_ticks = a;
                *end = b;
            }
        }
        let valid = self.cue.validate_draft(cues, self.before.as_ref());
        if let Err(msg) = valid {
            ui.colored_label(theme::WARNING, msg);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(valid.is_ok(), egui::Button::new("Apply"))
                .clicked()
            {
                let edit = if let Some(old) = &self.before {
                    CueEdit::Replace(old.clone(), self.cue.clone())
                } else {
                    CueEdit::Add(self.cue.clone())
                };
                intents.action(ModelAction::Cue(edit));
                ui.close();
            }
            if ui.button("Cancel").clicked() {
                ui.close();
            }
            if let Some(old) = &self.before
                && ui
                    .button(RichText::new("Delete").color(theme::DANGER))
                    .clicked()
            {
                intents.action(ModelAction::Cue(CueEdit::Delete(old.clone())));
                ui.close();
            }
        });
    }
}

fn position(ui: &mut Ui, label: &str, tick: &mut i64) {
    let mut bar = *tick / 3840 + 1;
    let mut beat = (*tick % 3840) / 960 + 1;
    let mut sub = *tick % 960;
    ui.horizontal(|ui| {
        let label = ui.label(label);
        ui.add(
            egui::DragValue::new(&mut bar)
                .range(1..=1_000_001)
                .suffix(" bar"),
        )
        .labelled_by(label.id);
        ui.add(egui::DragValue::new(&mut beat).range(1..=4).suffix(" beat"))
            .labelled_by(label.id);
        ui.add(
            egui::DragValue::new(&mut sub)
                .range(0..=959)
                .suffix(" tick"),
        )
        .labelled_by(label.id);
    });
    *tick = (bar - 1) * 3840 + (beat - 1) * 960 + sub;
}
