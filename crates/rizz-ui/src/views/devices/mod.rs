//! Horizontal device-chain panel (R-UI-04).
//!
//! Cards are data-driven snapshots. Every user edit is returned as an
//! `EditCommand` (or as the small view action `ShowPresets`) rather than being
//! applied here. This keeps the panel independent of the parallel Wave-2 model
//! redesign and lets T-22 route edits through document/undo/ParamBlock paths.

mod bass;
mod data;
mod equalizer;
mod param_knob;
mod sound;
pub use equalizer::set_equalizer_spectrum;
mod visuals;

use egui::{Align2, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};

use rizz_core::document::BuiltinKind;
use rizz_core::edit::EditCommand;
use rizz_core::ids::DeviceId;

pub use data::{
    BassReading, CompressorLiveData, DeviceCardData, DeviceChainData, DeviceParamData,
    DevicePickerEntry, DevicePickerKind, FakeDeviceData, apply_command_to_data,
};
pub use param_knob::{ParamKnob, format_param_value};
pub use visuals::{
    FILTER_MAX_HZ, FILTER_MIN_HZ, compressor_static_output_db, compressor_transfer_samples,
    filter_curve_db, filter_curve_samples, filter_db_to_y, filter_handle_norm, filter_settings,
    filter_y_to_db, freq_to_norm, norm_to_freq, paint_compressor_visual, paint_filter_curve,
};

use super::{EditEvent, GestureTracker};
use crate::theme::{
    self, ACCENT_A, Icon, RADIUS_CONTROL, RADIUS_PANEL, STROKE, TEXT_DIM, lerp_color,
};
use crate::widgets::{Button, ButtonKind, Card, Toggle};

fn caption_color(ui: &Ui) -> egui::Color32 {
    // An explicit secondary text colour (e.g. in the live dock) already
    // accounts for contrast against raised cards. Don't dim it twice.
    ui.visuals()
        .weak_text_color
        .unwrap_or_else(|| TEXT_DIM.gamma_multiply(0.75))
}

/// The document can be a revision ahead of the audible plan during a rebind.
/// Never attribute the previous source's samples to the new picker label.
fn key_level_db(
    source: Option<rizz_core::TrackId>,
    reading: Option<(rizz_core::TrackId, f32)>,
) -> Option<f32> {
    let (id, peak) = reading?;
    (source == Some(id) && peak.is_finite() && peak >= 0.).then(|| 20. * peak.max(0.001).log10())
}

fn paint_key_level(ui: &Ui, button: Rect, db: f32) {
    // Keep the meter inside the existing button so it cannot widen a narrow
    // header or take pointer events from the Key menu.
    let rail = Rect::from_min_max(
        Pos2::new(button.left() + 3., button.bottom() - 3.),
        Pos2::new(button.right() - 3., button.bottom() - 1.),
    );
    let fill = ((db + 60.) / 60.).clamp(0., 1.);
    ui.painter().rect_filled(rail, 1., STROKE);
    if fill > 0. {
        let mut bar = rail;
        bar.set_width(rail.width() * fill);
        ui.painter().rect_filled(bar, 1., ACCENT_A);
    }
}

/// User intent emitted by [`DeviceChainView`].
#[derive(Debug, Clone, PartialEq)]
pub enum DeviceChainAction {
    /// Starts one continuous parameter undo gesture.
    BeginGesture(String),
    /// A pure document edit.
    Command(EditCommand),
    /// Ends the current continuous parameter gesture.
    EndGesture,
    /// The user opened the presets menu item. Preset browsing is a T-22/app
    /// responsibility in Wave 2; the view deliberately emits a placeholder.
    ShowPresets(DeviceId),
    /// Copy the native settings, assigning a new identity on paste.
    Copy(DeviceId),
}

