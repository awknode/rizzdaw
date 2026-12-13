//! Keyboard and pointer reference for the native workspace.

use egui::{Align, Context, Frame, Id, Label, Layout, RichText, ScrollArea, Stroke, Ui, vec2};

use crate::keymap::{self, COMMANDS, CommandId, Group};
use crate::theme::{self, Icon, PANEL, RAISED, STROKE, TEXT, TEXT_DIM};
use crate::widgets::Button;

pub(super) const TOOLS: [CommandId; 6] = [
    CommandId::MidiStudio,
    CommandId::Drums,
    CommandId::Sampler,
    CommandId::Record,
    CommandId::MixMap,
    CommandId::Ideas,
];

pub(super) fn show(ctx: &Context) -> bool {
    let frame = Frame::NONE
        .fill(PANEL)
        .stroke(Stroke::new(1., STROKE))
        .corner_radius(theme::RADIUS_PANEL + 4)
        .inner_margin(14);
    let modal = egui::Modal::new(Id::unique("native-shortcuts"))
        .frame(frame)
        .show(ctx, |ui| {
            let size = (ctx.content_rect().size() - vec2(54., 54.))
                .min(vec2(820., 720.))
                .max(vec2(1., 1.));
            ui.set_width(size.x);
            ui.set_height(size.y);
            let close = ui
                .horizontal(|ui| {
                    ui.label(
                        RichText::new("Keyboard Shortcuts")
                            .font(theme::semibold(18.))
                            .color(TEXT),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let close = ui
                            .add(Button::icon(Icon::X, "Close shortcuts").min_size(vec2(28., 28.)));
                        if ui.available_width() >= 40. {
                            ui.label(
                                RichText::new("Esc")
                                    .font(theme::mono(theme::FONT_MONO))
                                    .color(TEXT_DIM),
                            );
                        }
                        close.clicked()
                    })
                    .inner
                })
                .inner;
            ui.separator();
            let page = ui.available_height() * 0.85;
            ScrollArea::vertical()
                .min_scrolled_height(0.)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if !ctx.any_popup_open()
                        && ctx.memory(|m| m.top_modal_layer() == Some(ui.layer_id()))
                    {
                        for (key, delta) in
                            [(egui::Key::PageUp, page), (egui::Key::PageDown, -page)]
                        {
                            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                                ui.scroll_with_delta_animation(
                                    vec2(0., delta),
                                    egui::style::ScrollAnimation::none(),
                                );
                            }
                        }
                    }
                    ui.spacing_mut().item_spacing = vec2(24., 3.);
                    if ui.available_width() >= 650. {
                        ui.columns_const(|[left, right]| {
                            timeline(left);
                            workspace(right);
                        });
                    } else {
                        workspace(ui);
                        timeline(ui);
                    }
                });
            close
        });
    !modal.should_close() && !modal.inner
}

fn timeline(ui: &mut Ui) {
    section(ui, "Arrangement keys · Transport");
    group(ui, Group::Transport);
    section(ui, "Navigate · Select without moving");
    group(ui, Group::Navigate);
    hint(
        ui,
        "Track keys clear clip selection. Previous and next clip cross tracks, skipping empty tracks. Plain arrows move selected clips.",
    );
    section(ui, "Edit clips");
    group(ui, Group::Edit);
    section(ui, "View");
    group(ui, Group::View);
}

