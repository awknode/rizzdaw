//! Independent Forge editor harness.
//!
//! ```text
//! cargo run -p rizz-ui --example forge_editor
//! ```
//!
//! This is a host-independent editing harness. Apply/Cancel requests are
//! captured and displayed locally; project ownership, undo and host automation
//! gestures intentionally remain outside it.

use eframe::egui;
use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::{presets, recipes};
use rizz_ui::{
    theme,
    views::forge::{Editor, scalar_slider},
    vm::forge::{Action, Draft, Inputs, Mapping, Preset, Target, analysis::Frames},
};
use serde_json::Value;

struct App {
    editor: Editor,
    draft: Draft,
    presets: Vec<Preset>,
    mappings: Vec<Mapping>,
    frames: Option<Frames>,
    frame_position: Option<f32>,
    waveform: Vec<f32>,
    notice: String,
}

fn mappings(p: &presets::Preset) -> Vec<Mapping> {
    if !p.has_macros() {
        return Vec::new();
    }
    presets::MACROS
        .into_iter()
        .zip(["lfo1.sync", "matrix.1.depth", "filter1.drive", "osc1.pos"])
        .map(|(label, key)| Mapping {
            label: label.into(),
            key: key.into(),
        })
        .collect()
}

fn preset(p: &presets::Preset) -> Result<Preset, String> {
    Ok(Preset {
        name: p.name.into(),
        patch: serde_json::from_str(&p.patch_json()).map_err(|e| e.to_string())?,
        mappings: mappings(p),
    })
}

impl App {
    fn new() -> Result<Self, String> {
        let presets = presets::ALL
            .iter()
            .map(preset)
            .collect::<Result<Vec<_>, _>>()?;
        let initial = presets
            .iter()
            .find(|p| p.name == "Wobble 1/8T")
            .or_else(|| presets.first())
            .ok_or("No factory Forge presets")?;
        let draft = Draft::new(
            Target {
                track: TrackId::new(),
                slot: DeviceId::new(),
                revision: 1,
            },
            initial.patch.clone(),
        )?;
        Ok(Self {
            editor: Editor::default(),
            mappings: initial.mappings.clone(),
            draft,
            presets,
            frames: None,
            frame_position: None,
            waveform: Vec::new(),
            notice: "Harness only · Apply is captured, not published".into(),
        })
    }

    fn update_waveform(&mut self) {
        let table = self.draft.value("osc1.table");
        let Some(recipe) = table
            .as_ref()
            .and_then(Value::as_str)
            .and_then(recipes::find)
        else {
            self.waveform.clear();
            return;
        };
        if self.frames.as_ref().is_none_or(|f| f.name != recipe.name) {
            self.frames = Some(Frames::build(recipe));
            self.frame_position = None;
        }
        let position = self.draft.plain("osc1.pos").unwrap_or_default() as f32;
        if self.frame_position != Some(position)
            && let Some(frames) = &self.frames
        {
            self.waveform = frames.samples(position);
            self.frame_position = Some(position);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.update_waveform();
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(theme::TEXT_DIM, &self.notice);
        });
        ui.separator();
        let mut control_error = None;
        egui::Frame::new()
            .fill(theme::PANEL)
            .stroke(egui::Stroke::new(1., theme::STROKE))
            .corner_radius(9)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.colored_label(theme::signal::AQUA, "SHARED CONTROL · OSC 1 POSITION");
                if let Some(outcome) = scalar_slider(ui, &mut self.draft, "osc1.pos", "Position") {
                    control_error = outcome.error;
                }
            });
        if let Some(error) = control_error {
            self.notice = error;
        }
        ui.separator();
        let inputs = Inputs {
            presets: &self.presets,
            waveform: &self.waveform,
            mappings: &self.mappings,
        };
        if let Some(action) = self.editor.show(ui, &mut self.draft, inputs) {
            self.notice = match action {
                Action::Apply(request) => format!(
                    "Captured Apply for {} · {} · replace={}",
                    request.target.slot,
                    request.last_touched.unwrap_or("no parameter"),
                    request.replace
                ),
                Action::Cancel => "Captured Cancel · local draft reset".into(),
            };
        }
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Forge shared editor harness")
            .with_inner_size([1120.0, 780.0])
            .with_min_inner_size([420.0, 280.0]),
        ..Default::default()
    };
    eframe::run_native(
        "forge-shared-editor-harness",
        options,
        Box::new(|cc| {
            theme::install(&cc.egui_ctx);
            Ok(Box::new(App::new().map_err(|e| e.to_string())?))
        }),
    )
}
