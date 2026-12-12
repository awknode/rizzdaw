//! Docked panels: the browser (left), and the mixer and device chain (bottom).
//!
//! Mixer and device-chain rendering is implemented by the pure T-21 views.
//! This module is only the temporary Wave-1 adapter between those views and
//! the current `UiModel`; T-22 replaces the adapter with real document ids,
//! device slots, undo gestures and engine projections.

use std::collections::HashMap;

use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use rizz_core::edit::{DeviceTarget, EditCommand, TrackMix};
use rizz_core::ids::TrackId;

use super::Intents;
use super::layout::{BrowserTab, DockTab, LayoutState};
use crate::model::{FileDragPayload, MeterReading, ModelAction, UiModel};
use crate::theme::{
    self, ACCENT_A, BG, Icon, PANEL, RADIUS_CONTROL, STROKE, TEXT, TEXT_DIM, lerp_color,
};
use crate::toasts;
use crate::views::StereoMeterData;
use crate::views::devices::{
    DeviceChainAction, DeviceChainData, DeviceChainView, FakeDeviceData, apply_command_to_data,
};
use crate::views::mixer::{MasterStripData, MixerAction, MixerData, MixerStripData, MixerView};
use crate::widgets::tabs::segmented;

/// Local state of the dock views.
///
/// Mixer/device view state is interaction-only (gestures/reorder). Until the
/// T-20/T-22 document seam exposes real device chains, device edits are also
/// applied to deterministic view-local chain snapshots; mixer edits are still
/// translated into the existing `ModelAction` seam at this boundary.
#[derive(Debug, Default)]
pub struct DockState {
    /// Browser search query.
    pub search: String,
    /// View-local selected track index (replaced by canonical selection in T-22).
    pub selected_track: usize,
    mixer_view: MixerView,
    device_view: DeviceChainView,
    device_chains: HashMap<TrackId, DeviceChainData>,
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
    let q = state.search.to_lowercase();
    let devices = model.insertable_devices();
    let (items, icon): (Vec<String>, Icon) = match layout.browser_tab {
        BrowserTab::Files => (
            FILES.iter().map(|s| (*s).to_owned()).collect(),
            Icon::FileAudio,
        ),
        BrowserTab::Devices => (devices, Icon::SlidersHorizontal),
        BrowserTab::Plugins => (Vec::new(), Icon::Plug),
    };
    let items: Vec<String> = items
        .into_iter()
        .filter(|s| q.is_empty() || s.to_lowercase().contains(&q))
        .collect();
    if items.is_empty() {
        let r = Rect::from_min_max(
            ui.cursor().min,
            Pos2::new(rect.right(), rect.bottom() - 40.0),
        );
        let (title, hint) = if layout.browser_tab == BrowserTab::Plugins && q.is_empty() {
            ("No plugins found", "Add CLAP folders in Settings → Plugins")
        } else {
            ("No results", "Try a different search")
        };
        toasts::empty_state(ui, r, icon, title, hint);
        return;
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for name in items {
                browser_row(ui, icon, &name);
            }
        });
}

fn browser_row(ui: &mut Ui, icon: Icon, name: &str) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click_and_drag());
    let n = name.to_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &n));
    // Files can be dragged onto the arrange timeline (R-UI-02); the arrange
    // view accepts the drop and emits `ModelAction::ImportFiles`.
    if icon == Icon::FileAudio {
        resp.dnd_set_drag_payload(FileDragPayload { path: n.clone() });
    }
    let r = rect.shrink2(Vec2::new(8.0, 1.0));
    let hover = theme::animate_bool(ui.ctx(), resp.id.with("h"), resp.hovered());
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
        TEXT,
    );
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
    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 28.0, rect.top() + 2.0),
        Pos2::new(rect.right() - 6.0, rect.bottom() - 2.0),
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
        let track_count = model.doc().tracks.len();
        if track_count == 0 {
            state.selected_track = 0;
        } else {
            state.selected_track = state.selected_track.min(track_count - 1);
        }
        if layout.dock_tab == DockTab::Devices
            && let Some(t) = model.doc().tracks.get(state.selected_track)
        {
            ui.label(
                egui::RichText::new(format!("Track: {}", t.name))
                    .font(theme::body(theme::FONT_SMALL))
                    .color(TEXT_DIM),
            );
        }
    });
    ui.add_space(8.0);
    match layout.dock_tab {
        DockTab::Mixer => mixer_panel(ui, state, model, intents),
        DockTab::Devices => device_chain_panel(ui, state, model),
    }
}