impl From<EditEvent> for DeviceChainAction {
    fn from(e: EditEvent) -> Self {
        match e {
            EditEvent::BeginGesture(label) => Self::BeginGesture(label),
            EditEvent::Command(cmd) => Self::Command(cmd),
            EditEvent::EndGesture => Self::EndGesture,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ReorderDrag {
    device: DeviceId,
    accumulated_x: f32,
}

/// Stateful device-chain component. State is limited to gestures/reorder drag;
/// the chain itself is always supplied as input data.
#[derive(Debug, Default)]
pub struct DeviceChainView {
    bass_readings: std::collections::HashMap<DeviceId, BassReading>,
    key_strip: Option<crate::vm::mixer::Strip>,
    key_edit: Option<crate::vm::mixer::Intent>,
    gestures: GestureTracker,
    filter_drag: Option<egui::Id>,
    reorder: Option<ReorderDrag>,
}

impl DeviceChainView {
    /// Replace the entire frame so lost and disconnected meters cannot stick.
    pub fn project_bass_readings(
        &mut self,
        values: impl IntoIterator<Item = (DeviceId, BassReading)>,
    ) {
        self.bass_readings.clear();
        self.bass_readings.extend(values);
    }
    /// Share the mixer's revision and source choices without coupling the
    /// device view to the host's patch format.
    pub fn show_routed(
        &mut self,
        ui: &mut Ui,
        data: &DeviceChainData,
        strip: Option<&crate::vm::mixer::Strip>,
    ) -> (Vec<DeviceChainAction>, Option<crate::vm::mixer::Intent>) {
        self.key_strip = strip
            .filter(|s| data.target == rizz_core::edit::DeviceTarget::Track(s.track))
            .cloned();
        let actions = self.show(ui, data);
        self.key_strip = None;
        (actions, self.key_edit.take())
    }
    /// Creates a device-chain view.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A hidden panel won't receive the pointer release. Only its current
    /// owner may close the controller gesture, once.
    pub(crate) fn interrupt_filter(&mut self) -> bool {
        self.filter_drag
            .take()
            .is_some_and(|id| self.gestures.cancel(id))
    }

    /// Draws the horizontal device chain and returns emitted intent.
    pub fn show(&mut self, ui: &mut Ui, data: &DeviceChainData) -> Vec<DeviceChainAction> {
        let mut out = Vec::new();
        let previous = self.filter_drag.take();
        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.add_space(12.0);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if data.devices.is_empty() {
                        ui.vertical(|ui| {
                            ui.add_space(12.0);
                            ui.label(
                                egui::RichText::new("No devices")
                                    .font(theme::medium(theme::FONT_BODY))
                                    .color(TEXT_DIM),
                            );
                            ui.label(
                                egui::RichText::new("Use + to insert a device")
                                    .font(theme::body(theme::FONT_SMALL))
                                    .color(caption_color(ui)),
                            );
                        });
                    }
                    for index in 0..data.devices.len() {
                        self.add_button(ui, data, index, &mut out);
                        let width = card_width(&data.devices[index]);
                        ui.allocate_ui(Vec2::new(width, ui.available_height()), |ui| {
                            self.device_card(ui, data, index, width, &mut out);
                        });
                    }
                    self.add_button(ui, data, data.devices.len(), &mut out);
                    ui.add_space(12.0);
                });
            });
        // A removed/bypassed card or lost capture may never see drag_stopped.
        // Close its gesture before any new owner emits edits.
        if let Some(id) = previous
            && self.filter_drag != Some(id)
            && self.gestures.cancel(id)
        {
            out.insert(0, DeviceChainAction::EndGesture);
        }
        out
    }

    fn add_button(
        &mut self,
        ui: &mut Ui,
        data: &DeviceChainData,
        index: usize,
        out: &mut Vec<DeviceChainAction>,
    ) {
        ui.push_id(("device-add", index), |ui| {
            // Insertion slots are fixed-width columns. Centring directly in
            // the horizontal scroll layout would otherwise consume the whole
            // scroll width and push cards far off-screen.
            let slot = Vec2::new(42.0, ui.available_height().min(170.0));
            ui.allocate_ui(slot, |ui| {
                ui.with_layout(
                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        let r = ui.add(
                            Button::icon(
                                Icon::Plus,
                                format!("Insert device at position {}", index + 1),
                            )
                            .kind(ButtonKind::Secondary)
                            .min_size(Vec2::new(34.0, 34.0)),
                        );
                        use crate::app_shell::docks::{LibraryMailbox, LibraryTarget, SoundKind};
                        if r.enabled()
                            && !ui.ctx().any_popup_open()
                            && ui.memory(|m| m.top_modal_layer().is_none())
                            && let Some(kind) = r.dnd_hover_payload::<SoundKind>()
                            && matches!(*kind, SoundKind::Device(_) | SoundKind::Chain(_))
                        {
                            ui.painter().rect_stroke(
                                r.rect,
                                4.,
                                Stroke::new(2., ACCENT_A),
                                StrokeKind::Inside,
                            );
                            if r.dnd_release_payload::<SoundKind>().is_some() {
                                LibraryMailbox::send(
                                    ui.ctx(),
                                    *kind,
                                    LibraryTarget::Slot(
                                        data.target,
                                        index,
                                        data.devices.get(index).map(|d| d.id),
                                    ),
                                );
                            }
                        }
                        egui::Popup::menu(&r).show(|ui| {
                            ui.set_min_width(170.0);
                            egui::ScrollArea::vertical()
                                .max_height(320.)
                                .show(ui, |ui| {
                                    for entry in &data.available_devices {
                                        if ui.button(&entry.name).clicked() {
                                            out.push(DeviceChainAction::Command(
                                                entry.add_command(data.target, index),
                                            ));
                                            ui.close();
                                        }
                                    }
                                });
                            if data.available_devices.is_empty() {
                                ui.label("No devices available");
                            }
                        });
                    },
                );
            });
        });
    }

    fn device_card(
        &mut self,
        ui: &mut Ui,
        chain: &DeviceChainData,
        index: usize,
        width: f32,
        out: &mut Vec<DeviceChainAction>,
    ) {
        let device = &chain.devices[index];
        let title = device.title.clone();
        let accent = if device.enabled {
            ACCENT_A
        } else {
            TEXT_DIM.gamma_multiply(0.5)
        };
        // Card::show takes the header and body closures at the same time, so
        // their mutable captures must be disjoint. Header intent/reorder state
        // is collected separately and joined in visual order afterwards.
        let mut reorder = self.reorder.take();
        let strip = self.key_strip.take();
        let mut binding = None;
        let mut header_actions = Vec::new();
        let mut body_actions = Vec::new();
        Card::new(title).width(width).accent(accent).show(
            ui,
            |ui| {
                Self::card_header(ui, chain, index, width, &mut reorder, &mut header_actions);
                if let Some(strip) = &strip
                    && let Some((_, current)) = strip.keys.iter().find(|(id, _)| *id == device.id)
                {
                    ui.push_id((device.id, strip.revision, "key"), |ui| {
                        let selected = current.map_or("None", |source| {
                            strip
                                .sources
                                .iter()
                                .find(|s| s.0 == source)
                                .map_or("Missing", |s| s.1.as_str())
                        });
                        let level = key_level_db(*current, device.key_peak);
                        let response = ui.menu_button(if current.is_some() { "Key •" } else { "Key" }, |ui| {
                            ui.label(format!("Key source: {selected}"));
                            if let Some(db) = level {
                                if db <= -60. {
                                    ui.label("Input peak: ≤ −60 dBFS");
                                } else {
                                    ui.label(format!("Input peak: {db:.1} dBFS"));
                                }
                            }
                            let mut choice = *current;
                            if ui.selectable_value(&mut choice, None, "None").clicked() {
                                ui.close();
                            }
                            for (source, label) in strip.sources.iter() {
                                if *source != strip.track
                                    && ui
                                        .selectable_value(&mut choice, Some(*source), label)
                                        .clicked()
                                {
                                    ui.close();
                                }
                            }
                            binding = strip.intent(crate::vm::mixer::Action::Key {
                                device: device.id,
                                source: choice,
                            });
                        })
                        .response;
                        if let Some(db) = level {
                            paint_key_level(ui, response.rect, db);
                        }
                        let help = if device.plugin_key_refusal.is_some() {
                            "The plugin is using its main input only. Choose None to remove the route."
                        } else if device.type_id == "clap" {
                            "Request the plugin’s first sidechain input. Choose None to disconnect it."
                        } else {
                            "Set the Key control to External to use this source."
                        };
                        response.on_hover_text(format!("Key input: {selected}. {help}"));
                    });
                }
            },
            |ui| {
                let device = &chain.devices[index];
                let kind = BuiltinKind::from_type_str(&device.type_id);
                match kind {
                    Some(BuiltinKind::Equalizer) => equalizer::show(ui, device, &mut body_actions),
                    Some(BuiltinKind::Filter) => {
                        ui.push_id(("filter", device.id), |ui| {
                            self.filter_card(
                                ui,
                                device,
                                width,
                                chain.sample_rate,
                                &mut body_actions,
                            );
                        });
                    }
                    Some(BuiltinKind::Compressor) => {
                        ui.horizontal(|ui| {
                            let visual_w = 104.0;
                            let curve = Rect::from_min_size(ui.cursor().min, Vec2::new(88.0, 88.0));
                            let meter = Rect::from_min_size(
                                Pos2::new(curve.right() + 5.0, curve.top()),
                                Vec2::new(9.0, 88.0),
                            );
                            let total = Rect::from_min_max(
                                curve.min,
                                Pos2::new(meter.right(), curve.bottom()),
                            );
                            let (_, _) =
                                ui.allocate_exact_size(Vec2::new(visual_w, 92.0), Sense::hover());
                            paint_compressor_visual(
                                ui,
                                curve,
                                meter,
                                &device.params,
                                device.compressor,
                                device.enabled,
                            );
                            let _ = total;
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                // Keep the three key controls together below
                                // the two rows of main compressor controls.
                                self.param_rows(ui, device, 4, &mut body_actions);
                            });
                        });
                    }
                    Some(k) if k != BuiltinKind::GainPan => {
                        let reading=self.bass_readings.get(&device.id).filter(|_|device.enabled);
                        let page = bass::panel(ui,device,k,width-26.,reading).unwrap_or_else(||sound::panel(ui, device, k, width - 26.));
                        let mut controls = device.clone();
                        controls.params = page
                            .into_iter()
                            .filter_map(|i| device.params.get(i).cloned())
                            .collect();
                        self.param_rows(ui, &controls, 8, &mut body_actions);
                    }
                    _ => {
                        if device.params.is_empty() {
                            plugin_placeholder(ui, device);
                        } else {
                            self.param_rows(ui, device, 5, &mut body_actions);
                        }
                    }
                }
                ui.add_space(3.0);
                ui.label(
                    egui::RichText::new(format!("latency: {} spl", device.latency_samples))
                        .font(theme::mono(9.5))
                        .color(caption_color(ui)),
                );
            },
        );
        self.reorder = reorder;
        self.key_strip = strip;
        if binding.is_some() {
            self.key_edit = binding;
        }
        out.extend(header_actions);
        out.extend(body_actions);
    }

    fn card_header(
        ui: &mut Ui,
        chain: &DeviceChainData,
        index: usize,
        width: f32,
        reorder: &mut Option<ReorderDrag>,
        out: &mut Vec<DeviceChainAction>,
    ) {
        let device = &chain.devices[index];
        let device_id = device.id;
        device_menu(ui, chain, index, out);

        let mut enabled = device.enabled;
        let toggle_response =
            ui.add(Toggle::new(&mut enabled, format!("{} enabled", device.title)).hide_label());
        if toggle_response.changed() && enabled != device.enabled {
            out.push(DeviceChainAction::Command(EditCommand::SetDeviceEnabled {
                device: device_id,
                enabled,
            }));
        }

        // Drag reorder handle. The menu remains the keyboard-accessible way to
        // reorder; dragging is the direct-manipulation path required by R-UI-04.
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(20.0, 24.0), Sense::click_and_drag());
        let drag_name = format!("Drag {} to reorder", device.title);
        response
            .clone()
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &drag_name));
        let hover = theme::animate_bool(
            ui.ctx(),
            response.id.with("h"),
            response.hovered() || response.dragged(),
        );
        if hover > 0.0 {
            ui.painter().rect_filled(
                rect,
                RADIUS_CONTROL,
                egui::Color32::from_white_alpha((hover * 12.0) as u8),
            );
        }
        Icon::GripVertical.paint(
            ui,
            rect.shrink(3.0),
            14.0,
            lerp_color(TEXT_DIM, ACCENT_A, hover),
        );
        if response.drag_started() {
            *reorder = Some(ReorderDrag {
                device: device_id,
                accumulated_x: 0.0,
            });
        }
        if response.dragged()
            && let Some(mut drag) = *reorder
            && drag.device == device_id
        {
            drag.accumulated_x += response.drag_delta().x;
            let threshold = (width * 0.55).max(70.0);
            if drag.accumulated_x > threshold && index + 1 < chain.devices.len() {
                out.push(DeviceChainAction::Command(EditCommand::MoveDevice {
                    device: device_id,
                    target: chain.target,
                    index: index + 1,
                }));
                drag.accumulated_x = 0.0;
            } else if drag.accumulated_x < -threshold && index > 0 {
                out.push(DeviceChainAction::Command(EditCommand::MoveDevice {
                    device: device_id,
                    target: chain.target,
                    index: index - 1,
                }));
                drag.accumulated_x = 0.0;
            }
            *reorder = Some(drag);
        }
        if response.drag_stopped() {
            *reorder = None;
        }
    }

    fn filter_commands(
        &mut self,
        edits: &mut Vec<EditEvent>,
        response: &egui::Response,
        label: &str,
        commands: Vec<EditCommand>,
    ) {
        if response.dragged() {
            self.filter_drag = Some(response.id);
        }
        self.gestures.commands(edits, response, label, commands);
    }

    fn filter_card(
        &mut self,
        ui: &mut Ui,
        device: &DeviceCardData,
        width: f32,
        sample_rate: u32,
        out: &mut Vec<DeviceChainAction>,
    ) {
        use crate::vm::filter::{FilterCard, Intent};
        let card = FilterCard::new(device.id, device.enabled, |key| {
            visuals::param_value(&device.params, key)
        });
        let settings = card.settings();
        let sense = if device.enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width - 26.0, 76.0), sense);
        let dual = visuals::filter_uses_gain(settings.mode);
        let label = if dual {
            "Filter frequency and gain handle"
        } else {
            "Filter frequency handle"
        };
        let help = if !device.enabled {
            "Filter bypassed. Enable it to edit."
        } else if dual {
            "Drag horizontally for frequency and vertically for gain. Focus the Frequency or Gain knob and use arrow keys or Enter."
        } else {
            "Drag horizontally for frequency. Focus the Frequency knob and use arrow keys or Enter."
        };
        response
            .widget_info(|| WidgetInfo::slider(device.enabled, f64::from(settings.freq_hz), label));
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(help));
        let response = response.on_hover_text(help);
        paint_filter_curve(ui, rect, &settings, sample_rate, device.enabled);
        let interactive = device.enabled && ui.input(|i| i.focused);
        let mut edits = Vec::new();
        let commands = if interactive
            && response.dragged()
            && let Some(p) = response.interact_pointer_pos()
        {
            ui.ctx().request_repaint();
            card.commands(Intent::Drag([
                (p.x - rect.left()) / rect.width(),
                (p.y - rect.top()) / rect.height(),
            ]))
        } else {
            Vec::new()
        };
        if interactive {
            self.filter_commands(&mut edits, &response, "Filter Curve", commands);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for &(desc, old) in card.controls() {
                let mut value = old;
                let response = ui.add(
                    ParamKnob::new(&mut value, desc)
                        .modulation(device.param(desc.key).and_then(|p| p.modulation))
                        .diameter(34.0)
                        .enabled(device.enabled),
                );
                crate::app_shell::control_help::register(&response, device, desc.key, value);
                if !interactive {
                    continue;
                }
                let commands = if response.changed() {
                    card.commands(Intent::Set {
                        key: desc.key,
                        value,
                    })
                } else {
                    Vec::new()
                };
                self.filter_commands(
                    &mut edits,
                    &response,
                    &format!("{} {}", device.title, desc.name),
                    commands,
                );
            }
        });
        out.extend(edits.into_iter().map(DeviceChainAction::from));
    }

    fn param_rows(
        &mut self,
        ui: &mut Ui,
        device: &DeviceCardData,
        per_row: usize,
        out: &mut Vec<DeviceChainAction>,
    ) {
        for row in device.params.chunks(per_row.max(1)) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for param in row {
                    let mut value = param.value;
                    let response = ui.add(
                        ParamKnob::new(&mut value, param.desc)
                            .modulation(param.modulation)
                            .diameter(34.0)
                            .enabled(device.enabled),
                    );
                    crate::app_shell::control_help::register(
                        &response,
                        device,
                        param.desc.key,
                        value,
                    );
                    let cmd =
                        (value.to_bits() != param.value.to_bits()).then(|| EditCommand::SetParam {
                            device: device.id,
                            key: param.desc.key.to_owned(),
                            value,
                        });
                    let mut edits = Vec::new();
                    self.gestures.command(
                        &mut edits,
                        &response,
                        &format!("{} {}", device.title, param.desc.name),
                        cmd,
                    );
                    if let Some(help) = rizz_dsp::key::help(param.desc.key)
                        && BuiltinKind::from_type_str(&device.type_id)
                            .is_some_and(rizz_dsp::key::supports_key)
                    {
                        response.on_hover_text(help);
                    }
                    out.extend(edits.into_iter().map(DeviceChainAction::from));
                }
            });
        }
    }
}

