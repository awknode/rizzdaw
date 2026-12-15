use super::super::{LibraryAction, LibraryTarget};
use super::*;
use rizz_core::{
    DeviceId, DeviceKind,
    edit::{DeviceTarget, EditCommand},
};

impl SoundKind {
    /// Track append and device-slot insertion share a typed command sequence.
    /// The receiving controller applies all stages in one transaction.
    pub fn insert_at(self, target: DeviceTarget, index: usize) -> Option<Vec<EditCommand>> {
        let mut commands = Vec::new();
        match self {
            Self::Device(kind) if !rizz_dsp::builtin_params(kind).is_empty() => {
                commands.push(EditCommand::AddDevice {
                    target,
                    index,
                    id: DeviceId::new(),
                    kind: DeviceKind::Builtin(kind),
                })
            }
            Self::Chain(name) => {
                let stages = rizz_dsp::chains::FACTORY.iter().find(|c| c.1 == name)?.2;
                for (offset, &(kind, settings)) in stages.iter().enumerate() {
                    let id = DeviceId::new();
                    commands.push(EditCommand::AddDevice {
                        target,
                        index: index.checked_add(offset)?,
                        id,
                        kind: DeviceKind::Builtin(kind),
                    });
                    commands.extend(settings.iter().map(|&(key, value)| EditCommand::SetParam {
                        device: id,
                        key: key.into(),
                        value,
                    }));
                }
            }
            _ => return None,
        }
        Some(commands)
    }

    pub fn audition_key(ctx: &egui::Context) -> u8 {
        ctx.data(|m| {
            m.get_temp::<u8>(egui::Id::unique("audition root"))
                .unwrap_or(60)
        })
    }
}

impl Sample {
    pub(super) fn matches_term(&self, term: &str) -> bool {
        let Some((field, query)) = term.split_once(':') else {
            return self.search.contains(term);
        };
        match field {
            "key" => self
                .key
                .split_whitespace()
                .any(|k| k.eq_ignore_ascii_case(query)),
            "type" => {
                self.category.eq_ignore_ascii_case(query)
                    || self
                        .category
                        .trim_end_matches('s')
                        .eq_ignore_ascii_case(query)
            }
            "character" | "genre" => self
                .tags
                .split([' ', ',', ';'])
                .any(|v| v.eq_ignore_ascii_case(query)),
            _ => self.search.contains(term),
        }
    }

