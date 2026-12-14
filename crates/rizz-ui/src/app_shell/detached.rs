//! W0 viewport experiment. The opt-in driver lives in `tests/mixer_window.rs`.
//! No project, session or panel contents are owned by a window.

use egui::{Context, Ui, ViewportBuilder, ViewportClass, ViewportId};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum DetachablePanel {
    Mixer,
}

impl DetachablePanel {
    pub fn id(self) -> ViewportId {
        ViewportId::from_hash_of(("rizz-panel", self))
    }

    fn builder(self, project: &str) -> ViewportBuilder {
        let name = match self {
            Self::Mixer => "Mixer",
        };
        ViewportBuilder::default()
            .with_title(format!("{name} — {project}"))
            .with_inner_size([1440., 360.])
    }

    /// Pass the original dock renderer by borrow. False means re-dock next frame.
    pub fn immediate(self, ctx: &Context, project: &str, mut draw: impl FnMut(&mut Ui)) -> bool {
        ctx.show_viewport_immediate(self.id(), self.builder(project), |ui, class| {
            let close = match class {
                // Embedded windows share the root's viewport input, including Close.
                ViewportClass::EmbeddedWindow => ui.button("Close mixer").clicked(),
                _ => ui.input(|i| i.viewport().close_requested()),
            };
            draw(ui);
            !close
        })
    }

    /// Comparator only. The callback must resolve its model on the UI thread.
    pub fn deferred(
        self,
        ctx: &Context,
        project: &str,
        draw: impl Fn(&mut Ui) + Send + Sync + 'static,
    ) {
        ctx.show_viewport_deferred(self.id(), self.builder(project), move |ui, _| draw(ui));
    }
}
