//! Files tab. Keep the host's immutable snapshot and filter only on change.
use crate::theme::signal;
mod unified;
use crate::widgets::{Button, ButtonKind};
use egui::{Color32, Label, RichText, vec2};
use std::sync::{Arc, Weak};

use super::{
    ACCENT_A, Align2, DockAction, FileDragPayload, Icon, RADIUS_CONTROL, Sense, TEXT, TEXT_DIM, Ui,
    theme,
};

const AQUA: Color32 = theme::TRACK_COLORS[8];
const ROW_HEIGHT: f32 = 40.;
const ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const DRAG_HINT: &str = "Drag to Arrange or Sampler";
const NO_AUDIO: &str = "Preview disabled under null audio";
const ADD_HINT: &str = "Add at playhead on selected track";

pub use crate::vm::browser::SoundKind;

#[derive(Debug)]
pub struct Sample {
    pub path: String,
    pub name: String,
    pub kind: SoundKind,
    pub category: String,
    pub factory: bool,
    pub bpm: Option<f64>,
    pub key: String,
    pub tags: String,
    pub genre: String,
    pub character: String,
    pub directory: String,
    forge: Option<&'static rizz_dsp::forge::presets::Preset>,
    search: String,
}

impl Sample {
    /// Constructed on the index worker. Keep the exact path for import.
    pub fn new(path: String, relative: &str) -> Self {
        let (directory, name) = relative.rsplit_once(['/', '\\']).unwrap_or(("", relative));
        Self {
            path,
            name: name.into(),
            directory: directory.into(),
            search: normalize(relative),
            kind: SoundKind::Audio,
            forge: None,
            category: "Samples".into(),
            factory: false,
            bpm: None,
            key: String::new(),
            tags: String::new(),
            genre: String::new(),
            character: String::new(),
        }
    }

    pub fn index_metadata(&mut self) {
        if self.forge.is_none() {
            self.index_facets();
        }
        self.search.push_str(&normalize(&format!(
            " {} {} {} {} {} {}",
            self.name,
            self.category,
            self.genre,
            self.character,
            self.summary(),
            if self.factory { "factory" } else { "user" }
        )));
    }

    fn summary(&self) -> String {
        let mut parts = vec![];
        if let Some(bpm) = self.bpm {
            parts.push(format!("{bpm} BPM"));
        }
        for field in [&self.key, &self.tags, &self.directory] {
            if !field.is_empty() {
                parts.push(field.clone());
            }
        }
        parts.join(" · ")
    }
}

fn normalize(text: &str) -> String {
    text.replace('\\', "/")
        .replace('♯', "#")
        .replace('♭', "b")
        .to_lowercase()
}

#[derive(Debug, Default, Clone)]
pub struct Wave {
    pub title: String,
    pub peaks: Vec<f32>,
    pub frames: usize,
    pub seconds: f32,
}

#[derive(Debug, Default, Clone)]
pub struct LibraryView {
    /// Pre-paint project epoch, stable edit generation and selection. Also
    /// binds device drops to the chain projected for this pass.
    pub midi_context: Option<(u64, u64, Option<rizz_core::TrackId>)>,
    pub folder: Option<Arc<str>>,
    pub samples: Arc<Vec<Sample>>,
    pub status: String,
    pub preview: Option<Arc<str>>,
    pub loading: bool,
    pub null_audio: bool,
    pub favorites: Arc<Vec<String>>,
    pub recent: Arc<Vec<String>>,
    pub sync: bool,
    pub tempo: f64,
    pub wave: Option<Arc<Wave>>,
    pub progress: f32,
}

impl LibraryView {
    pub fn queue_activation(
        &self,
        action: super::LibraryAction,
    ) -> Option<crate::vm::browser::QueuedActivation> {
        let (epoch, generation, _) = self.midi_context?;
        Some(crate::vm::browser::QueuedActivation::new(
            epoch, generation, action,
        ))
    }
}