fn card_width(device: &DeviceCardData) -> f32 {
    match BuiltinKind::from_type_str(&device.type_id) {
        Some(BuiltinKind::Pump | BuiltinKind::AutoFilter | BuiltinKind::Squash) => 580.,
        Some(BuiltinKind::Filter) => 350.0,
        Some(BuiltinKind::Compressor) => 420.0,
        Some(BuiltinKind::GainPan) => 330.0,
        Some(BuiltinKind::Equalizer) => 600.,
        Some(_) => (device.params.len().clamp(5, 7) as f32 * 68.) + 32.,
        None if device.params.is_empty() => 250.0,
        None => 350.0,
    }
}

fn device_menu(
    ui: &mut Ui,
    chain: &DeviceChainData,
    index: usize,
    out: &mut Vec<DeviceChainAction>,
) {
    let device = &chain.devices[index];
    ui.push_id(("device-menu", device.id), |ui| {
        let r = ui.add(
            Button::icon(Icon::Ellipsis, format!("{} menu", device.title))
                .min_size(Vec2::splat(24.0)),
        );
        egui::Popup::menu(&r).show(|ui| {
            if BuiltinKind::from_type_str(&device.type_id).is_some()
                && ui.button("Copy effect").clicked()
            {
                out.push(DeviceChainAction::Copy(device.id));
                ui.close();
            }
            if let Some(kind) = BuiltinKind::from_type_str(&device.type_id) {
                sound::presets(ui, kind, device, out);
            } else if ui.button("Plugin controls…").clicked() {
                out.push(DeviceChainAction::ShowPresets(device.id));
                ui.close();
            }
            if ui
                .add_enabled(index > 0, egui::Button::new("Move left"))
                .clicked()
            {
                out.push(DeviceChainAction::Command(EditCommand::MoveDevice {
                    device: device.id,
                    target: chain.target,
                    index: index - 1,
                }));
                ui.close();
            }
            if ui
                .add_enabled(
                    index + 1 < chain.devices.len(),
                    egui::Button::new("Move right"),
                )
                .clicked()
            {
                out.push(DeviceChainAction::Command(EditCommand::MoveDevice {
                    device: device.id,
                    target: chain.target,
                    index: index + 1,
                }));
                ui.close();
            }
            if ui.button("Remove").clicked() {
                out.push(DeviceChainAction::Command(EditCommand::RemoveDevice {
                    device: device.id,
                }));
                ui.close();
            }
        });
    });
}

