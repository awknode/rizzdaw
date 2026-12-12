//! The transport bar (SPEC §6.3 top row, R-UI-06 visualizer).

use egui::{Align2, Color32, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};

use super::Intents;
use crate::keymap::{CommandId, shortcut_text};
use crate::model::{ModelAction, Selection, UiModel};
use crate::theme::{
    self, ACCENT_A, ACCENT_B, BG, DANGER, Icon, RADIUS_CONTROL, RAISED, STROKE, SUCCESS, TEXT,
    TEXT_DIM, WARNING, lerp_color,
};
use crate::views::visualizer::{Visualizer, VisualizerInput};
use crate::widgets::{Button, ButtonKind, ValueField};

/// Height of the transport bar in points.
pub const HEIGHT: f32 = 56.0;

/// Converts samples to ticks (960 PPQ) at `bpm` and `rate` (§3.1).
#[must_use]
pub fn samples_to_ticks(samples: i64, bpm: f64, rate: u32) -> f64 {
    samples as f64 * bpm * 960.0 / (60.0 * f64::from(rate.max(1)))
}

/// Formats ticks as `BAR.BEAT.TICK`, 1-based bars and beats (4/4, 960 PPQ).
#[must_use]
pub fn format_bbt(ticks: f64) -> String {
    let t = ticks.max(0.0).floor() as i64;
    let bar = t / 3840 + 1;
    let beat = (t % 3840) / 960 + 1;
    let tick = t % 960;
    format!("{bar:>3}.{beat}.{tick:03}")
}

/// Formats seconds as `M:SS.mmm`.
#[must_use]
pub fn format_time(seconds: f64) -> String {
    let s = seconds.max(0.0);
    let m = (s / 60.0).floor() as i64;
    let rem = s - m as f64 * 60.0;
    format!("{m}:{rem:06.3}")
}

/// Transport bar UI state.
#[derive(Debug, Clone, Default)]
pub struct TransportBar {
    /// Reusable sample-pull buffer; the visualizer owns all display state.
    scope: Vec<f32>,
    visualizer: Visualizer,
    bpm_edit: Option<f64>,
    pub(super) native: bool,
    pub(super) request: Option<AppMenu>,
    xruns: u64,
    flash_until: f64,
}

/// Application-only commands outside the shared keymap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMenu {
    MidiStudio,
    EditMidi,
    Drums,
    MixMap,
    Ideas,
    AgentLink,
    Sampler,
    Record,
    Settings,
    Collect,
    Export,
    ExportWav,
    AddTrack,
    Plugins,
}

impl super::RizzUi {
    /// Enables native project operations without exposing them in the demo.
    pub fn enable_app_menu(&mut self) {
        self.transport.native = true;
    }
    pub fn take_app_menu(&mut self) -> Option<AppMenu> {
        self.transport.request.take()
    }
    /// Native dispatch after `ui` has applied selection intents. ClipView
    /// does not carry recipes: check only the double-clicked clip against
    /// the current document. Studio validates the notes before loading.
    pub fn take_app_menu_for(
        &mut self,
        doc: &rizz_core::Document,
        selection: &Selection,
    ) -> Option<AppMenu> {
        let clicked = self.arrange.double_clicked_clip.take();
        if let Some(menu) = self.take_app_menu() {
            return Some(menu);
        }
        let id = clicked?;
        if selection.clips != [id] {
            return None;
        }
        let clip = doc.track(selection.track?)?.clip(id)?;
        let text = clip.passthrough().as_json()?;
        if text.len() > 1024 * 1024 {
            return None;
        }
        let data: serde_json::Value = serde_json::from_str(text).ok()?;
        let pattern = data.get("org.rizzdaw.pattern")?.as_object()?;
        (pattern.len() == 3
            && pattern.get("version")? == 1
            && pattern.get("instrument")? == "synth"
            && pattern.get("midi")?.get("notes")?.is_array())
        .then_some(AppMenu::EditMidi)
    }
    /// The host keeps this continuation while the verified write is in flight.
    pub fn pending_guard(&self) -> Option<super::dialogs::GuardedAction> {
        self.unsaved.pending().cloned()
    }
    pub fn resume_after_save(
        &mut self,
        action: super::dialogs::GuardedAction,
        model: &mut dyn UiModel,
    ) {
        self.guard(action, model);
    }
}

