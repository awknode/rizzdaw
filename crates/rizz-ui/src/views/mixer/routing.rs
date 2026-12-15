//! Project only the routing fields the strip needs. The host owns graph
//! validation and merges edits with the current patch (including automation).
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    Track,
    Group,
    Echo,
    Empty,
    Room,
}

impl Bus {
    pub(super) fn icon(self) -> Icon {
        match self {
            Self::Track => Icon::AudioWaveform,
            Self::Group => Icon::Folder,
            Self::Echo => Icon::Repeat,
            Self::Room | Self::Empty => Icon::Activity,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Route {
    pub bus: Bus,
    pub output: Option<TrackId>,
    pub send: Option<TrackId>,
    pub send_db: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RoutingEdit {
    Add(Bus),
    Rename(TrackId, String),
    Recipe {
        name: &'static str,
        source: TrackId,
        revision: u64,
    },
    Intent(crate::vm::mixer::Intent),
    Send {
        track: TrackId,
        previous: Route,
        destination: Option<TrackId>,
        db: f32,
    },
}

/// Preview from the same revision and role-filtered source list that will
/// be checked again by the session. Include positions to disambiguate names.
pub(super) fn duck_preview(
    ui: &mut Ui,
    name: &str,
    strip: &crate::vm::mixer::Strip,
    routes: &HashMap<TrackId, Route>,
) -> bool {
    ui.set_width(260.);
    let ids = crate::vm::mixer::recipe_targets(
        name,
        strip.track,
        strip.sources.iter().filter_map(|(id, label)| {
            routes
                .get(id)
                .is_some_and(|r| r.bus == Bus::Track)
                .then_some((*id, label.as_str()))
        }),
    );
    let Some((index, (_, source))) = strip
        .sources
        .iter()
        .enumerate()
        .find(|(_, (id, _))| *id == strip.track)
    else {
        return false;
    };
    let ghost = name == "ghost_kick_pump";
    ui.strong(format!("Trigger · {}. {source}", index + 1));
    if ghost {
        ui.colored_label(
            WARNING,
            "Mutes this track and its post-fader sends. Use a dedicated kick.",
        );
    }
    ui.separator();
    if ids.len() == 1 {
        ui.label("No matching tracks to duck");
        return false;
    }
    if ids.len() > 32 {
        ui.label("Too many matches. Choose up to 31 targets in a CLI recipe.");
        return false;
    }
    ui.label(format!("Duck {} tracks", ids.len() - 1));
    egui::ScrollArea::vertical()
        .max_height(210.)
        .show(ui, |ui| {
            for (i, (id, label)) in strip.sources.iter().enumerate() {
                if ids[1..].contains(id) {
                    ui.label(format!("{}. {label}", i + 1));
                }
            }
        });
    ui.separator();
    ui.button(if ghost {
        "Mute trigger and apply"
    } else {
        "Apply duck"
    })
    .clicked()
}

pub(super) fn send(
    ui: &mut Ui,
    rect: Rect,
    strip: &MixerStripData,
    bank: &MixerData,
    routes: &HashMap<TrackId, Route>,
    vm: Option<&crate::vm::mixer::Strip>,
    edit: &mut Option<RoutingEdit>,
) -> f32 {
    let track = strip.track_id;
    let tall = rect.height() >= 190.;
    let row = if tall {
        Rect::from_min_size(rect.min + vec2(5., 26.), vec2(rect.width() - 10., 21.))
    } else {
        Rect::from_min_size(rect.min + vec2(4., 4.), vec2(21., 20.))
    };
    let Some(&route) = routes.get(&track) else {
        if tall {
            ui.painter().text(
                row.center(),
                Align2::CENTER_CENTER,
                "Route error",
                theme::medium(11.),
                WARNING,
            );
        }
        return if tall { 26. } else { 0. };
    };
    let dest = |id| bank.tracks.iter().find(|t| t.track_id == id);
    let target = route.send.and_then(dest);
    let name = target.map_or(
        if route.send.is_some() {
            "Missing"
        } else {
            "Send"
        },
        |t| t.name.as_str(),
    );
    let button = ui
        .interact(row, ui.make_persistent_id("send"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    button.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!("Send from {}", strip.name),
        )
    });
    let tint = if target.is_some() {
        theme::signal::AQUA
    } else if route.send.is_some() {
        WARNING
    } else {
        TEXT_DIM
    };
    if tall {
        ui.painter().rect_filled(
            row,
            4,
            if button.hovered() || button.has_focus() {
                STROKE
            } else {
                theme::BG
            },
        );
        let amount = if route.send.is_some() {
            format!("{:.1}", route.send_db)
        } else {
            "+".into()
        };
        let mut slot = row.shrink(4.);
        ui.painter().text(
            slot.right_center(),
            Align2::RIGHT_CENTER,
            &amount,
            theme::medium(11.),
            tint,
        );
        slot.max.x -= if route.send.is_some() { 34. } else { 14. };
        super::super::track_title(
            ui,
            &button,
            slot,
            Align2::LEFT_CENTER,
            name,
            theme::medium(11.),
            TEXT,
        );
    } else if button.hovered() || button.has_focus() || target.is_some() {
        ui.painter()
            .rect_stroke(row, 4, Stroke::new(1., tint), StrokeKind::Inside);
    }
    egui::Popup::from_toggle_button_response(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(if vm.is_some() { 280. } else { 216. });
            ui.label(theme::signal::field(format!("{} · Send", strip.name)));
            let pending = button.id.with(("new pre", vm.map(|s| s.revision)));
            let mut pre = ui.data(|d| d.get_temp::<bool>(pending)).unwrap_or(false);
            if vm.is_some() && route.send.is_none() {
                ui.checkbox(&mut pre, "Pre")
                    .on_hover_text("Create a send before the channel fader");
                ui.data_mut(|d| d.insert_temp(pending, pre));
            }
            let change = |destination: Option<TrackId>, db| {
                if let Some(vm) = vm {
                    let value = destination.map(|target| crate::vm::mixer::SendSlot {
                        target,
                        db,
                        pre: vm.sends.first().map_or(pre, |slot| slot.pre),
                    });
                    return vm
                        .intent(crate::vm::mixer::Action::Send { index: 0, value })
                        .map(RoutingEdit::Intent);
                }
                Some(RoutingEdit::Send {
                    track,
                    previous: route,
                    destination,
                    db,
                })
            };
            if route.send.is_some() {
                // A routing change recompiles the graph. Commit once on release,
                // never once per pointer event. Key drafts by the source and send.
                let key =
                    button
                        .id
                        .with((route.send, route.send_db.to_bits(), vm.map(|s| s.revision)));
                let mut level = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(route.send_db);
                let r = ui.add(
                    egui::Slider::new(&mut level, -60. ..=if vm.is_some() { 6. } else { 0. })
                        .suffix(" dB")
                        .step_by(0.1),
                );
                ui.ctx()
                    .accesskit_node_builder(r.id, |n| n.set_label("Send level"));
                if r.dragged() {
                    ui.data_mut(|d| d.insert_temp(key, level));
                } else {
                    ui.data_mut(|d| d.remove::<f32>(key));
                    if (r.drag_stopped() || r.changed()) && level != route.send_db {
                        *edit = change(route.send, level);
                    }
                }
                if ui.button("Disconnect send").clicked() {
                    *edit = change(None, route.send_db);
                    ui.close();
                }
                ui.separator();
            }
            if let Some(vm) = vm {
                let key = button.id.with("show all sends");
                let mut expanded = ui.data(|d| d.get_temp(key)).unwrap_or(false);
                egui::ScrollArea::vertical()
                    .id_salt("routing options")
                    .max_height(315.)
                    .show(ui, |ui| {
                        if !vm.sends.is_empty()
                            && let Some(intent) = MixerView::send_controls(ui, vm, &mut expanded)
                        {
                            *edit = Some(RoutingEdit::Intent(intent));
                        }
                        ui.separator();
                        if let Some(intent) = MixerView::routing_controls(ui, vm) {
                            *edit = Some(RoutingEdit::Intent(intent));
                        }
                    });
                ui.data_mut(|d| d.insert_temp(key, expanded));
                if route.send.is_some() {
                    return;
                }
                ui.label("Add send to");
            }
            let mut count = 0;
            egui::ScrollArea::vertical()
                .max_height(184.)
                .show(ui, |ui| {
                    for t in &bank.tracks {
                        let Some(r) = routes.get(&t.track_id) else {
                            continue;
                        };
                        if t.track_id == track
                            || Some(t.track_id) == route.output
                            || r.bus == Bus::Track
                        {
                            continue;
                        }
                        count += 1;
                        let id = Some(t.track_id);
                        if ui.selectable_label(route.send == id, &t.name).clicked() {
                            *edit = change(id, route.send_db);
                            ui.close();
                        }
                    }
                });
            if count == 0 {
                ui.label("Use + Return to add a destination.");
            }
        });
    let output = route.output.and_then(dest).map_or("Master", |t| &t.name);
    button.on_hover_text(format!(
        "{:?} → {output}\nSend: {name} · {:.1} dB\nClick to edit",
        route.bus, route.send_db
    ));
    if tall { 26. } else { 0. }
}

impl MixerView {
    /// Adapter entry point; host merges these fields into the current patch.
    pub fn routing_controls(
        ui: &mut Ui,
        strip: &crate::vm::mixer::Strip,
    ) -> Option<crate::vm::mixer::Intent> {
        use crate::vm::mixer::Action;
        let mut edit = None;
        ui.push_id((strip.track, strip.revision, "routing"), |ui| {
            let mut duck = strip.duck;
            let selected = duck
                .source
                .and_then(|id| strip.sources.iter().find(|s| s.0 == id))
                .map_or("None", |s| s.1.as_str());
            ui.menu_button(format!("Duck source: {selected}"), |ui| {
                if ui.button("None").clicked() {
                    duck.source = None;
                    ui.close();
                }
                for (id, label) in strip.sources.iter() {
                    if *id != strip.track && ui.button(label).clicked() {
                        duck.source = Some(*id);
                        ui.close();
                    }
                }
            });
            let key = ui.make_persistent_id("duck preview");
            let mut draft = ui.data(|d| d.get_temp(key)).unwrap_or(duck);
            let amount = ui.add(egui::Slider::new(&mut draft.amount_db, 0.0..=24.).text("Duck dB"));
            let attack =
                ui.add(egui::Slider::new(&mut draft.attack_ms, 0.1..=50.).text("Attack ms"));
            let release =
                ui.add(egui::Slider::new(&mut draft.release_ms, 10.0..=1000.).text("Release ms"));
            // A new ghost source and its tap should commit together.
            let pending = ui.make_persistent_id("new ghost key");
            if strip.duck.source.is_none() {
                duck.muted_trigger = ui
                    .data(|d| d.get_temp(pending))
                    .unwrap_or(duck.muted_trigger);
            }
            ui.checkbox(&mut duck.muted_trigger, "Use muted trigger")
                .on_hover_text("Take the trigger before mute and the channel fader");
            if duck.source.is_none() && strip.duck.source.is_none() {
                ui.data_mut(|d| d.insert_temp(pending, duck.muted_trigger));
                duck.muted_trigger = strip.duck.muted_trigger;
            }
            let controls = [amount, attack, release];
            if controls.iter().any(|r| r.dragged()) {
                ui.data_mut(|d| d.insert_temp(key, draft));
            } else {
                ui.data_mut(|d| d.remove::<crate::vm::mixer::Duck>(key));
                if controls.iter().any(|r| r.drag_stopped() || r.changed()) {
                    duck = draft;
                }
                edit = strip.intent(Action::Duck(duck));
            }
        });
        edit
    }
}
