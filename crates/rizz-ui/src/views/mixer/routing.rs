//! Project only the routing fields the strip needs. The host owns graph
//! validation and merges edits with the current patch (including automation).
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    Track,
    Group,
    Echo,
    Room,
}

impl Bus {
    pub(super) fn icon(self) -> Icon {
        match self {
            Self::Track => Icon::AudioWaveform,
            Self::Group => Icon::Folder,
            Self::Echo => Icon::Repeat,
            Self::Room => Icon::Activity,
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RoutingEdit {
    Add(Bus),
    Send {
        track: TrackId,
        previous: Route,
        destination: Option<TrackId>,
        db: f32,
    },
}

pub(super) fn send(
    ui: &mut Ui,
    rect: Rect,
    strip: &MixerStripData,
    bank: &MixerData,
    routes: &HashMap<TrackId, Route>,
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
    egui::Popup::from_toggle_button_response(&button).show(|ui| {
        ui.set_width(216.);
        ui.label(theme::signal::field(format!("{} · Send", strip.name)));
        let change = |destination, db| {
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
            let key = button.id.with((route.send, route.send_db.to_bits()));
            let mut level = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(route.send_db);
            let r = ui.add(
                egui::Slider::new(&mut level, -60. ..=0.)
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