impl TransportBar {
    /// Draws the bar into `ui` (which should be exactly the bar's rect).
    pub fn show(&mut self, ui: &mut Ui, model: &dyn UiModel, intents: &mut Intents) {
        self.show_with_menu(ui, model, intents, |_, _| {});
    }

    /// Like [`Self::show`], with `menu` drawn right after the brand mark.
    pub fn show_with_menu(
        &mut self,
        ui: &mut Ui,
        model: &dyn UiModel,
        intents: &mut Intents,
        menu: impl FnOnce(&mut Ui, &mut Intents),
    ) {
        let status = model.engine();
        let doc = model.doc();
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(rect, 0, theme::PANEL);
        p.hline(
            rect.x_range(),
            theme::snap(&p, rect.bottom() - 0.5),
            Stroke::new(1.0, STROKE),
        );

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(Vec2::new(12.0, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                // Brand mark.
                let (mark, _) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::hover());
                if self.native {
                    super::about::pulse(ui.painter(), mark);
                } else {
                    theme::paint_gradient(ui.painter(), mark, 8, 1.0);
                    ui.painter().text(
                        mark.center(),
                        Align2::CENTER_CENTER,
                        "r",
                        theme::semibold(17.0),
                        Color32::WHITE,
                    );
                }
                ui.add_space(4.0);
                menu(ui, intents);
                if self.native {
                    ui.menu_button("Project", |ui| {
                        for (title, command) in [
                            ("Add audio track", AppMenu::AddTrack),
                            ("Collect and Save…", AppMenu::Collect),
                            ("Export WAV…", AppMenu::ExportWav),
                            ("Export JSON (debug)…", AppMenu::Export),
                            ("Plugin controls", AppMenu::Plugins),
                            ("Settings…", AppMenu::Settings),
                        ] {
                            if ui.button(title).clicked() {
                                self.request = Some(command);
                                ui.close();
                            }
                        }
                    });
                }
                ui.add_space(8.0);

                if ui
                    .add(
                        Button::icon(Icon::SkipBack, "Return to start")
                            .shortcut(shortcut_text(CommandId::ReturnToStart)),
                    )
                    .clicked()
                {
                    intents.command(CommandId::ReturnToStart);
                }
                let play_icon = if status.playing {
                    Icon::Square
                } else {
                    Icon::Play
                };
                let play_name = if status.playing { "Stop" } else { "Play" };
                if ui
                    .add(
                        Button::icon(play_icon, play_name)
                            .kind(ButtonKind::Primary)
                            .min_size(Vec2::new(40.0, 32.0))
                            .shortcut(shortcut_text(CommandId::PlayStop)),
                    )
                    .clicked()
                {
                    intents.command(CommandId::PlayStop);
                }
                if ui
                    .add(
                        Button::icon(Icon::Repeat, "Loop")
                            .selected(doc.loop_enabled)
                            .shortcut(shortcut_text(CommandId::ToggleLoop)),
                    )
                    .clicked()
                {
                    intents.command(CommandId::ToggleLoop);
                }
                ui.add_space(12.0);

                // Clock.
                let ticks = samples_to_ticks(
                    status.position_samples,
                    doc.tempo_bpm,
                    status.sample_rate.max(1),
                );
                let secs = status.position_samples as f64 / f64::from(status.sample_rate.max(1));
                let (clock, resp) = ui.allocate_exact_size(Vec2::new(148.0, 40.0), Sense::hover());
                let bbt = format_bbt(ticks);
                resp.widget_info(|| {
                    let mut i = WidgetInfo::labeled(Role::Label, true, "Position");
                    i.current_text_value = Some(bbt.clone());
                    i
                });
                ui.painter().rect(
                    clock,
                    RADIUS_CONTROL,
                    BG,
                    Stroke::new(1.0, STROKE),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    Pos2::new(clock.center().x, clock.top() + 4.0),
                    Align2::CENTER_TOP,
                    &bbt,
                    theme::mono(theme::FONT_DISPLAY),
                    TEXT,
                );
                ui.painter().text(
                    Pos2::new(clock.center().x, clock.bottom() - 3.0),
                    Align2::CENTER_BOTTOM,
                    format_time(secs),
                    theme::mono(10.0),
                    TEXT_DIM,
                );
                ui.add_space(8.0);

                // Tempo.
                let mut bpm = self.bpm_edit.unwrap_or(doc.tempo_bpm);
                let r = ui.add(
                    ValueField::new(&mut bpm, 20.0..=999.0)
                        .label("Tempo")
                        .suffix(" BPM")
                        .decimals(1)
                        .speed(0.1)
                        .width(96.0),
                );
                if r.drag_started() {
                    intents.action(ModelAction::BeginGesture("Change Tempo".into()));
                }
                if r.changed() {
                    self.bpm_edit = Some(bpm);
                    intents.action(ModelAction::SetTempo(bpm));
                }
                if r.drag_stopped() {
                    intents.action(ModelAction::EndGesture);
                }
                if !r.dragged() && !r.has_focus() {
                    self.bpm_edit = None;
                }
                chip(ui, "4/4", "Time signature");
                chip(ui, "1/16", "Grid");

                // Right side.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui
                        .add(
                            Button::new("Search")
                                .with_icon(Icon::Search)
                                .min_size(Vec2::new(if self.native { 100.0 } else { 150.0 }, 30.0))
                                .shortcut(shortcut_text(CommandId::CommandPalette))
                                .tooltip("Command palette"),
                        )
                        .clicked()
                    {
                        intents.command(CommandId::CommandPalette);
                    }
                    if self.native {
                        // Keep the OSC/FFT overlay's `put` from resetting the
                        // native toolbar cursor inside the trace. Advance by
                        // the bounds of the whole visualizer before the CPU.
                        ui.scope(|ui| self.visualizer(ui, model));
                    } else {
                        self.visualizer(ui, model);
                    }
                    let time = ui.input(|i| i.time);
                    if self.xruns < status.xrun_count {
                        self.flash_until = time + 0.3;
                    }
                    self.xruns = status.xrun_count;
                    let flash = time < self.flash_until;
                    if flash {
                        ui.ctx().request_repaint();
                    }
                    cpu_meter(ui, &status, flash);
                });
            },
        );
    }

    fn visualizer(&mut self, ui: &mut Ui, model: &dyn UiModel) {
        let status = model.engine();
        let w = if ui.ctx().content_rect().width() < 1500.0 {
            150.0
        } else {
            220.0
        };
        self.scope.clear();
        model.scope(&mut self.scope);
        // Only the UI thread consumes the master's mono samples. The
        // visualizer owns the FFT history and stop/fade behaviour.
        let _actions = self.visualizer.show(
            ui,
            Vec2::new(w, 36.0),
            VisualizerInput {
                samples: &self.scope,
                playing: status.playing,
                sample_rate: status.sample_rate,
            },
        );
    }
}

