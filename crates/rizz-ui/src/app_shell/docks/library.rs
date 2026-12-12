//! Files tab. Keep the host's immutable snapshot and filter only on change.
use crate::theme::signal;
use crate::widgets::{Button, ButtonKind};
use egui::{Color32, Label, RichText, vec2};
use std::sync::{Arc, Weak};

use super::{
    ACCENT_A, Align2, DockAction, FileDragPayload, Icon, RADIUS_CONTROL, Sense, TEXT, TEXT_DIM, Ui,
    theme,
};

const AQUA: Color32 = theme::TRACK_COLORS[8];
const ROW_HEIGHT: f32 = 40.;
const DRAG_HINT: &str = "Drag to Arrange or Sampler";
const NO_AUDIO: &str = "Preview disabled under null audio";
const ADD_HINT: &str = "Add at playhead on selected track";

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
        let popup = egui::Popup::is_any_open(ui.ctx());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.add_space(8.);
            let choose = if view.folder.is_some() && ui.available_width() < 232. {
                "Folder…"
            } else {
                "Choose folder…"
            };
            if ui
                .add(
                    Button::new(choose)
                        .with_icon(Icon::FolderOpen)
                        .icon_tint(AQUA)
                        .tooltip(
                            "Search a folder and its subfolders for WAV, FLAC, MP3 and OGG files",
                        ),
                )
                .clicked()
                && !popup
            {
                actions.push(DockAction::ChooseFolder);
            }
            if view.folder.is_some()
                && ui
                    .add(
                        Button::new("Refresh")
                            .kind(ButtonKind::Ghost)
                            .tooltip("Scan this folder again"),
                    )
                    .clicked()
                && !popup
            {
                actions.push(DockAction::RefreshFolder);
            }
        });
        let Some(folder) = &view.folder else {
            if ui.available_height() >= 126. {
                egui::Frame::NONE.inner_margin(12).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.;
                    ui.horizontal(|ui| { signal::section(ui, "SAMPLE LIBRARY", AQUA); });
                    ui.label(signal::field("Choose a folder to browse its sounds."));
                    ui.label(signal::hint("WAV, FLAC, MP3 and OGG"));
                    if ui.available_height() >= 110. {
                        ui.add_space(6.);
                        ui.separator();
                        ui.add_space(6.);
                        ui.label(signal::kicker("QUICK TIP", signal::LILAC));
                        ui.label(signal::hint("Drag a file to the timeline to add a clip, or to Sampler to slice it first."));
                    }
                });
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
            if view.status.is_empty() && ui.available_width() >= 186. {
                let name = folder
                    .trim_end_matches(['/', '\\'])
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(folder);
                let width = (ui.available_width() - 115.).max(36.);
                ui.add_sized([width, 20.], Label::new(signal::field(name)).truncate())
                    .on_hover_text(folder.as_ref());
            }
            ui.add(Label::new(signal::hint(&status)).truncate())
                .on_hover_text(format!(
                    "{folder}\n{status}\nSearch by filename or folder. Spaces combine terms."
                ));
        });
        if let Some(path) = &view.preview {
            ui.horizontal(|ui| {
                ui.add_space(8.);
                if ui
                    .add(
                        Button::new("Stop")
                            .with_icon(Icon::Square)
                            .icon_tint(AQUA)
                            .tooltip("Stop preview"),
                    )
                    .clicked()
                    && !popup
                {
                    actions.push(DockAction::StopPreview);
                }
                let name = path
                    .rsplit(std::path::MAIN_SEPARATOR)
                    .next()
                    .unwrap_or(path);
                let label = if view.loading { "Loading" } else { "Playing" };
                ui.add(
                    Label::new(RichText::new(format!("{label} · {name}")).color(AQUA)).truncate(),
                )
                .on_hover_text(path.as_ref());
            });
        }
        if self.rows.is_empty() {
            // Keep scan progress and errors visible instead of reporting a false negative.
            let guidance = if !view.samples.is_empty() {
                "No matching samples. Try fewer words or clear Search."
            } else if view.status.is_empty() {
                "No samples here. Choose a folder with WAV, FLAC, MP3 or OGG files."
            } else {
                return;
            };
            egui::Frame::NONE.inner_margin(8).show(ui, |ui| {
                ui.label(signal::hint(guidance));
            });
            return;
        }
        ui.horizontal(|ui| {
            ui.add_space(8.);
            ui.add(Label::new(RichText::new(DRAG_HINT).small().color(AQUA)).truncate())
                .on_hover_text("Right-click a sample for preview, Sampler and arrangement actions");
        });
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("samples")
            .auto_shrink([false, false]);
        if changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, ROW_HEIGHT, self.rows.len(), |ui, rows| {
            for row in rows {
                let sample = &view.samples[self.rows[row]];
                ui.push_id(&sample.path, |ui| sample.row(ui, view, popup, actions));
            }
        });
    }
}

