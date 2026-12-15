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
    /// Factory identity is the full catalog name, including any slash in a
    /// division. The path is a shelf key, never a filesystem lookup.
    pub fn forge(p: &'static rizz_dsp::forge::presets::Preset) -> Self {
        let note = |key: u8| {
            let pitch = ROOTS[usize::from(key % 12)];
            format!("{pitch}{}", i16::from(key / 12) - 1)
        };
        let [lo, hi] = p.key_range;
        let mut item = Self::new(format!("rizz://Forge/{}", p.name), "");
        item.kind = SoundKind::Forge(p.name);
        item.name = p.name.into();
        item.category = "Forge".into();
        item.factory = true;
        item.forge = Some(p);
        item.key = format!("{}–{}", note(lo), note(hi));
        item.tags = format!("{} · {} · {} · {}", p.bank, p.genre, p.character, item.key);
        item.index_metadata();
        item.search.push(' ');
        item.search.push_str(&normalize(&p.tags.join(" ")));
        item
    }

    pub(super) fn matches_term(&self, term: &str) -> bool {
        let Some((field, query)) = term.split_once(':') else {
            return self.search.contains(term);
        };
        if let Some(p) = self.forge {
            let tag = |value: &str| {
                value
                    .split_whitespace()
                    .any(|word| word.eq_ignore_ascii_case(query))
            };
            match field {
                "genre" => return tag(p.genre),
                "character" => return tag(p.character),
                "bank" => {
                    return tag(p.bank)
                        || p.tags
                            .first()
                            .is_some_and(|s| s.eq_ignore_ascii_case(query));
                }
                "key" => {
                    let [lo, hi] = p.key_range;
                    let pitch_len = if query.as_bytes().get(1) == Some(&b'#') {
                        2
                    } else {
                        1
                    };
                    let Some((pitch, octave)) = query.split_at_checked(pitch_len) else {
                        return false;
                    };
                    let Some(i) = ROOTS
                        .iter()
                        .position(|root| root.eq_ignore_ascii_case(pitch))
                    else {
                        return false;
                    };
                    if octave.is_empty() {
                        return (lo..=hi).any(|k| usize::from(k % 12) == i);
                    }
                    return octave.parse::<i8>().is_ok_and(|n| {
                        let key = (i16::from(n) + 1) * 12 + i as i16;
                        (i16::from(lo)..=i16::from(hi)).contains(&key)
                    });
                }
                _ => {}
            }
        }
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
        width: f32,
    ) {
        let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::hover());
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
        if r.drag_started() && !matches!(self.kind, SoundKind::Style(_) | SoundKind::DrumKit(_)) {
            r.dnd_set_drag_payload(self.kind);
        }
        if let Some(activation) = super::activation(ui, &r, popup) {
            let enter = activation == super::Activation::Apply;
            let space = activation == super::Activation::Audition;
            match self.kind {
                SoundKind::Style(_) if !space => {
                    LibraryAction::send(ui.ctx(), self.kind, LibraryTarget::NewSong)
                }
                _ if enter => LibraryAction::send(ui.ctx(), self.kind, LibraryTarget::Selected),
                SoundKind::Device(_) | SoundKind::Chain(_) if !space => {
                    LibraryAction::send(ui.ctx(), self.kind, LibraryTarget::Selected)
                }
                SoundKind::Style(_)
                | SoundKind::Inspire(_)
                | SoundKind::Forge(_)
                | SoundKind::Device(_)
                | SoundKind::Chain(_)
                | SoundKind::MusicRack(_)
                | SoundKind::DrumKit(_) => {
                    let active = view.preview.as_deref() == Some(&self.path);
                    // A second Space also cancels an in-flight silent render.
                    actions.push(if view.null_audio && !active {
                        DockAction::InspectSound(self.path.clone())
                    } else {
                        self.preview_action(active)
                    });
                }
                _ => return,
            }
        }
        r.on_hover_text(match self.kind {
            SoundKind::Style(_) => "Space to audition · Click or Enter to create a fresh song",
            SoundKind::DrumKit(_) => "Click or Space to audition · Enter to load in Drums",
            SoundKind::Forge(_) => {
                "Click or Space to audition · Enter or drag to a track to open a Forge draft"
            }
            SoundKind::MusicRack(_) | SoundKind::Inspire(_) => {
                "Click to audition · Enter to assign · Drag to a track"
            }
            _ => "Space to audition · Click or Enter to insert on the selected track",
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_forge_fields_ranges_tag_sorts_and_shelves() {
        let items = Arc::new(
            rizz_dsp::forge::presets::ALL
                .iter()
                .map(Sample::forge)
                .collect::<Vec<_>>(),
        );
        let mut r = Results::default();
        r.update(
            &items,
            "TYPE:forge bank:wobble genre:dubstep character:growl key:C#1",
        );
        assert!(r.rows.len() > 1);
        assert!(
            r.rows
                .iter()
                .all(|&i| items[i].forge.unwrap().character == "growl")
        );
        for query in [
            "genre:growl",
            "character:dubstep",
            "bank:wobble key:F3",
            "key:🎹",
        ] {
            r.update(&items, query);
            assert!(r.rows.is_empty(), "{query}");
        }
        r.update(&items, "type:forge 1/8T wide key:E3");
        assert_eq!(r.rows.len(), 1);
        assert_eq!(items[r.rows[0]].path, "rizz://Forge/Wobble 1/8T");
        for sort in [4, 5] {
            let mut sorted = Results {
                sort,
                ..Default::default()
            };
            sorted.update(&items, "type:forge");
            let key = |i: usize| {
                let p = items[i].forge.unwrap();
                (
                    if sort == 4 { p.genre } else { p.character },
                    normalize(p.name),
                )
            };
            assert!(sorted.rows.windows(2).all(|w| key(w[0]) <= key(w[1])));
        }
        let pins = Arc::new(vec![items[3].path.clone(), items[0].path.clone()]);
        let mut shelf = Results {
            shelf: 3,
            favorites: Arc::downgrade(&pins),
            ..Default::default()
        };
        shelf.update(&items, "forge");
        assert_eq!(shelf.rows, [0, 3]);
        let mut recent = Results {
            shelf: 4,
            recent: Arc::downgrade(&pins),
            sort: 4,
            ..Default::default()
        };
        recent.update(&items, "forge");
        assert_eq!(recent.rows, [3, 0]);
    }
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