#[derive(Debug, Default)]
pub(in crate::app_shell) struct Results {
    index: Weak<Vec<Sample>>,
    query: String,
    rows: Vec<usize>,
    category: usize,
    shelf: usize,
    favorites: Weak<Vec<String>>,
    recent: Weak<Vec<String>>,
    focus: Option<egui::Id>,
    sort: usize,
}

const CATEGORIES: [&str; 13] = [
    "All types",
    "Samples",
    "Loops",
    "Kits",
    "MIDI",
    "Templates",
    "Songs",
    "Devices",
    "Chains",
    "Inspire",
    "Styles",
    "Racks",
    "Forge",
];
const SHELVES: [&str; 5] = ["All files", "Factory", "User", "Favorites", "Recent"];

impl Results {
    pub(in crate::app_shell) fn owns_activation(&self, ctx: &egui::Context) -> bool {
        self.focus.is_some()
            && self.focus == ctx.memory(|m| m.focused())
            && ctx.input(|i| {
                [
                    egui::Key::Space,
                    egui::Key::Enter,
                    egui::Key::Tab,
                    egui::Key::ArrowUp,
                    egui::Key::ArrowDown,
                ]
                .iter()
                .any(|k| i.key_pressed(*k))
            })
    }

    fn update(&mut self, samples: &Arc<Vec<Sample>>, query: &str) -> bool {
        if self.query == query && self.index.ptr_eq(&Arc::downgrade(samples)) {
            return false;
        }
        self.index = Arc::downgrade(samples);
        query.clone_into(&mut self.query);
        let normalized = normalize(query);
        let terms: Vec<_> = normalized.split_whitespace().collect();
        self.rows.clear();
        self.rows
            .extend(samples.iter().enumerate().filter_map(|(i, sample)| {
                let shelf = match self.shelf {
                    1 => sample.factory,
                    2 => !sample.factory,
                    3 => self
                        .favorites
                        .upgrade()
                        .is_some_and(|v| v.contains(&sample.path)),
                    4 => self
                        .recent
                        .upgrade()
                        .is_some_and(|v| v.contains(&sample.path)),
                    _ => true,
                };
                (shelf
                    && (self.category == 0
                        || sample.category == CATEGORIES[self.category]
                        || sample
                            .sound_type()
                            .eq_ignore_ascii_case(CATEGORIES[self.category].trim_end_matches('s')))
                    && terms.iter().all(|&t| sample.matches_term(t)))
                .then_some(i)
            }));
        if self.shelf == 4
            && let Some(recent) = self.recent.upgrade()
        {
            self.rows
                .sort_by_key(|&i| recent.iter().position(|p| p == &samples[i].path));
        } else if self.sort != 0 {
            self.rows.sort_by_cached_key(|&i| {
                let item = &samples[i];
                let group = match self.sort {
                    2 => normalize(item.sound_type()),
                    3 => normalize(&item.key),
                    4 => normalize(item.forge.map_or(item.genre.as_str(), |p| p.genre)),
                    5 => normalize(item.forge.map_or(item.character.as_str(), |p| p.character)),
                    _ => String::new(),
                };
                (group, normalize(&item.name), i)
            });
        }
        true
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        view: &LibraryView,
        query: &str,
        actions: &mut Vec<DockAction>,
    ) {
        let popup = egui::Popup::is_any_open(ui.ctx()) || !ui.input(|i| i.focused);
        self.focus = ui.memory(|m| m.focused()).filter(|&id| {
            ui.ctx()
                .read_response(id)
                .is_some_and(|r| ui.max_rect().contains(r.rect.center()))
        });
        // show_rows builds an overscan row even when its centre is outside
        // the pointer clip. Bound the tools (including the optional wave)
        // before allocating results above the mixer, not just their labels.
        // Capture the viewport before the tools' minimum width can expand
        // the parent layout. An oversized row also moves its trailing button.
        let viewport_right = ui
            .available_rect_before_wrap()
            .right()
            .min(ui.clip_rect().right());
        let reserve = 2. * (ROW_HEIGHT + ui.spacing().item_spacing.y);
        let changed = egui::ScrollArea::vertical()
            .id_salt("library tools")
            .min_scrolled_height(32.)
            .max_height((ui.available_height() - reserve).max(32.))
            .auto_shrink([false, true])
            .show(ui, |ui| self.tools(ui, view, query, popup, actions))
            .inner;
        if self.rows.is_empty() {
            return;
        }
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("samples")
            .min_scrolled_height(ROW_HEIGHT)
            .auto_shrink([false, false]);
        if changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, ROW_HEIGHT, self.rows.len(), |ui, rows| {
            // Floating scrollbars overlay the right edge when hovered. Reserve
            // the expanded bar, not just its narrow idle marker.
            let bar = &ui.spacing().scroll;
            let gutter = if bar.floating
                && self.rows.len() as f32 * (ROW_HEIGHT + ui.spacing().item_spacing.y)
                    > ui.clip_rect().height()
            {
                bar.bar_width
            } else {
                0.
            };
            let visible =
                (viewport_right.min(ui.clip_rect().right()) - ui.cursor().left() - gutter)
                    .max(0.)
                    .min(ui.available_width());
            for row in rows {
                let sample = &view.samples[self.rows[row]];
                // Pointer and focus events refer to the previous layout. Never
                // transfer the activation to a replacement at the same index.
                ui.push_id(&sample.path, |ui| {
                    sample.row(ui, view, popup || changed, actions, visible)
                });
            }
        });
    }

    fn tools(
        &mut self,
        ui: &mut Ui,
        view: &LibraryView,
        query: &str,
        popup: bool,
        actions: &mut Vec<DockAction>,
    ) -> bool {
        ui.spacing_mut().item_spacing.y = 3.;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.add_space(8.);
            let choose = if ui.available_width() < 232. {
                "Folder…"
            } else {
                "Choose folder…"
            };
            if ui
                .add(
                    Button::new(choose)
                        .with_icon(Icon::FolderOpen)
                        .icon_tint(AQUA)
                        .tooltip("Search a folder and its subfolders for audio, MIDI and projects"),
                )
                .clicked()
                && !popup
            {
                actions.push(DockAction::ChooseFolder);
            }
            if ui
                .add(
                    Button::new("Refresh")
                        .kind(ButtonKind::Ghost)
                        .tooltip("Scan factory and user files again"),
                )
                .clicked()
                && !popup
            {
                actions.push(DockAction::RefreshFolder);
            }
        });
        let folder = view.folder.as_deref().unwrap_or("Factory");
        let before = (self.shelf, self.category, self.sort);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.add_space(6.);
            let width = (ui.available_width() - 12.) / 2.;
            for (name, index, options) in [
                ("Collection", &mut self.shelf, SHELVES.as_slice()),
                ("Category", &mut self.category, CATEGORIES.as_slice()),
            ] {
                let response = egui::ComboBox::from_id_salt(name)
                    .width(width)
                    .truncate()
                    .selected_text(options[*index])
                    .show_ui(ui, |ui| {
                        for (i, label) in options.iter().enumerate() {
                            ui.selectable_value(index, i, *label);
                        }
                    })
                    .response;
                ui.ctx().accesskit_node_builder(response.id, |n| {
                    n.set_label(format!("{name}: {}", options[*index]))
                });
            }
        });
        ui.horizontal(|ui|{
            ui.spacing_mut().item_spacing.x=4.;
            ui.add_space(6.);
            let order=["Source order","Name","Type","Key","Genre","Character"];
            let width=(ui.available_width()-78.).clamp(64.,120.);
            let sort=egui::ComboBox::from_id_salt("browser sort").width(width).truncate().selected_text(order[self.sort]).show_ui(ui,|ui|{
                for (i,label) in order.into_iter().enumerate(){ui.selectable_value(&mut self.sort,i,label);}
            }).response;
            ui.ctx().accesskit_node_builder(sort.id,|n|n.set_label(format!("Sort by: {}",order[self.sort])));
            let notes=ROOTS;
            let mut key=SoundKind::audition_key(ui.ctx());
            let pitch=egui::ComboBox::from_id_salt("preview note").width(48.).truncate().selected_text(notes[(key%12) as usize]).show_ui(ui,|ui|{
                for (i,label) in notes.into_iter().enumerate(){ui.selectable_value(&mut key,60+i as u8,label);}
            }).response.on_hover_text("Choose the audition tonic for Inspire, Forge, effects, music racks and key-tagged tonal audio. This sets the root note only; it does not detect project harmony or change major/minor mode.");
            ui.ctx().accesskit_node_builder(pitch.id,|n|n.set_label(format!("Audition tonic: {}",notes[(key%12) as usize])));
            ui.ctx().data_mut(|m|m.insert_temp(egui::Id::unique("audition root"),key));
            ui.small("?").on_hover_text("Combine words with type:midi, genre:house, character:bright or key:Am. Type follows the sound, even in Kits. For Forge try bank:wobble key:C1. Recent shows the latest items first.");
        });
        let favorites = Arc::downgrade(&view.favorites);
        let recent = Arc::downgrade(&view.recent);
        if before != (self.shelf, self.category, self.sort)
            || (self.shelf == 3 && !self.favorites.ptr_eq(&favorites))
            || (self.shelf == 4 && !self.recent.ptr_eq(&recent))
        {
            self.index = Weak::new();
        }
        self.favorites = favorites;
        self.recent = recent;
        let changed = self.update(&view.samples, query);
        let status = if view.status.is_empty() {
            format!("{} / {} items", self.rows.len(), view.samples.len())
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
                    .on_hover_text(folder);
            }
            ui.add(Label::new(signal::hint(&status)).truncate())
                .on_hover_text(format!(
                    "{folder}\n{status}\nSearch names, tags, BPM or key:Am. Spaces combine terms."
                ));
        });
        if let Some(wave) = &view.wave {
            let (area, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
            let label = format!("{} · {:.2} s", wave.title, wave.seconds);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Image, true, format!("Waveform: {label}"))
            });
            let area = area.shrink2(vec2(8., 1.));
            ui.painter().rect_filled(area, 4., theme::RAISED);
            let step = area.width() / wave.peaks.len().max(1) as f32;
            for (i, peak) in wave.peaks.iter().enumerate() {
                let x = area.left() + (i as f32 + 0.5) * step;
                let h = (peak * 14.).clamp(0.5, 14.);
                ui.painter().vline(
                    x,
                    area.center().y - h..=area.center().y + h,
                    (step.max(1.), AQUA),
                );
            }
            if view.preview.is_some() {
                ui.painter().vline(
                    area.left() + view.progress * area.width(),
                    area.y_range(),
                    (2., TEXT),
                );
            }
            ui.horizontal(|ui| {
                ui.add_space(8.);
                ui.add(Label::new(signal::hint(&label)).truncate())
                    .on_hover_text(label);
            });
        }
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
                "No matching files. Try fewer words or reset the filters."
            } else if view.status.is_empty() {
                "Choose a folder with audio, MIDI or RizzDAW projects."
            } else {
                return changed;
            };
            egui::Frame::NONE.inner_margin(8).show(ui, |ui| {
                ui.label(signal::hint(guidance));
            });
            return changed;
        }
        ui.horizontal(|ui| {
            ui.add_space(8.);
            let mut sync = view.sync;
            if ui
                .checkbox(&mut sync, "Sync loops")
                .on_hover_text(
                    "Sync changes duration only: BPM-tagged loops fit project tempo. With Sync off they keep their original duration. The audition tonic still applies. Add and drag use the original file.",
                )
                .changed()
            {
                actions.push(DockAction::SyncLoops(sync));
            }
            ui.add(
                Label::new(
                    RichText::new(format!("{} BPM", view.tempo))
                        .small()
                        .color(AQUA),
                )
                .truncate(),
            );
        });
        changed
    }
}