impl Sample {
    fn preview_action(&self, active: bool) -> DockAction {
        if active {
            DockAction::StopPreview
        } else {
            DockAction::Preview(self.path.clone())
        }
    }

    fn menu(&self, ui: &mut Ui, active: bool, null_audio: bool, actions: &mut Vec<DockAction>) {
        ui.set_width(184.);
        ui.spacing_mut().interact_size.y = 26.;
        ui.add(Label::new(RichText::new(&self.name).strong()).truncate())
            .on_hover_text(&self.path);
        if !self.directory.is_empty() {
            ui.add(Label::new(RichText::new(&self.directory).small().color(TEXT_DIM)).truncate())
                .on_hover_text(&self.path);
        }
        ui.separator();
        let label = if active { "Stop preview" } else { "Preview" };
        if ui
            .add_enabled(
                !null_audio,
                egui::Button::new(RichText::new(label).color(AQUA)),
            )
            .on_disabled_hover_text(NO_AUDIO)
            .clicked()
        {
            actions.push(self.preview_action(active));
            ui.close();
        }
        ui.separator();
        if ui
            .button("Open in Sampler")
            .on_hover_text("Load without adding to Arrange")
            .clicked()
        {
            actions.push(DockAction::LoadSampler(self.path.clone()));
            ui.close();
        }
        if ui
            .button("Add to arrangement")
            .on_hover_text(ADD_HINT)
            .clicked()
        {
            actions.push(DockAction::AddSample(self.path.clone()));
            ui.close();
        }
    }

