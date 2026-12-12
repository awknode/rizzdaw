//! Docked panels: the browser (left), and the mixer and device chain (bottom).
//!
//! Mixer and device-chain rendering is implemented by the pure T-21 views.
//! All editing actions return to the stable-ID model, including gesture edges.

use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use rizz_core::edit::DeviceTarget;
use rizz_core::{BuiltinKind, DeviceId};

use super::Intents;
use super::layout::{BrowserTab, DockTab, LayoutState};
use crate::model::{FileDragPayload, MeterReading, ModelAction, UiModel};
use crate::theme::{
    self, ACCENT_A, BG, Icon, PANEL, RADIUS_CONTROL, STROKE, TEXT, TEXT_DIM, lerp_color,
};
use crate::toasts;
use crate::views::StereoMeterData;
use crate::views::devices::{
    CompressorLiveData, DeviceCardData, DeviceChainAction, DeviceChainData, DeviceChainView,
    DevicePickerEntry,
};
use crate::views::mixer::{MasterStripData, MixerAction, MixerData, MixerStripData, MixerView};
use crate::widgets::tabs::segmented;

mod library;
pub use library::{LibraryView, Sample};

/// Non-document information supplied by the host application each frame.
#[derive(Debug)]
pub struct DockInput {
    pub chain: DeviceChainData,
    pub files: LibraryView,
    pub plugins: Vec<(String, bool)>,
    pub master_latency: u32,
}

#[derive(Debug)]
pub enum DockAction {
    ChooseFolder,
    RefreshFolder,
    Preview(String),
    StopPreview,
    AddSample(String),
    LoadSampler(String),
    Insert(String),
    Presets(DeviceId),
    PluginControls,
}

impl super::RizzUi {
    pub fn project_docks(&mut self, input: DockInput) {
        self.docks.live = Some(input);
    }
    /// Hosts using the shell's DocView projection supply per-device meters
    /// separately. Native DockInput already includes these on the cards.
    pub fn project_compressor_readings(
        &mut self,
        readings: impl IntoIterator<Item = (DeviceId, CompressorLiveData)>,
    ) {
        self.docks.compressor_readings.clear();
        self.docks.compressor_readings.extend(readings);
    }
    pub fn take_dock_actions(&mut self) -> Vec<DockAction> {
        std::mem::take(&mut self.docks.actions)
    }
}

/// Interaction state plus one read-only projection, never an editable mirror.
#[derive(Debug, Default)]
pub struct DockState {
    /// Browser search query.
    pub search: String,
    results: library::Results,
    mixer_view: MixerView,
    device_view: DeviceChainView,
    live: Option<DockInput>,
    compressor_readings: std::collections::HashMap<DeviceId, CompressorLiveData>,
    pub(super) actions: Vec<DockAction>,
}

const FILES: &[&str] = &[
    "Kick Punchy 01.wav",
    "Snare Crack 02.wav",
    "Hat Closed Tight.wav",
    "Bass Sub Long C.wav",
    "Pad Glass Am.flac",
    "Pluck Neon 120bpm.wav",
    "Vox Chop Hey.wav",
    "Riser Long 8 bars.wav",
    "Atmos Rain Loop.ogg",
];

