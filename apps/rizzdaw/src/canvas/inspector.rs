use super::*;

impl Canvas {
    pub(super) fn level(
        &mut self,
        session: &mut Session,
        response: &egui::Response,
        action: Action,
    ) {
        if response.drag_started() {
            self.result(session.apply(Action::BeginGesture("Balance mix".into())));
        }
        if response.changed() {
            self.result(session.apply(action));
        }
        if response.drag_stopped()
            && let Err(e) = session.apply(Action::EndGesture)
        {
            self.error = Some(e);
        }
    }

    pub(super) fn inspector(&mut self, ui: &mut Ui, session: &mut Session, g: &Graph, i: usize) {
        let n = &g.nodes[i];
        ui.spacing_mut().slider_width = 140.;
        ui.spacing_mut().interact_size.y = 26.;
        let mut start_rename = false;
        ui.horizontal(|ui| {
            ui.add(n.icon().image(17., n.color));
            ui.label(
                RichText::new(n.kind())
                    .font(theme::semibold(12.))
                    .color(n.color),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if session.read_only() {
                    ui.colored_label(GOLD, "Read only");
                } else {
                    if n.id.is_some() && self.rename.is_none() {
                        start_rename = ui.small_button("Rename").clicked();
                    }
                    ui.colored_label(DIM, "Selected card");
                }
            });
        });
        egui::ComboBox::from_id_salt("select-card")
            .width(ui.available_width())
            .truncate()
            .selected_text(
                RichText::new(&n.name)
                    .font(theme::semibold(20.))
                    .color(TEXT),
            )
            .show_ui(ui, |ui| {
                for (idx, item) in g.nodes.iter().enumerate() {
                    if ui
                        .selectable_label(idx == i, format!("{:02}   {}", idx + 1, item.name))
                        .clicked()
                    {
                        self.select(item.id);
                        self.reveal = true;
                    }
                }
            })
            .response
            .on_hover_text("Select any card by name");
        if let Some(id) = n.id
            && self.selected == Some(id)
            && !session.read_only()
        {
            if start_rename {
                self.rename = Some(n.name.clone());
                self.error = None;
            }
            if let Some(name) = &mut self.rename {
                let (apply, cancel) = ui
                    .horizontal(|ui| {
                        ui.spacing_mut().button_padding.x = 6.;
                        let field = ui.add(
                            egui::TextEdit::singleline(name)
                                .id_salt(("track-name", id))
                                .hint_text("Track name")
                                .desired_width(ui.available_width() - 136.),
                        );
                        if start_rename {
                            field.request_focus();
                        }
                        let enter = self.focused
                            && field.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        (
                            ui.button("Apply").clicked() || enter,
                            ui.button("Cancel").clicked(),
                        )
                    })
                    .inner;
                if cancel {
                    self.rename = None;
                    self.error = None;
                } else if apply {
                    let result = session.rename_mix_track(id, name);
                    if result.is_ok() {
                        self.rename = None;
                    }
                    self.result(result);
                }
            }
        }
        if session.read_only() {
            ui.disable();
        }
        let mut db = n.volume;
        let response = slider(ui, "Volume", &mut db, -60.0..=6., " dB")
            .on_hover_text("How loud this sound is. 0 dB leaves it unchanged.");
        self.level(
            session,
            &response,
            if n.id.is_some() {
                Action::SetTrackVolume(i, db)
            } else {
                Action::SetMasterVolume(db)
            },
        );
        let Some(id) = n.id else {
            ui.separator();
            ui.colored_label(TEAL, "Everything comes together here.");
            ui.colored_label(
                DIM,
                "If the meter turns pink, lower the volume to avoid distortion.",
            );
            return;
        };
        let mut pan = n.pan * 100.;
        let response = slider(ui, "Pan", &mut pan, -100.0..=100., "%")
            .on_hover_text("Move left (negative) or right (positive). 0 is the center.");
        self.level(session, &response, Action::SetTrackPan(i, pan / 100.));
        ui.horizontal(|ui| {
            let size = vec2((ui.available_width() - 8.) / 2., 30.);
            for (name, on, c, hint, action) in [
                (
                    "Mute",
                    n.mute,
                    PINK,
                    "Silence this card",
                    Action::SetMute(i, !n.mute),
                ),
                (
                    "Solo",
                    n.solo,
                    GOLD,
                    "Listen to this card and its connections",
                    Action::SetSolo(i, !n.solo),
                ),
            ] {
                if ui
                    .add(
                        Button::new(RichText::new(name).font(theme::semibold(13.)).color(if on {
                            BG
                        } else {
                            TEXT
                        }))
                        .fill(if on { c } else { RAISED })
                        .min_size(size),
                    )
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.result(session.apply(action));
                }
            }
        });
        ui.add_space(3.);
        ui.separator();
        if n.patch.role != Role::Track {
            let receiving = g
                .edges
                .iter()
                .filter(|(_, j, k)| *j == i && !matches!(k, Route::Space | Route::Key))
                .count();
            let description = match n.patch.role {
                Role::Group if n.routing.role == rizz_engine::mix::v2::Role::Return => {
                    "Send a copy here and add effects to this empty return."
                }
                Role::Group => {
                    "Set another card’s sound to this group to balance several tracks together."
                }
                Role::Echo => "Send a copy here for rhythmic repeats. Only the echoes come out.",
                _ => "Send a copy here for a sense of depth. Only the room sound comes out.",
            };
            ui.colored_label(
                n.color,
                if receiving == 0 {
                    "Waiting for sound".to_owned()
                } else {
                    format!("Connected inputs: {receiving}")
                },
            );
            ui.colored_label(DIM, description);
        }
        let (mut patch, mut commit) = routes(ui, g, i);
        commit |= automation::editor(
            ui,
            &mut patch,
            playhead(session),
            session.doc().end_ticks().max(4 * 3840),
        );
        if commit && patch != n.patch {
            self.result(session.set_mix_patch(id, patch));
        }
        if n.patch.role != Role::Track {
            ui.separator();
            if self.removing == Some(id) {
                ui.colored_label(GOLD, "Remove this card and its settings?");
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.removing = None;
                    }
                    if ui.button("Confirm removal").clicked() {
                        self.removing = None;
                        self.result(
                            session.apply(Action::Edit(EditCommand::RemoveTrack { track: id })),
                        );
                    }
                });
            } else if ui
                .button(RichText::new("Remove card").color(PINK))
                .on_hover_text("Remove this group or effect from the project")
                .clicked()
            {
                self.removing = Some(id);
            }
        }
    }
}

