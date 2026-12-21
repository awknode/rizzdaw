//! Send and key controls for the mixer strip.
use super::{Knob, MixerView, Ui};
use crate::vm::mixer::{Action, Intent, SendSlot, Strip};

impl MixerView {
    /// Shared by detached and docked placements. One commit on release; keep
    /// the preview local so lost capture cannot leave an open undo gesture.
    pub fn send_controls(ui: &mut Ui, strip: &Strip, expanded: &mut bool) -> Option<Intent> {
        Self::send_rows(ui, strip, expanded, false)
    }

    pub(super) fn send_rows(
        ui: &mut Ui,
        strip: &Strip,
        expanded: &mut bool,
        inline: bool,
    ) -> Option<Intent> {
        let mut edit = None;
        ui.push_id((strip.track, strip.revision), |ui| {
            let visible = strip.visible(*expanded);
            let append = visible == strip.sends.len() && visible < 8;
            for index in 0..visible + usize::from(append) {
                let old = strip.sends.get(index).copied();
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        let name = old.map_or("+ Send", |slot| {
                            strip
                                .destinations
                                .iter()
                                .find(|d| d.0 == slot.target)
                                .map_or("Missing", |d| d.1.as_str())
                        });
                        ui.menu_button(name, |ui| {
                            for (target, label) in strip.destinations.iter() {
                                if strip.permits_send(index, *target) && ui.button(label).clicked()
                                {
                                    let value = Some(SendSlot {
                                        target: *target,
                                        ..old.unwrap_or(SendSlot {
                                            target: *target,
                                            db: -12.,
                                            pre: false,
                                        })
                                    });
                                    edit = strip.intent(Action::Send { index, value });
                                    ui.close();
                                }
                            }
                            if old.is_some() && ui.button("Remove send").clicked() {
                                edit = strip.intent(Action::Send { index, value: None });
                                ui.close();
                            }
                        });
                        if let Some(mut slot) = old {
                            let id = ui.make_persistent_id("level preview");
                            let mut db = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(slot.db);
                            let knob =
                                Knob::new(&mut db, -60.0..=6., format!("Send {} level", index + 1))
                                    .diameter(24.);
                            let response = ui.add(if inline {
                                knob.inline(true).format(|value| format!("{value:.1}"))
                            } else {
                                knob
                            });
                            if response.dragged() {
                                ui.data_mut(|d| d.insert_temp(id, db));
                            } else {
                                ui.data_mut(|d| d.remove::<f32>(id));
                                if response.drag_stopped() || response.changed() {
                                    slot.db = db;
                                    edit = strip.intent(Action::Send {
                                        index,
                                        value: Some(slot),
                                    });
                                }
                            }
                            if ui
                                .toggle_value(&mut slot.pre, "Pre")
                                .on_hover_text("Send before the channel fader instead of after it")
                                .changed()
                            {
                                edit = strip.intent(Action::Send {
                                    index,
                                    value: Some(slot),
                                });
                            }
                        }
                    })
                });
            }
            if strip.sends.len() > 2
                && ui
                    .button(if *expanded {
                        "Less".to_owned()
                    } else {
                        format!("+{}", strip.sends.len() - 2)
                    })
                    .clicked()
            {
                *expanded = !*expanded;
            }
        });
        edit
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};
    fn harness() -> Harness<'static, Vec<Intent>> {
        let strip = crate::vm::mixer::fixture();
        Harness::builder()
            .with_context_setup(crate::theme::install)
            .build_ui_state(
                move |ui, edits: &mut Vec<Intent>| {
                    edits.extend(MixerView::send_controls(ui, &strip, &mut false));
                },
                vec![],
            )
    }
    #[test]
    fn collapsed_count_matches_hidden_send_controls() {
        for count in [3, 8] {
            let mut strip = crate::vm::mixer::fixture();
            strip.sends = strip
                .destinations
                .iter()
                .take(count)
                .map(|(target, _)| SendSlot {
                    target: *target,
                    db: -12.,
                    pre: false,
                })
                .collect();
            let mut h = Harness::builder()
                .with_size(egui::vec2(420., 600.))
                .with_context_setup(crate::theme::install)
                .build_ui_state(
                    move |ui, expanded| {
                        assert!(MixerView::send_controls(ui, &strip, expanded).is_none());
                    },
                    false,
                );
            h.run_steps(3);
            for visible in [2, count, 2] {
                for index in 1..=8 {
                    let label = format!("Send {index} level");
                    assert_eq!(h.query_by_label(&label).is_some(), index <= visible);
                }
                assert_eq!(
                    h.query_by_label("+ Send").is_some(),
                    visible == count && count < 8
                );
                let button = if visible == 2 {
                    format!("+{}", count - 2)
                } else {
                    "Less".into()
                };
                h.get_by_label(&button).click();
                h.run_steps(3);
            }
        }
    }

    #[test]
    fn drag_defers_the_single_level_edit_until_release() {
        let mut h = harness();
        h.run_steps(2);
        let start = h.get_by_label("Send 1 level").rect().center();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        h.event(egui::Event::PointerMoved(start));
        h.event(button(start, true));
        h.run_steps(2);
        let end = start + egui::vec2(0., 40.);
        for pos in [start + egui::vec2(0., 20.), end] {
            h.event(egui::Event::PointerMoved(pos));
            h.run_steps(2);
            assert!(h.state().is_empty());
        }
        h.event(button(end, false));
        h.run_steps(2);
        assert_eq!(h.state().len(), 1);
        assert!(
            matches!(h.state()[0].action,Action::Send{index:0,value:Some(slot)} if slot.db < -12. && !slot.pre)
        );
    }
    #[test]
    fn pre_toggle_emits_one_targeted_edit() {
        let mut h = harness();
        h.get_by_label("Pre").click();
        h.run_steps(3);
        assert_eq!(h.state().len(), 1);
        assert_eq!(
            h.state()[0].action,
            Action::Send {
                index: 0,
                value: Some(SendSlot {
                    target: super::super::TrackId::from_u128(2),
                    db: -12.,
                    pre: true
                })
            }
        );
    }
}
