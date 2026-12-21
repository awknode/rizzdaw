//! The launcher only forwards a path. Decoding stays on the sampler load path.

use std::path::{Path, PathBuf};

use egui::{Align2, CursorIcon, Response, Stroke, StrokeKind, Ui};

use super::{AQUA, BG, theme};
use crate::model::FileDragPayload;

fn wav(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
}

pub(super) fn target(ui: &Ui, button: &Response) -> Option<(PathBuf, bool)> {
    // Raw OS drops bypass egui hit-testing. Check the clipped layer on the
    // release frame too, even if no hover event preceded it.
    if !button.enabled()
        || !ui.rect_contains_pointer(button.rect)
        || ui.memory(|m| m.top_modal_layer().is_some())
        || ui.ctx().any_popup_open()
        || ui.ctx().text_edit_focused()
    {
        return None;
    }

    let browser = button.dnd_hover_payload::<FileDragPayload>();
    let (valid, released) = ui.input(|i| {
        match i.raw.dropped_files.as_slice() {
            [file] if browser.is_none() && wav(file.path()) => {
                return Some((true, Some(file.path().to_owned())));
            }
            [] => (),
            _ => return Some((false, None)),
        }
        let valid = match (browser.as_deref(), i.raw.hovered_files.as_slice()) {
            (Some(file), []) => wav(Path::new(&file.path)),
            (None, [file]) => file.path.as_deref().is_none_or(wav),
            (None, []) => return None,
            _ => false,
        };
        Some((valid, None))
    })?;

    let (color, cursor, label) = if valid {
        (AQUA, CursorIcon::Copy, "Drop")
    } else {
        (theme::WARNING, CursorIcon::NotAllowed, "WAV")
    };
    ui.ctx().set_cursor_icon(cursor);
    ui.painter().rect(
        button.rect.expand(1.),
        theme::RADIUS_CONTROL,
        color,
        Stroke::new(1., theme::TEXT),
        StrokeKind::Inside,
    );
    ui.painter().text(
        button.rect.center(),
        Align2::CENTER_CENTER,
        label,
        theme::semibold(theme::FONT_BODY),
        BG,
    );

    if valid && browser.is_some() && ui.input(|i| i.pointer.primary_released()) {
        return button
            .dnd_release_payload::<FileDragPayload>()
            .map(|file| (PathBuf::from(&file.path), true));
    }
    released.map(|path| (path, false))
}
