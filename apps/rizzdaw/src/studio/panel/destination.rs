//! UI adapters for the same take target used by arrangement context menus.
use super::{AQUA, Session, Studio, UiModel, badge, theme};
use egui::{ComboBox, Label, RichText, Ui};
use rizz_ui::model::take::TakeTarget;

fn destination(session: &Session, target: TakeTarget) -> String {
    match target.track {
        None => "New track".into(),
        Some(id) => session.doc().track_index(id).map_or_else(
            || "Missing track".into(),
            |i| format!("{} · {}", i + 1, session.doc().tracks[i].name),
        ),
    }
}

impl Studio {
    pub(super) fn destination_summary(&self, ui: &mut Ui, session: &Session) {
        let target = self.take_target(session);
        let at = target.at.max(0);
        let tick = at % rizz_core::PPQ;
        let fraction = if tick == 0 {
            String::new()
        } else {
            format!(" + {tick} ticks")
        };
        let position = format!(
            "Bar {} · Beat {}{fraction}",
            at / 3840 + 1,
            at / 960 % 4 + 1
        );
        if ui.available_size_before_wrap().x < 320. {
            ui.end_row();
        }
        ui.separator();
        if target.track.is_some() {
            badge(ui, "OVERDUB", theme::DANGER)
                .on_hover_text("Adds a layer on this track. Existing clips keep playing.");
        } else {
            badge(ui, "NEW TRACK", AQUA);
        }
        ui.label(RichText::new(position).strong());
        if self.recorder.active() {
            ui.label(RichText::new("Space to stop").color(theme::WARNING));
        } else if ui.available_size_before_wrap().x > 300. {
            ui.add(
                Label::new(
                    RichText::new("Right-click the timeline to set a start").color(theme::TEXT_DIM),
                )
                .truncate(),
            );
        }
    }

    pub(super) fn destination_picker(&mut self, ui: &mut Ui, session: &mut Session) {
        let current = self.take_target(session);
        let caption = destination(session, current);
        let label = ui.label(RichText::new("Record to").strong());
        let mut chosen = current;
        ComboBox::from_id_salt("take_destination")
            .width(205.)
            .truncate()
            .selected_text(&caption)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen.track, None, "New track");
                if !session.doc().tracks.is_empty() {
                    ui.separator();
                    ui.weak("Overdub · keep existing clips");
                }
                for (i, track) in session.doc().tracks.iter().enumerate() {
                    ui.selectable_value(
                        &mut chosen.track,
                        Some(track.id),
                        format!("{} · {}", i + 1, track.name),
                    );
                }
            })
            .response
            .labelled_by(label.id)
            .on_hover_text(caption);
        if chosen != current {
            self.arm_take(session, Some(chosen));
        }
        if ui
            .button("Use playhead")
            .on_hover_text("Record from the playhead instead of the chosen timeline position")
            .clicked()
        {
            if current.track.is_none() {
                self.reset_take();
            } else {
                self.arm_take(
                    session,
                    Some(TakeTarget {
                        at: super::cursor(session),
                        ..current
                    }),
                );
            }
        }
        ui.separator();
    }
}