    fn row(&self, ui: &mut Ui, view: &LibraryView, popup: bool, actions: &mut Vec<DockAction>) {
        let active = view.preview.as_deref() == Some(&self.path);
        let (row, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
        let container = ui.interact(row, ui.scope_id().with("menu"), Sense::hover());
        let compact = row.width() < 236.;
        let wide = row.width() >= 312.;
        let mut add = row.shrink2(vec2(6., 6.));
        add.min.x = add.right() - if wide { 76. } else { 28. };
        let mut sampler = add;
        sampler.max.x = add.left() - 4.;
        sampler.min.x = sampler.right() - if compact { 28. } else { 84. };
        let mut main = row;
        main.max.x = sampler.left() - 4.;
        let response = ui.interact(main, ui.scope_id().with("sample"), Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &self.name));
        if !popup && response.drag_started_by(egui::PointerButton::Primary) {
            response.dnd_set_drag_payload(FileDragPayload {
                path: self.path.clone(),
            });
        }
        if !popup && response.clicked() && !view.null_audio {
            actions.push(self.preview_action(active));
        }
        let highlighted =
            container.context_menu_opened() || response.hovered() || response.dragged();
        if active || highlighted {
            let fill = if active {
                theme::lerp_color(theme::PANEL, AQUA, 0.12)
            } else {
                theme::RAISED
            };
            ui.painter().rect_filled(row, RADIUS_CONTROL, fill);
        }
        if response.has_focus() {
            theme::paint_focus_ring(ui.painter(), main, RADIUS_CONTROL);
        }
        let tint = if active || highlighted {
            AQUA
        } else {
            TEXT_DIM
        };
        let grip = egui::Rect::from_center_size(
            main.left_center() + vec2(10., 0.),
            egui::Vec2::splat(14.),
        );
        Icon::GripVertical.paint(ui, grip, 14., TEXT_DIM);
        let icon = grip.translate(vec2(16., 0.));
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
        let origin = main.left_center() + vec2(40., 0.);
        let nested = !self.directory.is_empty();
        painter.text(
            origin - egui::vec2(0., if nested { 8. } else { 0. }),
            Align2::LEFT_CENTER,
            &self.name,
            theme::body(theme::FONT_BODY),
            if active { AQUA } else { TEXT },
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
            NO_AUDIO
        } else {
            "Click to preview or stop"
        };
        response
            .on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text(format!(
                "{}\n{hint} · {DRAG_HINT}\nRight-click for actions",
                self.path
            ));
        let label = format!("Load {} in Sampler", self.name);
        let load = if compact {
            Button::icon(Icon::AudioWaveform, label)
                .kind(ButtonKind::Secondary)
                .icon_tint(AQUA)
        } else {
            Button::new("Sampler").full_name(label)
        };
        if ui
            .put(
                sampler,
                load.tooltip("Load in Sampler without adding to Arrange"),
            )
            .clicked()
            && !popup
        {
            actions.push(DockAction::LoadSampler(self.path.clone()));
        }
        let lilac = theme::lerp_color(ACCENT_A, TEXT, 0.52);
        let add_button = if wide {
            Button::new("Add")
                .with_icon(Icon::Plus)
                .full_name(format!("Add {} to arrangement", self.name))
        } else {
            Button::icon(Icon::Plus, "+").kind(ButtonKind::Secondary)
        };
        if ui
            .put(add, add_button.icon_tint(lilac).tooltip(ADD_HINT))
            .clicked()
            && !popup
        {
            actions.push(DockAction::AddSample(self.path.clone()));
        }
        // Popups draw on a separate layer: never let a disabled browser spawn one.
        if ui.is_enabled()
            && ui.memory(|m| m.allows_interaction(ui.layer_id()))
            && !ui.ctx().text_edit_focused()
        {
            container.container_context_menu(|ui| self.menu(ui, active, view.null_audio, actions));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    #[derive(Default)]
    struct Browser {
        view: LibraryView,
        results: Results,
        actions: Vec<DockAction>,
        disabled: bool,
    }

    fn browser() -> Harness<'static, Browser> {
        let view = LibraryView {
            folder: Some("root".into()),
            samples: Arc::new(vec![
                Sample::new("root/Kit/Kick.wav".into(), "Kick.wav"),
                Sample::new("root/Clap.wav".into(), "Clap.wav"),
            ]),
            ..Default::default()
        };
        let mut h = Harness::builder()
            .with_size(vec2(384., 320.))
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, b: &mut Browser| {
                    if b.disabled {
                        ui.disable();
                    }
                    b.results.show(ui, &b.view, "", &mut b.actions);
                },
                Browser {
                    view,
                    ..Default::default()
                },
            );
        h.run_steps(3);
        h
    }

    #[test]
    fn menu_targets_clicked_sample_without_preview_on_open() {
        for label in [
            "Preview",
            "Stop preview",
            "Open in Sampler",
            "Add to arrangement",
        ] {
            let mut h = browser();
            let path = "root/Clap.wav";
            if label == "Stop preview" {
                h.state_mut().view.preview = Some(path.into());
                h.run_steps(3);
            }
            h.get_by_label("Clap.wav").click_secondary();
            h.run_steps(4);
            assert!(h.state().actions.is_empty());
            assert!(!egui::DragAndDrop::has_any_payload(&h.ctx));
            h.get_by_label(label).click();
            h.run_steps(3);
            match (label, h.state().actions.as_slice()) {
                ("Preview", [DockAction::Preview(p)])
                | ("Open in Sampler", [DockAction::LoadSampler(p)])
                | ("Add to arrangement", [DockAction::AddSample(p)]) => assert_eq!(p, path),
                ("Stop preview", [DockAction::StopPreview]) => (),
                _ => panic!("wrong action for {label}"),
            }
        }
    }