/// Draws the browser panel.
pub fn browser(ui: &mut Ui, layout: &mut LayoutState, state: &mut DockState, model: &dyn UiModel) {
    let rect = ui.max_rect();
    if state.live.is_some() {
        // An empty folder on startup must not shrink the restored browser.
        ui.take_available_width();
        ui.visuals_mut().weak_text_color = Some(TEXT_DIM);
    }
    ui.painter().rect_filled(rect, 0, PANEL);
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        segmented(
            ui,
            "browser-tabs",
            &mut layout.browser_tab,
            &[
                (BrowserTab::Files, "Files"),
                (BrowserTab::Devices, "Devices"),
                (BrowserTab::Plugins, "Plugins"),
            ],
        );
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        search_field(ui, &mut state.search, "Search", ui.available_width() - 12.0);
    });
    ui.add_space(8.0);
    if layout.browser_tab == BrowserTab::Files
        && let Some(input) = &state.live
    {
        state
            .results
            .show(ui, &input.files, &state.search, &mut state.actions);
        return;
    }
    let q = state.search.to_lowercase();
    let devices = model.insertable_devices().into_iter().take(3).collect();
    let (items, icon): (Vec<String>, Icon) = match layout.browser_tab {
        BrowserTab::Files => (
            FILES.iter().map(|s| (*s).to_owned()).collect(),
            Icon::FileAudio,
        ),
        BrowserTab::Devices => (devices, Icon::SlidersHorizontal),
        BrowserTab::Plugins => (
            state
                .live
                .iter()
                .flat_map(|input| input.plugins.iter().map(|(n, _)| n.clone()))
                .collect(),
            Icon::Plug,
        ),
    };
    let items: Vec<String> = items
        .into_iter()
        .filter(|s| q.is_empty() || s.to_lowercase().contains(&q))
        .collect();
    if items.is_empty() {
        let r = ui.available_rect_before_wrap();
        let (title, hint) = match (layout.browser_tab, q.is_empty()) {
            (BrowserTab::Plugins, true) => ("No plugins found", "Add CLAP folders in Settings"),
            (BrowserTab::Files, true) => ("No audio files", "Choose a folder with audio"),
            _ => ("No results", "Try a different search"),
        };
        // A tall device chain can leave too little space for the icon tile.
        if r.height() >= 96.0 {
            toasts::empty_state(ui, r, icon, title, hint);
        } else if r.height() >= 24.0 {
            ui.centered_and_justified(|ui| ui.label(hint));
        }
        return;
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for name in items {
                let enabled = layout.browser_tab != BrowserTab::Plugins
                    || state
                        .live
                        .iter()
                        .any(|d| d.plugins.iter().any(|(n, ok)| *ok && *n == name));
                if browser_row(ui, icon, &name, enabled) && icon != Icon::FileAudio {
                    state.actions.push(DockAction::Insert(name));
                }
            }
        });
}

fn browser_row(ui: &mut Ui, icon: Icon, path: &str, enabled: bool) -> bool {
    let name = if icon == Icon::FileAudio {
        path.rsplit(['/', '\\']).next().unwrap_or(path)
    } else {
        path
    };
    let w = ui.available_width();
    let sense = if !enabled {
        Sense::hover()
    } else if icon == Icon::FileAudio {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), sense);
    let n = name.to_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, enabled, &n));
    // Files can be dragged onto the arrange timeline (R-UI-02); the arrange
    // view accepts the drop and emits `ModelAction::ImportFiles`.
    if icon == Icon::FileAudio {
        resp.dnd_set_drag_payload(FileDragPayload {
            path: path.to_owned(),
        });
    }
    let r = rect.shrink2(Vec2::new(8.0, 1.0));
    let hover = theme::animate_bool(ui.ctx(), resp.id.with("h"), enabled && resp.hovered());
    if hover > 0.0 {
        ui.painter().rect_filled(
            r,
            RADIUS_CONTROL,
            Color32::from_white_alpha((hover * 10.0) as u8),
        );
    }
    if resp.has_focus() {
        theme::paint_focus_ring(ui.painter(), r, RADIUS_CONTROL);
    }
    icon.paint(
        ui,
        Rect::from_center_size(Pos2::new(r.left() + 16.0, r.center().y), Vec2::splat(14.0)),
        14.0,
        lerp_color(TEXT_DIM, ACCENT_A, hover),
    );
    ui.painter().with_clip_rect(r).text(
        Pos2::new(r.left() + 34.0, r.center().y),
        Align2::LEFT_CENTER,
        name,
        theme::body(theme::FONT_BODY),
        if enabled { TEXT } else { TEXT_DIM },
    );
    if !enabled {
        resp.on_hover_text("Not supported yet");
        return false;
    }
    resp.on_hover_text(path).clicked()
}

/// A search text field with a leading icon.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width.max(60.0), 30.0), Sense::hover());
    ui.painter().rect(
        rect,
        RADIUS_CONTROL,
        BG,
        Stroke::new(1.0, STROKE),
        StrokeKind::Inside,
    );
    Icon::Search.paint(
        ui,
        Rect::from_center_size(
            Pos2::new(rect.left() + 15.0, rect.center().y),
            Vec2::splat(14.0),
        ),
        14.0,
        TEXT_DIM,
    );
    let can_clear = !text.is_empty() && rect.width() >= 112.;
    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 28.0, rect.top() + 2.0),
        Pos2::new(
            rect.right() - if can_clear { 30. } else { 6. },
            rect.bottom() - 2.0,
        ),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    let r = child.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .frame(egui::Frame::NONE)
            .desired_width(inner.width())
            .min_size(inner.size())
            .align(egui::Align2::LEFT_CENTER),
    );
    ui.ctx()
        .accesskit_node_builder(r.id, |n| n.set_label("Search browser"));
    if can_clear {
        let clear = ui
            .place(
                Rect::from_center_size(rect.right_center() - Vec2::new(15., 0.), Vec2::splat(24.)),
                egui::Button::image(Icon::X.image(14., TEXT)).frame(false),
            )
            .on_hover_text("Clear search");
        ui.ctx()
            .accesskit_node_builder(clear.id, |n| n.set_label("Clear search"));
        if clear.clicked() {
            text.clear();
            r.request_focus();
        }
    }
    if r.has_focus() {
        theme::paint_focus_ring(ui.painter(), rect, RADIUS_CONTROL);
    }
    r
}