fn plugin_placeholder(ui: &mut Ui, device: &DeviceCardData) {
    let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(190.0, 74.0));
    let (_, response) = ui.allocate_exact_size(rect.size(), Sense::hover());
    ui.painter().rect(
        rect,
        RADIUS_PANEL,
        crate::theme::BG,
        Stroke::new(1.0, STROKE),
        StrokeKind::Inside,
    );
    if let Some(reason) = device.plugin_key_refusal.as_deref() {
        let heading = "Sidechain unavailable";
        let detail = "Main input only";
        response.widget_info(|| {
            WidgetInfo::labeled(
                egui::Role::Pane,
                device.enabled,
                format!("{}: {heading}. {detail}. {reason}", device.title),
            )
        });
        response.on_hover_text(reason);
        ui.painter().text(
            rect.center() - egui::vec2(0., 11.),
            Align2::CENTER_CENTER,
            heading,
            theme::medium(theme::FONT_SMALL + 1.0),
            theme::WARNING,
        );
        ui.painter().text(
            rect.center() + egui::vec2(0., 10.),
            Align2::CENTER_CENTER,
            detail,
            theme::body(theme::FONT_SMALL),
            theme::TEXT,
        );
        return;
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Pane,
            device.enabled,
            format!("{} plugin placeholder", device.title),
        )
    });
    Icon::Plug.paint(
        ui,
        Rect::from_center_size(rect.center() + egui::vec2(-52.0, -8.0), Vec2::splat(22.0)),
        22.0,
        ACCENT_A,
    );
    ui.painter().text(
        rect.center() + egui::vec2(16.0, -12.0),
        Align2::CENTER_CENTER,
        "Hosted plugin",
        theme::medium(theme::FONT_SMALL + 1.0),
        crate::theme::TEXT,
    );
    ui.painter().text(
        rect.center() + egui::vec2(16.0, 8.0),
        Align2::CENTER_CENTER,
        "Parameters are supplied by the host",
        theme::body(theme::FONT_SMALL),
        TEXT_DIM,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::edit::DeviceTarget;
    use rizz_core::ids::TrackId;

    #[test]
    fn plugin_refusal_is_visible_without_hover_and_clears_on_recovery() {
        let mut chain = FakeDeviceData::chain(DeviceTarget::Master, 42);
        let add = DevicePickerEntry::clap("test", "Effect").add_command(chain.target, 0);
        apply_command_to_data(&mut chain, &add);
        let mut h = egui_kittest::Harness::builder()
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, card: &mut DeviceCardData| plugin_placeholder(ui, card),
                chain.devices.remove(0),
            );
        for reason in [None, Some("Input 1 refused activation"), None] {
            h.state_mut().plugin_key_refusal = reason.map(str::to_owned);
            h.run_steps(2);
            let painted = |label: &str| {
                h.output()
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label))
            };
            assert_eq!(painted("Sidechain unavailable"), reason.is_some());
            assert_eq!(painted("Main input only"), reason.is_some());
            assert_eq!(painted("Hosted plugin"), reason.is_none());
        }
    }

    #[test]
    fn key_meter_rejects_stale_sources_and_preserves_silence() {
        let kick = TrackId::from_u128(41);
        let snare = TrackId::from_u128(42);
        let reading = Some((kick, 0.5));
        assert!((key_level_db(Some(kick), reading).unwrap() + 6.0206).abs() < 0.001);
        assert_eq!(key_level_db(Some(snare), reading), None);
        assert_eq!(key_level_db(None, reading), None);
        assert_eq!(key_level_db(Some(kick), None), None);
        assert_eq!(key_level_db(Some(kick), Some((kick, f32::NAN))), None);
        assert!((key_level_db(Some(kick), Some((kick, 0.))).unwrap() + 60.).abs() < 0.001);
    }

    #[test]
    fn picker_entry_creates_builtin_add_command() {
        let entry = DevicePickerEntry::builtin(BuiltinKind::Filter);
        let target = DeviceTarget::Track(TrackId::from_u128(7));
        let cmd = entry.add_command(target, 2);
        match cmd {
            EditCommand::AddDevice {
                target: got,
                index,
                kind,
                ..
            } => {
                assert_eq!(got, target);
                assert_eq!(index, 2);
                assert_eq!(
                    kind,
                    rizz_core::document::DeviceKind::Builtin(BuiltinKind::Filter)
                );
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }
}