#[derive(PartialEq)]
enum Activation {
    Apply,
    Audition,
    Click,
}

fn activation(ui: &Ui, r: &egui::Response, blocked: bool) -> Option<Activation> {
    if blocked || !r.enabled() || ui.ctx().text_edit_focused() {
        return None;
    }
    if r.has_focus() {
        // egui also synthesizes a click for keyboard input. Classify the
        // original event first so repeats and shortcuts cannot fall through.
        let press = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } if matches!(key, egui::Key::Enter | egui::Key::Space) => {
                    Some((*key, !*repeat && modifiers.is_none()))
                }
                _ => None,
            })
        });
        if let Some((key, plain)) = press {
            return plain.then_some(if key == egui::Key::Enter {
                Activation::Apply
            } else {
                Activation::Audition
            });
        }
    }
    r.clicked().then_some(Activation::Click)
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

    fn row(
        &self,
        ui: &mut Ui,
        view: &LibraryView,
        popup: bool,
        actions: &mut Vec<DockAction>,
        width: f32,
    ) {
        if matches!(
            self.kind,
            SoundKind::Device(_)
                | SoundKind::Chain(_)
                | SoundKind::Inspire(_)
                | SoundKind::Forge(_)
                | SoundKind::MusicRack(_)
                | SoundKind::DrumKit(_)
                | SoundKind::Style(_)
        ) {
            self.native_row(ui, view, popup, actions, width);
            return;
        }
        let active = view.preview.as_deref() == Some(&self.path);
        let (row, _) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::hover());
        let container = ui.interact(row, ui.scope_id().with("menu"), Sense::hover());
        let compact = row.width() < 306.;
        let wide = row.width() >= 370.;
        let mut add = row.shrink2(vec2(6., 6.));
        add.min.x = add.right() - if wide { 76. } else { 28. };
        let mut sampler = add;
        sampler.max.x = add.left() - 4.;
        sampler.min.x = sampler.right() - if compact { 28. } else { 84. };
        let mut main = row;
        main.max.x = if self.kind == SoundKind::Audio {
            sampler.left()
        } else {
            add.left()
        } - 4.;
        let fav = egui::Rect::from_center_size(main.left_center() + vec2(14., 0.), vec2(26., 26.));
        main.min.x += 28.;
        let response = ui.interact(main, ui.scope_id().with("sample"), Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &self.name));
        if self.kind == SoundKind::Audio
            && !popup
            && response.drag_started_by(egui::PointerButton::Primary)
        {
            response.dnd_set_drag_payload(FileDragPayload {
                path: self.path.clone(),
            });
        }
        let activation = activation(ui, &response, popup);
        let midi_source = || {
            view.midi_context.map(|(epoch, generation, track)| {
                (
                    super::MidiSource {
                        path: self.path.clone(),
                        catalog: Arc::downgrade(&view.samples),
                        epoch,
                        generation,
                    },
                    track,
                )
            })
        };
        let drag_midi = response.drag_started_by(egui::PointerButton::Primary);
        if self.kind == SoundKind::Midi
            && !popup
            && response.enabled()
            && (drag_midi || activation == Some(Activation::Apply))
            && let Some((source, track)) = midi_source()
        {
            if drag_midi {
                response.dnd_set_drag_payload(source);
            } else {
                super::MidiPlacement {
                    source,
                    destination: super::MidiDestination::Selected(track),
                }
                .send(ui.ctx());
            }
        }
        if activation == Some(Activation::Apply) {
            if self.kind != SoundKind::Midi {
                actions.push(match self.kind {
                    SoundKind::Audio => DockAction::AddSample(self.path.clone()),
                    SoundKind::Rack => DockAction::LoadKit(self.path.clone()),
                    _ => DockAction::OpenSong(self.path.clone()),
                });
            }
        } else if activation.is_some() {
            actions.push(if self.kind == SoundKind::Project {
                DockAction::OpenSong(self.path.clone())
            } else if view.null_audio {
                DockAction::InspectSound(self.path.clone())
            } else {
                self.preview_action(active)
            });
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
        let favorite = view.favorites.contains(&self.path);
        let label = format!(
            "{} {}",
            if favorite { "Unfavorite" } else { "Favorite" },
            self.name
        );
        if ui
            .put(
                fav,
                Button::icon(Icon::Sparkles, label.clone())
                    .icon_tint(if favorite { theme::WARNING } else { TEXT_DIM })
                    .tooltip(label),
            )
            .clicked()
            && !popup
        {
            actions.push(DockAction::Favorite(self.path.clone()));
        }
        let icon = egui::Rect::from_center_size(
            main.left_center() + vec2(10., 0.),
            egui::Vec2::splat(14.),
        );
        if active {
            ui.painter().rect_filled(icon.shrink(2.), 2., tint);
        } else {
            (if self.kind == SoundKind::Project {
                Icon::FolderOpen
            } else if matches!(self.kind, SoundKind::Midi | SoundKind::Rack) {
                Icon::Music
            } else if view.null_audio {
                Icon::FileAudio
            } else {
                Icon::Play
            })
            .paint(ui, icon, 14., tint);
        }
        let painter = ui.painter().with_clip_rect(main);
        let origin = main.left_center() + vec2(22., 0.);
        let summary = self.summary();
        painter.text(
            origin - egui::vec2(0., 8.),
            Align2::LEFT_CENTER,
            &self.name,
            theme::body(theme::FONT_BODY),
            if active { AQUA } else { TEXT },
        );
        {
            painter.text(
                origin + egui::vec2(0., 9.),
                Align2::LEFT_CENTER,
                if summary.is_empty() {
                    &self.category
                } else {
                    &summary
                },
                theme::body(11.),
                TEXT_DIM,
            );
        }
        let hint = if self.kind == SoundKind::Project {
            "Open project"
        } else if self.kind == SoundKind::Midi {
            "Enter on selected track · Drag to a lane · + for new track"
        } else if view.null_audio {
            "Show waveform · null audio"
        } else {
            "Click or Space to preview · Enter to apply"
        };
        let source = if self.factory { "Factory" } else { "User" };
        let detail = format!("{source} · {} · {summary}", self.category);
        ui.ctx().accesskit_node_builder(response.id, |n| {
            n.set_description(format!("{detail}. {hint}"))
        });
        if self.kind != SoundKind::Audio {
            response.on_hover_text(format!("{detail}\n{}\n{hint}", self.path));
            let (icon, title) = if self.kind == SoundKind::Rack {
                (Icon::Music, format!("Load {} in Drums", self.name))
            } else if self.kind == SoundKind::Midi {
                (Icon::Plus, format!("Add {} as MIDI track", self.name))
            } else {
                (Icon::FolderOpen, format!("Open {}", self.name))
            };
            if ui
                .put(add, Button::icon(icon, title.clone()).tooltip(title))
                .clicked()
                && !popup
            {
                match self.kind {
                    SoundKind::Midi => {
                        if let Some((source, _)) = midi_source() {
                            super::MidiPlacement {
                                source,
                                destination: super::MidiDestination::NewTrack,
                            }
                            .send(ui.ctx());
                        }
                    }
                    SoundKind::Rack => actions.push(DockAction::LoadKit(self.path.clone())),
                    _ => actions.push(DockAction::OpenSong(self.path.clone())),
                }
            }
            return;
        }
        response
            .on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text(format!(
                "{detail}\n{}\n{hint} · {DRAG_HINT}\nRight-click for actions",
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
            Button::icon(Icon::Plus, format!("Add {} to arrangement", self.name))
                .kind(ButtonKind::Secondary)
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
        query: String,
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
    fn browser_narrow_results_keep_second_button_clickable_and_ignore_stale_enter() {
        let mut song = Sample::new("root/Start.rizz".into(), "Start.rizz");
        song.kind = SoundKind::Project;
        let mut voice = Sample::new("rizz://Inspire/Prism".into(), "Prism");
        voice.kind = SoundKind::Inspire("Prism");
        let view = LibraryView {
            samples: Arc::new(vec![
                voice,
                song,
                Sample::new("root/More.wav".into(), "More.wav"),
                Sample::new("root/Extra.wav".into(), "Extra.wav"),
            ]),
            ..Default::default()
        };
        let mut h = Harness::builder()
            .with_size(vec2(200., 216.))
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, b: &mut Browser| {
                    b.results.show(ui, &b.view, &b.query, &mut b.actions);
                },
                Browser {
                    view,
                    ..Default::default()
                },
            );
        h.run_steps(5);
        let button = h.get_by_label("Open Start.rizz");
        assert!(
            button.rect().right() <= 200. && button.rect().bottom() <= 216.,
            "{:?}",
            button.rect()
        );
        button.click();
        h.run_steps(3);
        assert!(
            matches!(h.state().actions.as_slice(),[DockAction::OpenSong(p)] if p=="root/Start.rizz")
        );
        h.state_mut().actions.clear();
        h.get_by_label("Prism").focus();
        h.run_steps(2);
        h.state_mut().query = "start".into();
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert!(h.query_by_label("Prism").is_none());
        assert!(h.state().actions.is_empty());
        assert!(super::super::LibraryAction::take(&h.ctx).is_none());
        h.get_by_label("Start.rizz").focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert!(
            matches!(h.state().actions.as_slice(),[DockAction::OpenSong(p)] if p=="root/Start.rizz")
        );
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
        h.key_press(egui::Key::Space);
        h.run_steps(2);
        assert!(
            matches!(h.state().actions.as_slice(), [DockAction::Preview(p)] if p == "root/Clap.wav")
        );
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert!(
            matches!(h.state().actions.last(),Some(DockAction::AddSample(p)) if p=="root/Clap.wav")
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
        for label in [
            "Kick.WAV",
            "Load Kick.WAV in Sampler",
            "Add Kick.WAV to arrangement",
        ] {
            h.get_by_label(label).click();
            h.run_steps(2);
        }
        assert!(
            matches!(h.state().1.as_slice(), [DockAction::InspectSound(p), DockAction::LoadSampler(a), DockAction::AddSample(b)] if a == "folder/Kick.WAV" && a == b && a == p)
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

    #[test]
    fn combined_filters_follow_favorites_and_recent_order() {
        let mut h = browser();
        let mut item = Sample::new("factory/03.wav".into(), "03.wav");
        item.category = "Loops".into();
        item.name = "Coast".into();
        item.key = "Am".into();
        item.bpm = Some(119.);
        item.tags = "wooden dusk".into();
        item.factory = true;
        item.index_metadata();
        let b = h.state_mut();
        b.view.samples = Arc::new(vec![item, Sample::new("beat.wav".into(), "Beat.wav")]);
        b.results.update(&b.view.samples, "wooden 119 key:am");
        assert_eq!(b.results.rows, [0]);
        b.results.update(&b.view.samples, "key:A");
        assert!(b.results.rows.is_empty());
        b.view.recent = Arc::new(vec!["beat.wav".into(), "factory/03.wav".into()]);
        b.results.shelf = 4;
        h.run_steps(2);
        assert_eq!(h.state().results.rows, [1, 0]);
        h.get_by_label("Favorite Coast").click();
        h.run_steps(2);
        assert!(
            matches!(h.state().actions.as_slice(),[DockAction::Favorite(p)] if p == "factory/03.wav")
        );
        h.state_mut().results.shelf = 3;
        h.state_mut().view.favorites = Arc::new(vec!["factory/03.wav".into()]);
        h.run_steps(2);
        assert_eq!(h.state().results.rows, [0]);
        h.state_mut().view.favorites = Arc::default();
        h.run_steps(2);
        assert!(h.state().results.rows.is_empty());
    }
}