/// Draws the bottom dock (tab header plus mixer or devices).
pub fn bottom_dock(
    ui: &mut Ui,
    layout: &mut LayoutState,
    state: &mut DockState,
    model: &dyn UiModel,
    intents: &mut Intents,
) {
    let rect = ui.max_rect();
    if state.live.is_some() {
        // Keep the user's dock height through empty → populated projections.
        // Shrinking to content leaves the fader readout underneath M/S.
        ui.take_available_height();
        ui.visuals_mut().weak_text_color = Some(TEXT_DIM);
    }
    ui.painter().rect_filled(rect, 0, PANEL);
    ui.painter().hline(
        rect.x_range(),
        theme::snap(ui.painter(), rect.top() + 0.5),
        Stroke::new(1.0, STROKE),
    );
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        segmented(
            ui,
            "dock-tabs",
            &mut layout.dock_tab,
            &[(DockTab::Mixer, "Mixer"), (DockTab::Devices, "Devices")],
        );
        ui.add_space(8.0);
        if layout.dock_tab == DockTab::Devices
            && let Some(input) = &state.live
        {
            let selected = model.selection();
            let owner = egui::ComboBox::from_id_salt("chain-owner")
                .selected_text(input.chain.owner_name.as_deref().unwrap_or("Master"))
                .show_ui(ui, |ui| {
                    for (id, name) in model
                        .doc()
                        .tracks
                        .iter()
                        .map(|t| (Some(t.id), t.name.as_str()))
                        .chain([(None, "Master")])
                    {
                        if ui.selectable_label(selected.track == id, name).clicked() {
                            intents.action(ModelAction::Select(crate::model::Selection {
                                track: id,
                                clips: vec![],
                            }));
                        }
                    }
                });
            ui.ctx()
                .accesskit_node_builder(owner.response.id, |n| n.set_label("Device chain target"));
            if ui.button("Plugin controls").clicked() {
                state.actions.push(DockAction::PluginControls);
            }
        } else if layout.dock_tab == DockTab::Devices
            && let Some(t) = model.doc().tracks.first()
        {
            ui.label(
                egui::RichText::new(format!("Track: {}", t.name))
                    .font(theme::body(theme::FONT_SMALL))
                    .color(TEXT_DIM),
            );
        }
        if let Some(input) = &state.live {
            use theme::signal;
            let count = model.engine().master_clip_count;
            ui.spacing_mut().item_spacing.x = 6.;
            if ui.available_width() > 310. {
                ui.separator();
                ui.label(signal::hint("Master latency"));
                ui.label(signal::value(format!("{} samples", input.master_latency)));
            }
            let tint = if count == 0 {
                theme::SUCCESS
            } else {
                theme::DANGER
            };
            if ui.available_width() >= 120. {
                signal::tag(ui, &format!("CLIPPING  {count}"), tint)
                    .on_hover_text("Master output clipping count");
            }
            if layout.dock_tab == DockTab::Mixer
                && ui.available_width() > 280.
                && let Some(index) = model
                    .selection()
                    .track
                    .and_then(|id| model.doc().track_index(id))
            {
                ui.separator();
                signal::section(ui, "SELECTED", signal::AQUA);
                let name = &model.doc().tracks[index].name;
                ui.add(egui::Label::new(signal::field(name)).truncate())
                    .on_hover_text(name);
            }
        }
    });
    ui.add_space(8.0);
    match layout.dock_tab {
        DockTab::Mixer => mixer_panel(ui, state, model, intents),
        DockTab::Devices => device_chain_panel(ui, state, model, intents),
    }
}

