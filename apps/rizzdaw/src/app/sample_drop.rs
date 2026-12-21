//! A paint-only target: the waveform and controls keep their own gestures.
use super::{Kind, RizzApp, Tab};
use egui::{DragAndDrop, FontId, Rect, Stroke, StrokeKind, Ui, vec2};
use rizz_ui::{
    model::{FileDragPayload, UiModel},
    theme,
};
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests;

const MULTIPLE: &str = "Sampler accepts one WAV at a time";
const UNSUPPORTED: &str = "Sampler drop requires a WAV file";

impl RizzApp {
    /// Shared with DockAction::LoadSampler. Studio owns replacement confirmation.
    pub(super) fn load_sampler(&mut self, path: PathBuf, browser: bool) {
        if self.session.read_only() || self.studio.sample_unavailable() || self.studio.exclusive() {
            self.shell.toasts_mut().push(
                Kind::Info,
                "Sampler unavailable · finish loading or open a writable project",
            );
            return;
        }
        self.files.stop();
        self.studio.open_sample_from(path, &self.session, browser);
        self.host.focus();
    }

    /// Called after Studio paints, before arrangement input. `blocked` includes
    /// workspace dialogs and source decoding. Use the original clipped bounds,
    /// not the remaining space below the editor or a competing hover widget.
    pub(super) fn sample_drop(&mut self, ui: &mut Ui, blocked: bool) {
        let drums = self.studio.active_tab() == Some(Tab::Drums);
        if !drums && self.studio.active_tab() != Some(Tab::Sampler) {
            return;
        }
        let rect = ui.clip_rect().intersect(ui.max_rect());
        if !ui.rect_contains_pointer(rect) {
            return;
        }
        let ctx = ui.ctx();
        let browser = DragAndDrop::payload::<FileDragPayload>(ctx);
        let released = browser.is_some() && ui.input(|i| i.pointer.primary_released());
        if released {
            DragAndDrop::clear_payload(ctx);
        }
        // Claim even rejected releases here, never in a lane behind the window.
        let dropped = ui.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        if browser.is_none() && dropped.is_empty() && ui.input(|i| i.raw.hovered_files.is_empty()) {
            return;
        }
        if blocked
            || !ui.is_enabled()
            || self.studio.exclusive()
            || self.session.read_only()
            || self.session.busy()
            || ctx.any_popup_open()
            || ctx.text_edit_focused()
            || ctx.memory(|m| m.top_modal_layer().is_some())
        {
            return;
        }
        let target = if drums {
            self.studio.pad_target()
        } else {
            None
        };
        let rect = target.map_or(rect, |(area, _)| area.intersect(rect));
        let hint = if let Some((_, row)) = target {
            format!("Drop WAV on pad {}", row + 1)
        } else if drums {
            "Drop on a drum row".into()
        } else {
            "Drop WAV into Sampler".into()
        };
        let candidate = match (dropped.as_slice(), browser.as_deref()) {
            ([file], None) => wav(file.path()),
            ([], Some(file)) => wav(Path::new(&file.path)),
            ([], None) => {
                let reason = ui.input(|i| match i.raw.hovered_files.as_slice() {
                    [file] => file.path.as_deref().and_then(|path| wav(path).err()),
                    _ => Some(MULTIPLE),
                });
                overlay(ui, rect, reason, &hint);
                return;
            }
            _ => Err(MULTIPLE),
        };
        if !released && dropped.is_empty() {
            overlay(ui, rect, candidate.err(), &hint);
            return;
        }
        match candidate {
            Ok(path) if drums => {
                if let Some((_, row)) = target {
                    self.studio.load_pad(
                        path.to_owned(),
                        self.session.engine().sample_rate,
                        row,
                        browser.is_some(),
                    );
                } else {
                    self.shell.toasts_mut().push(Kind::Info, hint);
                }
            }
            Ok(path) => self.load_sampler(path.to_owned(), browser.is_some()),
            Err(reason) => self.shell.toasts_mut().push(Kind::Info, reason),
        }
        ctx.request_repaint();
    }
}

fn wav(path: &Path) -> Result<&Path, &'static str> {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
        .then_some(path)
        .ok_or(UNSUPPORTED)
}

fn overlay(ui: &Ui, rect: Rect, reason: Option<&str>, hint: &str) {
    let painter = ui.painter_at(rect);
    let accent = if reason.is_some() {
        theme::WARNING
    } else {
        theme::TRACK_COLORS[8]
    };
    let radius = theme::RADIUS_CONTROL;
    painter.rect(
        rect.shrink(2.),
        radius,
        accent.gamma_multiply(0.12),
        Stroke::new(2., accent),
        StrokeKind::Inside,
    );
    let text = painter.layout(
        reason.unwrap_or(hint).into(),
        FontId::proportional(15.),
        accent,
        (rect.width() - 40.).max(1.),
    );
    let label = Rect::from_center_size(rect.center(), text.size());
    painter.rect(
        label.expand2(vec2(14., 9.)),
        radius,
        theme::PANEL,
        Stroke::new(1., accent),
        StrokeKind::Inside,
    );
    painter.galley(label.min, text, accent);
}