#[test]
fn rename_commits_only_on_confirmation() {
    use egui_kittest::{Harness, kittest::Queryable};
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = Session::new(&crate::AppOptions {
        null_audio: true,
        paths: Some(crate::AppPaths::under(dir.path())),
        ..Default::default()
    })
    .unwrap();
    s.add_mix_bus(Role::Echo).unwrap();
    let mut canvas = Canvas::default();
    canvas.open();
    let mut h = Harness::builder()
        .with_size(vec2(1280., 720.))
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, (map, s): &mut (Canvas, Session)| map.ui(ui, s),
            (canvas, s),
        );
    h.run_steps(3);
    for key in [egui::Key::Escape, egui::Key::Enter] {
        h.get_by_label("Rename").click();
        h.run_steps(3);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        h.event(egui::Event::Text("Wide echoes".into()));
        h.run_steps(2);
        assert_eq!(h.state().1.doc().tracks[0].name, "Echo 1");
        h.key_press(key);
        h.run_steps(3);
        assert!(h.state().0.visible());
    }
    assert_eq!(h.state().1.doc().tracks[0].name, "Wide echoes");
    assert_eq!(h.state().1.undo_len(), 2);
}

fn slider(
    ui: &mut Ui,
    name: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> egui::Response {
    ui.horizontal(|ui| {
        let label = ui.add_sized(
            vec2(68., 24.),
            egui::Label::new(RichText::new(name).color(TEXT)).halign(Align::Min),
        );
        ui.add(
            egui::Slider::new(value, range)
                .clamping(egui::SliderClamping::Edits)
                .suffix(suffix)
                .fixed_decimals(if suffix == "%" { 0 } else { 1 }),
        )
        .labelled_by(label.id)
    })
    .inner
}

fn routes(ui: &mut Ui, g: &Graph, i: usize) -> (Patch, bool) {
    let mut patch = g.nodes[i].patch.clone();
    let mut commit = false;
    for route in [Route::Main, Route::Copy, Route::Space] {
        commit |= picker(ui, g, i, route, &mut patch);
    }
    let model = &g.nodes[i].routing;
    let name = |id| {
        g.find(Some(id))
            .map_or("Missing track", |j| g.nodes[j].name.as_str())
    };
    let tap = |t| {
        if t == rizz_engine::mix::v2::Tap::PreFader {
            "before"
        } else {
            "after"
        }
    };
    for send in &model.sends {
        ui.colored_label(
            DIM,
            format!(
                "Send {:.1} dB to {} {} the fader.",
                send.db,
                name(send.target),
                tap(send.tap)
            ),
        );
    }
    if let Some(source) = model.duck_from {
        ui.colored_label(
            DIM,
            format!(
                "{} triggers ducking {} its fader ({} ms attack, {} ms release).",
                name(source),
                tap(model.duck.key_tap),
                model.duck.attack_ms,
                model.duck.release_ms
            ),
        );
    }
    for key in &model.device_keys {
        ui.colored_label(
            DIM,
            format!(
                "{} feeds the device key {} its fader without adding audio.",
                name(key.source),
                tap(key.tap)
            ),
        );
    }
    (patch, commit)
}

/// Snapshot used by the arrangement inspector. Share all route eligibility,
/// cycle hints and amount controls with the full Mix Map.
pub(crate) struct Routing(Graph);

impl Routing {
    pub(crate) fn read(session: &Session) -> Result<Self, String> {
        Graph::read(session).map(Self)
    }

    pub(crate) fn show(&self, ui: &mut Ui, track: TrackId) -> Option<Patch> {
        let i = self.0.find(Some(track))?;
        ui.spacing_mut().slider_width = (ui.available_width() - 162.).max(54.);
        let (patch, changed) = routes(ui, &self.0, i);
        changed.then_some(patch)
    }
}

fn picker(ui: &mut Ui, g: &Graph, i: usize, route: Route, patch: &mut Patch) -> bool {
    let (title, off, hint) = match route {
        Route::Key => return false,
        Route::Main => (
            "Sound goes to",
            "Final mix",
            "Choose a group to control tracks together.",
        ),
        Route::Copy => (
            "Also send a copy",
            "Off",
            "Add echo or room without losing the original.",
        ),
        Route::Space => (
            "Make space for",
            "Off",
            "Turn this down when another track plays.",
        ),
    };
    let color = route.color(TEAL);
    let current = route.get(patch);
    let mut next = current;
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(theme::semibold(14.)).color(color));
        if current.is_some() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .small_button(if route == Route::Main {
                        "Reset"
                    } else {
                        "Disconnect"
                    })
                    .on_hover_text(format!("Set {title} to {off}"))
                    .clicked()
                {
                    next = None;
                }
            });
        }
    });
    let selected = current.and_then(|id| g.find(Some(id))).map_or(
        if current.is_some() {
            "Missing card · choose another"
        } else {
            off
        },
        |idx| g.nodes[idx].name.as_str(),
    );
    egui::ComboBox::from_id_salt((g.nodes[i].id, route))
        .width(ui.available_width())
        .truncate()
        .selected_text(RichText::new(selected).color(TEXT))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut next, None, off);
            let valid = g.eligible(i, route);
            let mut count = 0;
            for (j, n) in g.nodes.iter().enumerate() {
                if j == i
                    || n.id.is_none()
                    || (route != Route::Space && n.patch.role == Role::Track)
                    || (route == Route::Main && n.patch.role != Role::Group)
                {
                    continue;
                }
                count += 1;
                let label = format!("{:02}   {}", j + 1, n.name);
                match valid[j] {
                    Ok(()) => {
                        ui.selectable_value(&mut next, n.id, label);
                    }
                    Err(e) => {
                        ui.add_enabled(false, Button::new(label))
                            .on_disabled_hover_text(e);
                    }
                }
            }
            if count == 0 {
                ui.colored_label(
                    DIM,
                    match route {
                        Route::Main => "Add a group in Mix Map first.",
                        Route::Copy => "Add a group, echo or room first.",
                        Route::Space | Route::Key => "Add another track first.",
                    },
                );
            }
        })
        .response
        .on_hover_text(format!("{title}: {hint}"));
    if next != current {
        route.set(patch, next);
        return true;
    }
    if current.is_some() && route != Route::Main {
        let copy = route == Route::Copy;
        let id = ui.scope_id().with((g.nodes[i].id, route, "amount"));
        let field = if copy {
            &mut patch.send_db
        } else {
            &mut patch.duck_db
        };
        let mut amount = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(*field);
        let response = slider(
            ui,
            if copy { "Copy level" } else { "Lower by" },
            &mut amount,
            if copy {
                -60.0..=if g.nodes[i].patch.send_db > 0. {
                    6.
                } else {
                    0.
                }
            } else {
                0.0..=24.
            },
            " dB",
        )
        .on_hover_text(hint);
        if response.dragged() {
            ui.data_mut(|d| d.insert_temp(id, amount));
        } else {
            ui.data_mut(|d| d.remove::<f32>(id));
            if response.changed() || response.drag_stopped() {
                *field = amount;
                return true;
            }
        }
    } else {
        ui.label(RichText::new(hint).font(theme::body(12.)).color(DIM));
    }
    ui.add_space(3.);
    false
}