    pub(super) fn native_row(
        &self,
        ui: &mut Ui,
        view: &LibraryView,
        popup: bool,
        actions: &mut Vec<DockAction>,
    ) {
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
        let mut main = rect.shrink2(vec2(6., 2.));
        let fav = egui::Rect::from_center_size(main.left_center() + vec2(13., 0.), vec2(26., 26.));
        main.min.x += 32.;
        let saved = view.favorites.contains(&self.path);
        let label = format!(
            "{} {}",
            if saved { "Unfavorite" } else { "Favorite" },
            self.name
        );
        if ui
            .put(
                fav,
                Button::icon(Icon::Sparkles, label).icon_tint(if saved {
                    theme::WARNING
                } else {
                    TEXT_DIM
                }),
            )
            .clicked()
            && !popup
        {
            actions.push(DockAction::Favorite(self.path.clone()));
        }
        let r = ui.interact(
            main,
            ui.scope_id().with("catalog entry"),
            Sense::click_and_drag(),
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &self.name));
        if r.hovered() || r.has_focus() {
            ui.painter().rect_filled(main, 4., theme::RAISED);
        }
        if r.has_focus() {
            theme::paint_focus_ring(ui.painter(), main, RADIUS_CONTROL);
        }
        let p = ui.painter().with_clip_rect(main);
        p.text(
            main.left_center() - vec2(0., 8.),
            Align2::LEFT_CENTER,
            &self.name,
            theme::body(theme::FONT_BODY),
            TEXT,
        );
        p.text(
            main.left_center() + vec2(0., 9.),
            Align2::LEFT_CENTER,
            format!("{} · {}", self.category, self.tags),
            theme::body(11.),
            TEXT_DIM,
        );
        if popup || !r.enabled() || ui.ctx().text_edit_focused() || !ui.input(|i| i.focused) {
            return;
        }
        if r.drag_started() && !matches!(self.kind, SoundKind::Style(_)) {
            r.dnd_set_drag_payload(self.kind);
        }
        let pressed = |key| {
            r.has_focus() && ui.input(|i|i.modifiers.is_none()&&i.events.iter().any(|e|matches!(e,egui::Event::Key{key:k,pressed:true,repeat:false,..} if *k==key)))
        };
        let enter = pressed(egui::Key::Enter);
        let space = pressed(egui::Key::Space);
        if enter
            || space
            || r.clicked_by(egui::PointerButton::Primary)
            || (r.clicked()
                && !ui.input(|i| i.key_down(egui::Key::Enter) || i.key_down(egui::Key::Space)))
        {
            match self.kind {
                SoundKind::Style(_) => {
                    LibraryAction::send(ui.ctx(), self.kind, LibraryTarget::NewSong)
                }
                _ if enter => LibraryAction::send(ui.ctx(), self.kind, LibraryTarget::Selected),
                SoundKind::Device(_) | SoundKind::Chain(_) if !space => {
                    LibraryAction::send(ui.ctx(), self.kind, LibraryTarget::Selected)
                }
                SoundKind::Inspire(_) | SoundKind::Device(_) | SoundKind::Chain(_) => {
                    actions.push(if view.null_audio {
                        DockAction::InspectSound(self.path.clone())
                    } else {
                        self.preview_action(view.preview.as_deref() == Some(&self.path))
                    })
                }
                _ => return,
            }
        }
        r.on_hover_text(match self.kind {
            SoundKind::Style(_) => "Create and open a fresh song with the companion CLI",
            SoundKind::Inspire(_) => "Click to audition · Enter to assign · Drag to a track",
            _ => "Space to audition · Click or Enter to insert on the selected track",
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_drop_on_empty_device_slot_emits_exact_owner_and_index() {
        use crate::views::devices::{DeviceChainData, DeviceChainView};
        use egui_kittest::{Harness, kittest::Queryable};
        let target = DeviceTarget::Track(rizz_core::TrackId::new());
        let data = DeviceChainData {
            target,
            owner_name: None,
            sample_rate: 48000,
            devices: vec![],
            available_devices: vec![],
        };
        let mut view = DeviceChainView::new();
        let mut h = Harness::builder()
            .with_size(vec2(700., 300.))
            .with_context_setup(theme::install)
            .build_ui_state(
                move |ui, received| {
                    view.show(ui, &data);
                    if let Some(action) = LibraryAction::take(ui.ctx()) {
                        *received = Some(action);
                    }
                },
                None,
            );
        h.run_steps(3);
        let pos = h
            .get_by_label("Insert device at position 1")
            .rect()
            .center();
        h.event(egui::Event::PointerMoved(pos));
        h.run_steps(2);
        egui::DragAndDrop::set_payload(&h.ctx, SoundKind::Chain("Slate Punch"));
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        });
        h.run_steps(2);
        assert!(
            matches!(*h.state(),Some(LibraryAction{kind:SoundKind::Chain("Slate Punch"),target:LibraryTarget::Slot(t,0,None)}) if t==target)
        );
    }
    #[test]
    fn browser_slot_commands_target_exact_track_and_bind_each_stage() {
        let track = rizz_core::TrackId::new();
        let target = DeviceTarget::Track(track);
        let actions = SoundKind::Chain("Slate Punch")
            .insert_at(target, 3)
            .unwrap();
        let mut stages = vec![];
        for action in actions {
            match action {
                EditCommand::AddDevice {
                    target: t,
                    index,
                    id,
                    kind: DeviceKind::Builtin(k),
                } => {
                    assert_eq!(t, target);
                    assert_eq!(index, 3 + stages.len());
                    stages.push((id, k));
                }
                EditCommand::SetParam { device, .. } => {
                    assert_eq!(device, stages.last().unwrap().0)
                }
                _ => panic!("unexpected edit"),
            }
        }
        assert_eq!(stages[0].1, rizz_core::BuiltinKind::Shaper);
        assert_eq!(stages[1].1, rizz_core::BuiltinKind::Pump);
        assert_ne!(stages[0].0, stages[1].0);
        assert!(SoundKind::Audio.insert_at(target, 3).is_none());
        assert!(SoundKind::Chain("unknown").insert_at(target, 3).is_none());
    }
    #[test]
    fn browser_filters_combine_and_sort_stably() {
        let items = Arc::new(Vec::from(["Zulu", "Alto", "Other"].map(|name| {
            let mut s = Sample::new(name.into(), name);
            s.key = if name == "Other" { "C" } else { "Am" }.into();
            s.tags = "house bright".into();
            s.index_metadata();
            s
        })));
        let mut results = Results {
            sort: 1,
            ..Default::default()
        };
        results.update(&items, "type:sample genre:house character:bright key:am");
        assert_eq!(results.rows, [1, 0]);
        results.update(&items, "genre:house character:dark");
        assert!(results.rows.is_empty());
    }
}