#[test]
fn clearing_a_browser_filter_keeps_typing_in_search() {
    use egui_kittest::{Harness, kittest::Queryable};
    let mut h = Harness::builder()
        .with_size(Vec2::new(200., 60.))
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, query| {
                search_field(ui, query, "Search", 160.);
            },
            String::from("kick"),
        );
    h.run_steps(3);
    h.get_by_label("Clear search").click();
    h.run_steps(3);
    assert!(h.state().is_empty());
    h.event(egui::Event::Text("snare".into()));
    h.run_steps(3);
    assert_eq!(h.state(), "snare");
}

fn meter_data(m: MeterReading) -> StereoMeterData {
    StereoMeterData {
        peak_l: m.peak_l,
        peak_r: m.peak_r,
        rms_l: m.rms_l,
        rms_r: m.rms_r,
    }
}

fn mixer_panel(ui: &mut Ui, state: &mut DockState, model: &dyn UiModel, intents: &mut Intents) {
    let doc = model.doc();
    let selected = model.selection().track.or_else(|| {
        if state.live.is_none() {
            doc.tracks.first().map(|t| t.id)
        } else {
            None
        }
    });
    let data = MixerData {
        tracks: doc
            .tracks
            .iter()
            .enumerate()
            .map(|(index, t)| MixerStripData {
                track_id: t.id,
                name: t.name.clone(),
                color: t.color,
                volume_db: t.volume_db,
                pan: t.pan,
                mute: t.mute,
                solo: t.solo,
                meter: meter_data(model.track_meter(index)),
                selected: selected == Some(t.id),
            })
            .collect(),
        master: MasterStripData {
            volume_db: doc.master_volume_db,
            meter: meter_data(model.master_meter()),
        },
    };

    let actions = if state.live.is_some() {
        state.mixer_view.show_fitted(ui, &data)
    } else {
        state.mixer_view.show(ui, &data)
    };
    for action in actions {
        match action {
            MixerAction::SelectTrack(track) => {
                intents.action(ModelAction::Select(crate::model::Selection {
                    track: Some(track),
                    clips: vec![],
                }));
            }
            MixerAction::Command(cmd) => intents.action(ModelAction::Edit(cmd)),
            MixerAction::BeginGesture(label) => intents.action(ModelAction::BeginGesture(label)),
            MixerAction::EndGesture => intents.action(ModelAction::EndGesture),
        }
    }
}

fn device_chain_panel(
    ui: &mut Ui,
    state: &mut DockState,
    model: &dyn UiModel,
    intents: &mut Intents,
) {
    let projection;
    let chain = if let Some(input) = &state.live {
        &input.chain
    } else {
        // Engine-free DocumentController hosts can still edit built-ins.
        let doc = model.doc();
        let track = model
            .selection()
            .track
            .and_then(|id| doc.tracks.iter().find(|t| t.id == id))
            .or_else(|| doc.tracks.first());
        let devices = track.map_or(&doc.master_devices, |t| &t.devices);
        projection = DeviceChainData {
            target: track.map_or(DeviceTarget::Master, |t| DeviceTarget::Track(t.id)),
            owner_name: track.map(|t| t.name.clone()),
            sample_rate: model.engine().sample_rate,
            devices: devices
                .iter()
                .filter_map(|d| {
                    let kind = match d.kind_label.as_str() {
                        "Gain/Pan" => BuiltinKind::GainPan,
                        "Filter" => BuiltinKind::Filter,
                        "Compressor" => BuiltinKind::Compressor,
                        _ => return None,
                    };
                    let mut card = DeviceCardData::builtin(d.id, kind, &d.params);
                    card.enabled = d.enabled;
                    if let Some(reading) = state.compressor_readings.get(&d.id) {
                        card.compressor = Some(*reading);
                    }
                    Some(card)
                })
                .collect(),
            available_devices: [
                BuiltinKind::GainPan,
                BuiltinKind::Filter,
                BuiltinKind::Compressor,
            ]
            .into_iter()
            .map(DevicePickerEntry::builtin)
            .collect(),
        };
        &projection
    };
    for action in state.device_view.show(ui, chain) {
        match action {
            DeviceChainAction::Command(cmd) => intents.action(ModelAction::Edit(cmd)),
            DeviceChainAction::BeginGesture(label) => {
                intents.action(ModelAction::BeginGesture(label))
            }
            DeviceChainAction::EndGesture => intents.action(ModelAction::EndGesture),
            DeviceChainAction::ShowPresets(id) => state.actions.push(DockAction::Presets(id)),
        }
    }
}
