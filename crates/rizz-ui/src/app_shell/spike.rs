//! T-15a spike composition: the transport bar over the arrange shell, with
//! no docks. The `spike` example and the spike snapshot tests use it.

use egui::{Frame, Ui};

use super::Intents;
use super::arrange::ArrangeView;
use super::transport::{self, TransportBar};
use crate::dev::DevOverlay;
use crate::keymap::{self, CommandId};
use crate::model::{ModelAction, TransportCmd, UiModel};

/// The spike UI.
#[derive(Debug, Clone, Default)]
pub struct SpikeShell {
    /// Arrange view state.
    pub arrange: ArrangeView,
    /// Transport bar state.
    pub transport: TransportBar,
    /// Dev overlay (open by default in the spike).
    pub dev: DevOverlay,
}

impl SpikeShell {
    /// Draws one frame.
    pub fn ui(&mut self, ui: &mut Ui, model: &mut dyn UiModel) {
        let t0 = std::time::Instant::now();
        let ctx = ui.ctx().clone();
        model.advance(f64::from(ctx.input(|i| i.stable_dt).min(0.1)));
        if model.engine().playing {
            ctx.request_repaint();
        }
        let mut intents = Intents::default();
        intents.commands.extend(keymap::pressed_commands(&ctx));

        egui::Panel::top("spike-transport")
            .exact_size(transport::HEIGHT)
            .frame(Frame::NONE)
            .show(ui, |ui| self.transport.show(ui, model, &mut intents));
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let rect = ui.max_rect();
            self.arrange.show(ui, rect, model, &mut intents);
        });

        for c in intents.commands {
            self.command(c, model);
        }
        for a in intents.actions {
            let _ = model.apply(a);
        }
        self.dev.capture_causes(&ctx);
        self.dev.build.record(t0.elapsed().as_secs_f32() * 1000.0);
        let status = model.engine();
        self.dev.show(&ctx, &status);
    }

    fn command(&mut self, c: CommandId, model: &mut dyn UiModel) {
        let end = model.doc().end_ticks() as f64;
        if self.arrange.command(c, end) {
            return;
        }
        let cmd = match c {
            CommandId::PlayStop => Some(if model.engine().playing {
                TransportCmd::Stop
            } else {
                TransportCmd::Play
            }),
            CommandId::ReturnToStart | CommandId::GoToStart => {
                Some(TransportCmd::Seek(rizz_core::Ticks(0)))
            }
            CommandId::ToggleLoop => {
                let d = model.doc();
                Some(TransportCmd::SetLoop(
                    d.loop_range
                        .map(|(a, b)| (rizz_core::Ticks(a), rizz_core::Ticks(b))),
                    !d.loop_enabled,
                ))
            }
            CommandId::ToggleDevOverlay => {
                self.dev.open = !self.dev.open;
                None
            }
            _ => None,
        };
        if let Some(cmd) = cmd {
            let _ = model.apply(ModelAction::Transport(cmd));
        }
    }
}
