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

    pub fn take_recent(ctx: &egui::Context) -> Option<String> {
        ctx.data_mut(|m| m.remove_temp::<String>(egui::Id::unique("browser recent")))
    }
}

impl Sample {
    pub(super) fn matches_term(&self, term: &str) -> bool {
        let Some((field, query)) = term.split_once(':') else {
            return self.search.contains(term);
        };
        match field {
            "key" => self.key.eq_ignore_ascii_case(query),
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
        if popup || !r.enabled() || ui.ctx().text_edit_focused() {
            return;
        }
        if r.drag_started() {
            r.dnd_set_drag_payload(self.kind);
        }
        if r.clicked() {
            match self.kind {
                SoundKind::Device(k) => actions.push(DockAction::Insert(k.label().into())),
                SoundKind::Chain(name) => {
                    actions.push(DockAction::Chain(super::super::ChainAction::Factory(name)))
                }
                SoundKind::Inspire(_) => actions.push(if view.null_audio {
                    DockAction::InspectSound(self.path.clone())
                } else {
                    self.preview_action(view.preview.as_deref() == Some(&self.path))
                }),
                SoundKind::Style(id) => ui
                    .ctx()
                    .copy_text(format!("rizzdaw-cli new-song --style {id} --out Song")),
                _ => return,
            }
            ui.ctx()
                .data_mut(|m| m.insert_temp(egui::Id::unique("browser recent"), self.path.clone()));
        }
        r.on_hover_text(match self.kind {
            SoundKind::Style(_) => "Copy the New from style CLI command",
            SoundKind::Inspire(_) => "Audition at the selected root and project tempo",
            _ => "Click or Enter to insert on the selected track",
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