fn chip(ui: &mut Ui, text: &str, name: &str) {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::mono(theme::FONT_MONO), TEXT);
    let size = Vec2::new(g.size().x + 16.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let label = format!("{name}: {text}");
    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
    ui.painter().rect(
        rect,
        RADIUS_CONTROL,
        RAISED,
        Stroke::new(1.0, STROKE),
        StrokeKind::Inside,
    );
    ui.painter().galley(rect.center() - g.size() * 0.5, g, TEXT);
}

fn cpu_meter(ui: &mut Ui, status: &crate::model::EngineStatusSnapshot, flash: bool) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(86.0, 28.0), Sense::hover());
    let load = status.callback_load_pct_avg.clamp(0.0, 100.0);
    resp.widget_info(|| WidgetInfo::slider(true, f64::from(load), "Audio engine load"));
    let p = ui.painter();
    p.text(
        Pos2::new(rect.left(), rect.top() + 2.0),
        Align2::LEFT_TOP,
        "CPU",
        theme::medium(10.0),
        TEXT_DIM,
    );
    p.text(
        Pos2::new(rect.right() - 14.0, rect.top() + 2.0),
        Align2::RIGHT_TOP,
        format!("{load:.0}%"),
        theme::mono(10.0),
        TEXT,
    );
    // xrun dot.
    let dot = Pos2::new(rect.right() - 4.0, rect.top() + 8.0);
    let xr = if status.xrun_count > 0 {
        DANGER
    } else {
        SUCCESS.gamma_multiply(0.8)
    };
    p.circle_filled(dot, 3.0, xr);
    let bar = Rect::from_min_size(
        Pos2::new(rect.left(), rect.bottom() - 8.0),
        Vec2::new(rect.width(), 4.0),
    );
    p.rect_filled(bar, 2, if flash { DANGER } else { RAISED });
    let w = bar.width() * load / 100.0;
    if w > 0.5 {
        let c = if load > 90.0 || flash {
            DANGER
        } else if load > 70.0 {
            WARNING
        } else {
            lerp_color(ACCENT_A, ACCENT_B, load / 100.0)
        };
        p.rect_filled(
            Rect::from_min_size(bar.min, Vec2::new(w, bar.height())),
            2,
            c,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_double_click_selects_then_edits_only_synth_clips() {
        use crate::{RizzUi, model::DocumentController};
        use egui_kittest::{Harness, kittest::Queryable};
        use rizz_core::{
            Clip, ClipId, Document, MediaId, Passthrough, ProjectId, ProjectMeta, Rgb, Ticks,
            Track, TrackId,
        };
        use std::sync::Arc;

        struct Host {
            shell: Option<RizzUi>,
            model: DocumentController,
            actions: Vec<AppMenu>,
        }
        for (recipe, expected) in [
            (None, None),
            (Some(r#"{"other":"org.rizzdaw.pattern"}"#), None),
            (
                Some(
                    r#"{"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{"version":1,"notes":[],"tone":"Silk","scale":"Major","root":0,"step":240,"bars":1}}}"#,
                ),
                Some(AppMenu::EditMidi),
            ),
        ] {
            let id = ClipId::new();
            let track = TrackId::new();
            let mut clip = Clip::new(id, MediaId::new(), Ticks(0), Ticks(3840))
                .unwrap()
                .with_name("Phrase");
            if let Some(data) = recipe {
                clip = clip.with_passthrough(Passthrough::from_json(data));
            }
            let lane = Track::new(track, "Track", Rgb::new(70, 80, 90)).with_clip(Arc::new(clip));
            let doc = Document::new(ProjectMeta::new(ProjectId::new(), "test", "t", "0"))
                .with_tracks(vec![Arc::new(lane)]);
            let mut h = Harness::builder()
                .with_size(egui::vec2(1280., 720.))
                .with_step_dt(1. / 60.)
                .with_context_setup(theme::install)
                .build_ui_state(
                    |ui, host: &mut Host| {
                        let shell = host.shell.get_or_insert_with(|| {
                            let mut shell = RizzUi::new(ui.ctx());
                            shell.enable_app_menu();
                            shell
                        });
                        shell.ui(ui, &mut host.model);
                        if let Some(action) =
                            shell.take_app_menu_for(host.model.document(), &host.model.selection())
                        {
                            host.actions.push(action);
                        }
                    },
                    Host {
                        shell: None,
                        model: DocumentController::new(Arc::new(doc)),
                        actions: vec![],
                    },
                );
            h.run_steps(3);
            h.get_by_label("clip Phrase").click();
            h.run_steps(2);
            assert_eq!(h.state().model.selection(), Selection::single(id, track));
            assert!(h.state().actions.is_empty());
            h.get_by_label("clip Phrase").click();
            h.run_steps(3);
            assert_eq!(h.state().actions, expected.as_slice());
            assert!(!h.state().model.is_dirty());
        }
    }

    #[test]
    fn bbt_formatting() {
        assert_eq!(format_bbt(0.0), "  1.1.000");
        assert_eq!(format_bbt(3840.0 + 960.0 + 12.0), "  2.2.012");
    }

    #[test]
    fn samples_to_ticks_at_120_bpm() {
        // §3.1: one beat (960 ticks) at 120 BPM / 48 kHz is 24 000 samples.
        assert!((samples_to_ticks(24_000, 120.0, 48_000) - 960.0).abs() < 1e-9);
    }

    #[test]
    fn time_formatting() {
        assert_eq!(format_time(61.5), "1:01.500");
    }
}
