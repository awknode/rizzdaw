//! Files tab. Keep the host's immutable snapshot and filter only on change.
use std::sync::{Arc, Weak};

use super::{
    ACCENT_A, Align2, DockAction, FileDragPayload, Icon, RADIUS_CONTROL, Sense, TEXT, TEXT_DIM, Ui,
    theme,
};

#[derive(Debug)]
pub struct Sample {
    pub path: String,
    name: String,
    directory: String,
    key: String,
}

impl Sample {
    /// Constructed on the index worker. Keep the exact path for import.
    pub fn new(path: String, relative: &str) -> Self {
        let (directory, name) = relative
            .rsplit_once(std::path::MAIN_SEPARATOR)
            .unwrap_or(("", relative));
        Self {
            path,
            name: name.into(),
            directory: directory.into(),
            key: normalize(relative),
        }
    }
}

fn normalize(text: &str) -> String {
    text.replace('\\', "/").to_lowercase()
}

#[derive(Debug, Default, Clone)]
pub struct LibraryView {
    pub folder: Option<Arc<str>>,
    pub samples: Arc<Vec<Sample>>,
    pub status: String,
    pub preview: Option<Arc<str>>,
    pub loading: bool,
    pub null_audio: bool,
}

#[derive(Debug, Default)]
pub(super) struct Results {
    index: Weak<Vec<Sample>>,
    query: String,
    rows: Vec<usize>,
}

impl Results {
    fn update(&mut self, samples: &Arc<Vec<Sample>>, query: &str) -> bool {
        if self.query == query && self.index.ptr_eq(&Arc::downgrade(samples)) {
            return false;
        }
        self.index = Arc::downgrade(samples);
        query.clone_into(&mut self.query);
        let normalized = normalize(query);
        let terms: Vec<_> = normalized.split_whitespace().collect();
        self.rows.clear();
        self.rows.extend(
            samples.iter().enumerate().filter_map(|(i, sample)| {
                terms.iter().all(|&t| sample.key.contains(t)).then_some(i)
            }),
        );
        true
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        view: &LibraryView,
        query: &str,
        actions: &mut Vec<DockAction>,
    ) {
        ui.horizontal(|ui| {
            ui.add_space(8.);
            if ui.button("Choose folder…").clicked() {
                actions.push(DockAction::ChooseFolder);
            }
            if view.folder.is_some() && ui.button("Refresh").clicked() {
                actions.push(DockAction::RefreshFolder);
            }
        });
        let Some(folder) = &view.folder else {
            let rect = ui.available_rect_before_wrap();
            if rect.height() >= 96. {
                super::toasts::empty_state(
                    ui,
                    rect,
                    Icon::FileAudio,
                    "No audio files",
                    "Choose a folder with audio",
                );
            }
            return;
        };
        let changed = self.update(&view.samples, query);
        let status = if view.status.is_empty() {
            format!("{} / {} samples", self.rows.len(), view.samples.len())
        } else {
            view.status.clone()
        };
        ui.horizontal(|ui| {
            ui.add_space(8.);
            ui.add(egui::Label::new(egui::RichText::new(&status).small()).truncate())
                .on_hover_text(format!("{folder}\n{status}"));
        });
        if let Some(path) = &view.preview {
            ui.horizontal(|ui| {
                ui.add_space(8.);
                if ui.button("Stop").clicked() {
                    actions.push(DockAction::StopPreview);
                }
                let name = path
                    .rsplit(std::path::MAIN_SEPARATOR)
                    .next()
                    .unwrap_or(path);
                let label = if view.loading { "Loading" } else { "Playing" };
                ui.add(egui::Label::new(format!("{label} · {name}")).truncate())
                    .on_hover_text(path.as_ref());
            });
        }
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("samples")
            .auto_shrink([false, false]);
        if changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, 40., self.rows.len(), |ui, rows| {
            for row in rows {
                let sample = &view.samples[self.rows[row]];
                ui.push_id(&sample.path, |ui| sample.row(ui, view, actions));
            }
        });
    }
}

impl Sample {
    fn row(&self, ui: &mut Ui, view: &LibraryView, actions: &mut Vec<DockAction>) {
        let active = view.preview.as_deref() == Some(&self.path);
        let (row, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.), Sense::hover());
        let mut main = row;
        main.max.x -= 32.;
        let mut add = row;
        add.min.x = main.right();
        let response = ui.interact(main, ui.scope_id().with("sample"), Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &self.name));
        if response.drag_started() {
            response.dnd_set_drag_payload(FileDragPayload {
                path: self.path.clone(),
            });
        }
        if response.clicked() && !view.null_audio {
            actions.push(if active {
                DockAction::StopPreview
            } else {
                DockAction::Preview(self.path.clone())
            });
        }
        if response.has_focus() {
            theme::paint_focus_ring(ui.painter(), main, RADIUS_CONTROL);
        }
        let tint = if active || response.hovered() {
            ACCENT_A
        } else {
            TEXT_DIM
        };
        let icon = egui::Rect::from_center_size(
            main.left_center() + egui::vec2(16., 0.),
            egui::Vec2::splat(14.),
        );
        if active {
            ui.painter().rect_filled(icon.shrink(2.), 2., tint);
        } else {
            (if view.null_audio {
                Icon::FileAudio
            } else {
                Icon::Play
            })
            .paint(ui, icon, 14., tint);
        }
        let painter = ui.painter().with_clip_rect(main);
        let origin = main.left_center() + egui::vec2(30., 0.);
        let nested = !self.directory.is_empty();
        painter.text(
            origin - egui::vec2(0., if nested { 8. } else { 0. }),
            Align2::LEFT_CENTER,
            &self.name,
            theme::body(theme::FONT_BODY),
            if active { ACCENT_A } else { TEXT },
        );
        if nested {
            painter.text(
                origin + egui::vec2(0., 9.),
                Align2::LEFT_CENTER,
                &self.directory,
                theme::body(11.),
                TEXT_DIM,
            );
        }
        let hint = if view.null_audio {
            "Preview disabled under null audio"
        } else {
            "Click to preview or stop"
        };
        response.on_hover_text(format!("{}\n{hint} · Drag to arrange", self.path));
        if ui
            .put(add.shrink2(egui::vec2(3., 7.)), egui::Button::new("+"))
            .on_hover_text("Add at playhead on selected track")
            .clicked()
        {
            actions.push(DockAction::AddSample(self.path.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_match_across_path_components_and_cache_tracks_index() {
        let samples = Arc::new(vec![
            Sample::new("a".into(), "Loops/Été/Drums/Kick.wav"),
            Sample::new("b".into(), "Loops/Kick.wav"),
        ]);
        let mut results = Results::default();
        let query = "  KICK   été\\dRu  ";
        assert!(results.update(&samples, query));
        assert_eq!(results.rows, [0]);
        assert!(!results.update(&samples.clone(), query));
        assert!(results.update(&Arc::new(Vec::new()), query));
        assert!(results.rows.is_empty());
        assert!(results.update(&samples, "kick"));
        assert_eq!(results.rows, [0, 1]);
    }
}