/// Deterministic temporary ids used only by the Wave-1 shell adapter.
///
/// The current `UiModel` projection does not expose document ids. T-22 must
/// replace this positional mapping with real `TrackId`s from the document. The
/// ids never leave `app_shell` except inside the pure views' emitted commands.
fn shell_track_id(index: usize) -> TrackId {
    const BASE: u128 = 0x5421_0000_0000_0000_0000_0000_0000;
    TrackId::from_u128(BASE + index as u128)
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
    let data = MixerData {
        tracks: doc
            .tracks
            .iter()
            .enumerate()
            .map(|(index, t)| MixerStripData {
                track_id: shell_track_id(index),
                name: t.name.clone(),
                color: t.color,
                volume_db: t.volume_db,
                pan: t.pan,
                mute: t.mute,
                solo: t.solo,
                meter: meter_data(model.track_meter(index)),
                selected: index == state.selected_track,
            })
            .collect(),
        master: MasterStripData {
            volume_db: doc.master_volume_db,
            meter: meter_data(model.master_meter()),
        },
    };

    for action in state.mixer_view.show(ui, &data) {
        match action {
            MixerAction::SelectTrack(track) => {
                if let Some(index) = data.tracks.iter().position(|t| t.track_id == track) {
                    state.selected_track = index;
                }
            }
            MixerAction::Command(EditCommand::SetTrackMix { track, mix }) => {
                let Some(index) = data.tracks.iter().position(|t| t.track_id == track) else {
                    continue;
                };
                match mix {
                    TrackMix::Volume(v) => {
                        intents.action(ModelAction::SetTrackVolume(index, v.get()));
                    }
                    TrackMix::Pan(v) => intents.action(ModelAction::SetTrackPan(index, v)),
                    TrackMix::Mute(v) => intents.action(ModelAction::SetMute(index, v)),
                    TrackMix::Solo(v) => intents.action(ModelAction::SetSolo(index, v)),
                }
            }
            MixerAction::Command(EditCommand::SetMasterVolume { volume_db }) => {
                intents.action(ModelAction::SetMasterVolume(volume_db.get()));
            }
            // The legacy `ModelAction` seam cannot represent undo gestures.
            // T-22 consumes these edges directly; ignoring them here is better
            // than losing or duplicating the continuous parameter commands.
            MixerAction::BeginGesture(_) | MixerAction::EndGesture | MixerAction::Command(_) => {}
        }
    }
}

fn device_chain_panel(ui: &mut Ui, state: &mut DockState, model: &dyn UiModel) {
    if model.doc().tracks.is_empty() {
        toasts::empty_state(
            ui,
            ui.available_rect_before_wrap(),
            Icon::Plug,
            "No track selected",
            "Select a track to see its devices",
        );
        return;
    }

    let index = state
        .selected_track
        .min(model.doc().tracks.len().saturating_sub(1));
    let track_id = shell_track_id(index);
    let target = DeviceTarget::Track(track_id);
    let view = &mut state.device_view;
    let chain = state.device_chains.entry(track_id).or_insert_with(|| {
        // Distinct deterministic seeds keep egui ids stable while avoiding
        // accidental reuse between per-track demo chains.
        FakeDeviceData::chain(target, 0xD21_0000 + index as u128 * 0x1000)
    });
    chain.target = target;
    chain.owner_name = model.doc().tracks.get(index).map(|t| t.name.clone());
    chain.sample_rate = model.engine().sample_rate.max(1);

    for action in view.show(ui, chain) {
        match action {
            DeviceChainAction::Command(cmd) => {
                // Wave 1 has no document-device seam in `UiModel`, so the dock
                // uses the pure view's local adapter. This preserves direct,
                // testable interaction while keeping all command generation in
                // core form. T-22 replaces only this arm with document/undo
                // application and engine projection.
                apply_command_to_data(chain, &cmd);
            }
            DeviceChainAction::BeginGesture(_)
            | DeviceChainAction::EndGesture
            | DeviceChainAction::ShowPresets(_) => {}
        }
    }
}