fn workspace(ui: &mut Ui) {
    section(ui, "Open tools");
    command(ui, CommandId::EditSelectedClip);
    for id in TOOLS {
        command(ui, id);
    }
    hint(ui, "Record opens the panel without starting a take.");

    section(ui, "Studio keys · Editor focused");
    row(ui, "Preview / stop draft", "Ctrl+Space");
    row(ui, "Move in the drum grid", "Arrow keys");
    row(ui, "Toggle focused drum step", "Space");
    row(ui, "Open drum step menu", "Shift+F10");
    row(ui, "Erase a piano roll note", "Alt+click");
    hint(
        ui,
        "Press Esc to leave Studio or click a track header to return to arrangement keys.",
    );

    section(ui, "Files & gestures");
    hint(
        ui,
        "Drag a WAV from Files to a track to add a clip, or to the Sampler button or editor to load it.",
    );
    hint(
        ui,
        "Right-click a sample, clip, note or drum step for actions.",
    );
    row(ui, "Toggle a clip in the selection", "Shift+click");
    row(ui, "Zoom at the pointer", "Ctrl+wheel");

    section(ui, "Project files");
    group(ui, Group::File);
    if cfg!(debug_assertions) {
        group(ui, Group::Help);
    }
}

fn group(ui: &mut Ui, group: Group) {
    for c in COMMANDS {
        if c.group == group && !TOOLS.contains(&c.id) && c.id != CommandId::EditSelectedClip {
            command(ui, c.id);
        }
    }
}

fn command(ui: &mut Ui, id: CommandId) {
    if let Some(keys) = keymap::shortcut_text(id) {
        row(ui, keymap::spec(id).label, &keys);
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(6.);
    ui.label(
        RichText::new(title)
            .font(theme::semibold(theme::FONT_HEADING))
            .color(theme::track_color(8)),
    );
    ui.separator();
}

fn hint(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).color(TEXT_DIM)).wrap());
}

fn row(ui: &mut Ui, label: &str, keys: &str) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 22.),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            Frame::NONE
                .fill(RAISED)
                .stroke(Stroke::new(1., STROKE))
                .corner_radius(4)
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(keys)
                            .font(theme::mono(theme::FONT_MONO))
                            .color(TEXT),
                    );
                });
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(RichText::new(label).color(TEXT)).wrap());
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Key;
    use egui_kittest::{Harness, kittest::Queryable};

    #[test]
    fn help_shows_registered_keys_and_focus_scopes_and_consumes_escape() {
        let mut h = Harness::builder()
            .with_size(vec2(1280., 720.))
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, open| {
                    if *open {
                        *open = show(ui.ctx());
                        assert!(!ui.input(|i| i.key_pressed(Key::Escape)));
                    }
                },
                true,
            );
        h.run_steps(3);
        let song = h.get_by_label("Play / Stop").rect();
        let preview = h.get_by_label("Preview / stop draft").rect();
        assert!(song.right() < preview.left());
        assert!(preview.right() < h.get_by_label("Ctrl+Space").rect().left());
        for id in TOOLS
            .into_iter()
            .chain([CommandId::EditSelectedClip])
            .chain(
                COMMANDS
                    .iter()
                    .filter(|row| row.group == Group::Navigate)
                    .map(|row| row.id),
            )
        {
            if let Some(keys) = keymap::shortcut_text(id) {
                let label = h.get_by_label(keymap::spec(id).label).rect();
                let cap = h.get_by_label(&keys).rect();
                assert!(label.right() < cap.left() && label.y_range().contains(cap.center().y));
            }
        }
        h.key_press(Key::Escape);
        h.run_steps(2);
        assert!(!h.state());
    }

    #[test]
    fn short_screen_keeps_close_button_above_scrollable_content() {
        let mut h = Harness::builder()
            .with_size(vec2(320., 240.))
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, open| {
                    if *open {
                        *open = show(ui.ctx());
                    }
                },
                true,
            );
        h.run_steps(3);
        let close = h.get_by_label("Close shortcuts").rect();
        assert!(close.right() < 320. && close.top() > 0., "{close:?}");
        let editor = h.get_by_label("Ctrl+E").rect();
        assert!(editor.top() > close.bottom());
        h.key_press(Key::PageDown);
        h.run_steps(3);
        assert_eq!(close, h.get_by_label("Close shortcuts").rect());
        assert!(h.get_by_label("Ctrl+E").rect().top() < editor.top());
        h.get_by_label("Close shortcuts").click();
        h.run_steps(2);
        assert!(!h.state());
    }
}