    #[test]
    fn disabled_browser_and_null_audio_guard_menu_actions() {
        let mut h = browser();
        h.state_mut().disabled = true;
        h.run_steps(2);
        h.get_by_label("Kick.wav").click_secondary();
        h.run_steps(3);
        assert!(h.query_by_label("Open in Sampler").is_none());
        h.state_mut().disabled = false;
        h.state_mut().view.null_audio = true;
        h.run_steps(2);
        h.get_by_label("Kick.wav").click_secondary();
        h.run_steps(4);
        h.get_by_label("Preview").click();
        h.run_steps(3);
        assert!(h.state().actions.is_empty());
    }

    #[test]
    fn drag_preserves_original_path_and_keyboard_can_still_preview() {
        let mut h = browser();
        let start = h.get_by_label("Kick.wav").rect().center();
        let end = start + vec2(32., 0.);
        h.drag_at(start);
        h.run_steps(2);
        h.event(egui::Event::PointerMoved(end));
        h.run_steps(2);
        let payload = egui::DragAndDrop::payload::<FileDragPayload>(&h.ctx).unwrap();
        assert_eq!(payload.path, "root/Kit/Kick.wav");
        h.drop_at(end);
        h.run_steps(2);
        assert!(h.state().actions.is_empty());
        h.get_by_label("Clap.wav").focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert!(
            matches!(h.state().actions.as_slice(), [DockAction::Preview(p)] if p == "root/Clap.wav")
        );
    }

    #[test]
    fn narrow_library_virtualizes_and_routes_clicks() {
        let samples = (0..10_000)
            .map(|i| Sample::new(format!("root/{i}.wav"), &format!("{i}.wav")))
            .collect();
        let view = LibraryView {
            folder: Some("root".into()),
            samples: Arc::new(samples),
            ..Default::default()
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(200., 400.))
            .with_context_setup(theme::install)
            .build_ui_state(
                move |ui, state: &mut (Results, Vec<DockAction>)| {
                    state.0.show(ui, &view, "", &mut state.1);
                },
                (Results::default(), vec![]),
            );
        h.run_steps(3);
        assert!(h.get_by_label("Refresh").rect().right() <= 200.);
        assert!(h.query_by_label("500.wav").is_none());
        h.get_by_label("0.wav").click();
        h.run_steps(2);
        assert!(
            matches!(h.state().1.as_slice(), [DockAction::Preview(path)] if path == "root/0.wav")
        );
        h.get_by_label("Load 1.wav in Sampler").click();
        h.run_steps(2);
        assert!(
            matches!(h.state().1.as_slice(), [DockAction::Preview(_), DockAction::LoadSampler(path)] if path == "root/1.wav")
        );
    }

    #[test]
    fn sampler_and_add_work_independently_without_preview_audio() {
        let view = LibraryView {
            folder: Some("folder".into()),
            samples: Arc::new(vec![Sample::new("folder/Kick.WAV".into(), "Kick.WAV")]),
            null_audio: true,
            ..Default::default()
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(260., 300.))
            .with_context_setup(theme::install)
            .build_ui_state(
                move |ui, state: &mut (Results, Vec<DockAction>)| {
                    state.0.show(ui, &view, "kick", &mut state.1);
                },
                (Results::default(), vec![]),
            );
        h.run_steps(2);
        for label in ["Kick.WAV", "Load Kick.WAV in Sampler", "+"] {
            h.get_by_label(label).click();
            h.run_steps(2);
        }
        assert!(
            matches!(h.state().1.as_slice(), [DockAction::LoadSampler(a), DockAction::AddSample(b)] if a == "folder/Kick.WAV" && a == b)
        );
    }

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
