//! Native creation tools and timeline shortcuts. Loop state lives only in
//! the document. All range edits use the same undoable path as the ruler.

#[cfg(test)]
mod drop_tests;
mod sampler_drop;

use std::path::PathBuf;

use egui::{Align, Frame, Layout, RichText, Stroke, Ui, vec2};
use rizz_core::{Ticks, edit::EditCommand};

use super::{
    Intents,
    about::AQUA,
    transport::{AppMenu, format_bbt, samples_to_ticks},
};
use crate::keymap::{self, CommandId};
use crate::model::{ModelAction, UiModel};
use crate::theme::{self, BG, Icon, PANEL, STROKE, TEXT, TEXT_DIM};
use crate::widgets::{Button, ButtonKind};

const BAR: i64 = 3840;
const PRESETS: [(CommandId, i64); 4] = [
    (CommandId::LoopOne, 1),
    (CommandId::LoopTwo, 2),
    (CommandId::LoopFour, 4),
    (CommandId::LoopEight, 8),
];
const TOOLS: [(CommandId, AppMenu, Icon); 6] = [
    (CommandId::MidiStudio, AppMenu::MidiStudio, Icon::Music),
    (CommandId::Drums, AppMenu::Drums, Icon::Activity),
    (CommandId::Sampler, AppMenu::Sampler, Icon::AudioWaveform),
    (CommandId::Record, AppMenu::Record, Icon::Mic),
    (CommandId::MixMap, AppMenu::MixMap, Icon::SlidersHorizontal),
    (CommandId::Ideas, AppMenu::Ideas, Icon::Sparkles),
];

pub(super) fn tool(id: CommandId) -> Option<AppMenu> {
    if id == CommandId::AgentLink {
        return Some(AppMenu::AgentLink);
    }
    TOOLS.iter().find(|t| t.0 == id).map(|t| t.1)
}

pub(super) fn loop_edit(
    id: CommandId,
    model: &dyn UiModel,
) -> Option<Result<ModelAction, &'static str>> {
    let doc = model.doc();
    let range = if id == CommandId::LoopSelection {
        let selection = model.selection();
        let span = selection
            .clips
            .into_iter()
            .filter_map(|id| {
                let (track, index) = doc.find_clip(id)?;
                let clip = &doc.tracks[track].clips[index];
                Some((clip.start, clip.end()))
            })
            .reduce(|(a, b), (s, e)| (a.min(s), b.max(e)));
        span.ok_or("Select one or more clips to loop")
    } else {
        let (_, bars) = PRESETS.iter().find(|p| p.0 == id)?;
        let status = model.engine();
        let ticks = samples_to_ticks(status.position_samples, doc.tempo_bpm, status.sample_rate)
            .max(0.)
            .round() as i64;
        let start = ticks / BAR * BAR;
        start
            .checked_add(BAR * bars)
            .map(|end| (start, end))
            .ok_or("Loop exceeds the timeline")
    };
    Some(range.map(|(start, end)| {
        ModelAction::Edit(EditCommand::SetLoop {
            range: Some((Ticks(start), Ticks(end))),
            enabled: true,
        })
    }))
}

const MUSICAL: &str =
    "Musical: show MIDI notes and drum steps on editable clips, waveforms on audio.";
const WAVES: &str = "Waveforms: show the audio waveform on every clip.";

pub(super) fn preview_menu(ui: &mut Ui, waveform_only: &mut bool) {
    ui.label(RichText::new("Clip previews").color(TEXT_DIM));
    for (mode, name, tip) in [(false, "Musical", MUSICAL), (true, "Waveforms", WAVES)] {
        if ui
            .radio_value(waveform_only, mode, name)
            .on_hover_text(tip)
            .clicked()
        {
            ui.close();
        }
    }
}

fn preview_button(ui: &mut Ui, waveform_only: &mut bool) {
    let (mode, icon, tip, next) = if *waveform_only {
        ("Waveforms", Icon::AudioWaveform, WAVES, "Musical")
    } else {
        ("Musical", Icon::Music, MUSICAL, "Waveforms")
    };
    let name = format!("Clip previews: {mode}");
    // Keep the hit target stationary across mode changes.
    let button = if ui.available_width() >= 132. {
        Button::new(mode)
            .with_icon(icon)
            .full_name(name)
            .min_size(vec2(124., 28.))
    } else {
        Button::icon(icon, name).kind(ButtonKind::Secondary)
    };
    if ui
        .add(
            button
                .icon_tint(AQUA)
                .tooltip(format!("Clip previews · {tip}\nSwitch to {next}")),
        )
        .clicked()
    {
        *waveform_only = !*waveform_only;
    }
}

pub(super) fn strip(
    ui: &mut Ui,
    model: &dyn UiModel,
    intents: &mut Intents,
    active_studio: Option<CommandId>,
    waveform_only: &mut bool,
    inspector_open: bool,
) -> Option<(PathBuf, bool)> {
    let mut sample = None;
    egui::Panel::top("studio-strip")
        .exact_size(44.)
        .frame(Frame::NONE.fill(BG))
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                let width = ui.available_width();
                sample = studio_tools(ui, intents, active_studio);
                divider(ui, width >= 900.);
                loop_controls(ui, model, intents, width < 600.);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(if width < 900. { 4. } else { 12. });
                    if ui.available_width() >= 32. {
                        preview_button(ui, waveform_only);
                    }
                    if ui.available_width() >= 48. {
                        let button = if ui.available_width() >= 128. {
                            Button::new("Inspector").with_icon(Icon::SlidersHorizontal)
                        } else {
                            Button::icon(Icon::SlidersHorizontal, "Inspector")
                        };
                        if ui
                            .add(
                                button
                                    .selected(inspector_open)
                                    .accent(AQUA)
                                    .shortcut(keymap::shortcut_text(CommandId::ToggleInspector))
                                    .tooltip("Inspect the selected clips or track"),
                            )
                            .clicked()
                        {
                            intents.command(CommandId::ToggleInspector);
                        }
                    }
                    if ui.available_width() >= 72. {
                        ui.label(RichText::new("CLIPS").font(theme::mono(12.)).color(AQUA));
                        divider(ui, true);
                    }
                    if ui.available_width() >= 120. {
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            loop_caption(ui, model)
                        });
                    }
                });
            });
        });
    sample
}

fn divider(ui: &mut Ui, spacious: bool) {
    let width = if spacious { 16. } else { 6. };
    let (rect, _) = ui.allocate_exact_size(vec2(width, 22.), egui::Sense::hover());
    ui.painter()
        .vline(rect.center().x, rect.y_range(), Stroke::new(1., STROKE));
}

fn studio_tools(
    ui: &mut Ui,
    intents: &mut Intents,
    active_studio: Option<CommandId>,
) -> Option<(PathBuf, bool)> {
    let width = ui.available_width();
    let compact = width < 1160.;
    let mut sample = None;
    ui.add_space(if width < 900. { 4. } else { 12. });
    if !compact {
        ui.label(RichText::new("STUDIO").font(theme::mono(12.)).color(AQUA));
        ui.add_space(8.);
    }
    for (id, _, icon) in TOOLS {
        if id == CommandId::MixMap {
            divider(ui, width >= 900.);
        }
        let title = keymap::spec(id).label;
        let button = if !compact {
            Button::new(title).with_icon(icon)
        } else if width < 900. {
            let min_width = if id == CommandId::Sampler { 40. } else { 28. };
            Button::icon(icon, title).min_size(vec2(min_width, 28.))
        } else {
            Button::new(title)
        };
        let active = active_studio == Some(id);
        let auxiliary = matches!(id, CommandId::MixMap | CommandId::Ideas);
        let response = ui.add(
            button
                .kind(if auxiliary && !active {
                    ButtonKind::Ghost
                } else {
                    ButtonKind::Secondary
                })
                .selected(active)
                .accent(AQUA)
                .shortcut(keymap::shortcut_text(id))
                .icon_tint(match id {
                    CommandId::Drums => theme::TRACK_COLORS[2],
                    CommandId::Record => theme::DANGER,
                    CommandId::Ideas => theme::WARNING,
                    CommandId::Sampler | CommandId::MixMap => AQUA,
                    _ => theme::TRACK_COLORS[7],
                })
                .tooltip(match id {
                    CommandId::Drums => "Drums · Build a beat in the drum grid".to_owned(),
                    CommandId::Sampler => "Open Sampler or drop one WAV here".to_owned(),
                    CommandId::Record => "Open Record · Capture starts separately".to_owned(),
                    CommandId::MixMap => {
                        "Open Mix Map for routing, effects and automation".to_owned()
                    }
                    CommandId::Ideas => {
                        "Ideas · Preview a mix idea for the selected track".to_owned()
                    }
                    _ => format!("Open {title} · Edit notes in the piano roll"),
                }),
        );
        if active {
            // A separate marker distinguishes selection from keyboard focus.
            let center = response.rect.center_bottom() + vec2(0., 4.);
            ui.painter().rect_filled(
                egui::Rect::from_center_size(center, vec2(response.rect.width() * 0.64, 2.)),
                1.,
                AQUA,
            );
        }
        if id == CommandId::Sampler {
            sample = sampler_drop::target(ui, &response);
        }
        if response.clicked() && sample.is_none() {
            intents.command(id);
        }
    }
    sample
}

fn loop_controls(ui: &mut Ui, model: &dyn UiModel, intents: &mut Intents, collapse: bool) {
    let doc = model.doc();
    if ui
        .add(
            Button::new("Loop")
                .with_icon(Icon::Repeat)
                .selected(doc.loop_enabled)
                .accent(AQUA)
                .tooltip("Toggle loop")
                .shortcut(keymap::shortcut_text(CommandId::ToggleLoop)),
        )
        .clicked()
    {
        intents.command(CommandId::ToggleLoop);
    }
    let selected = !model.selection().clips.is_empty();
    if collapse {
        ui.spacing_mut().interact_size.y = 28.;
        ui.menu_button("Range", |ui| {
            for id in std::iter::once(CommandId::LoopSelection).chain(PRESETS.map(|p| p.0)) {
                let enabled = id != CommandId::LoopSelection || selected;
                if ui
                    .add_enabled(enabled, egui::Button::new(keymap::spec(id).label))
                    .clicked()
                {
                    intents.command(id);
                    ui.close();
                }
            }
        });
        return;
    }
    let selection = ui
        .add_enabled(
            selected,
            Button::new("Selection")
                .enabled(selected)
                .full_name("Loop Selection".into())
                .tooltip("Loop from first selected clip start to last end"),
        )
        .on_disabled_hover_text("Select one or more clips to loop");
    if selection.clicked() {
        intents.command(CommandId::LoopSelection);
    }
    Frame::NONE
        .fill(PANEL)
        .stroke(Stroke::new(1., STROKE))
        .corner_radius(theme::RADIUS_CONTROL)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 1.;
            for (id, bars) in PRESETS {
                let label = keymap::spec(id).label;
                let active =
                    doc.loop_enabled && doc.loop_range.is_some_and(|(a, b)| b - a == bars * BAR);
                if ui
                    .add(
                        Button::new(bars.to_string())
                            .min_size(vec2(32., 26.))
                            .kind(ButtonKind::Ghost)
                            .accent(AQUA)
                            .selected(active)
                            .full_name(label.into())
                            .tooltip(format!("{label} from the bar containing the playhead")),
                    )
                    .clicked()
                {
                    intents.command(id);
                }
            }
        });
    if ui.available_width() >= 84. {
        ui.label(RichText::new("bars").color(TEXT_DIM));
    }
}

fn loop_caption(ui: &mut Ui, model: &dyn UiModel) {
    let doc = model.doc();
    ui.add_space(12.);
    let caption = match doc.loop_range {
        Some((a, b)) => theme::signal::value(format!(
            "{} → {}",
            format_bbt(a as f64).trim(),
            format_bbt(b as f64).trim()
        ))
        .color(if doc.loop_enabled { TEXT } else { TEXT_DIM }),
        None => theme::signal::hint("Drag ruler to loop"),
    };
    ui.add(egui::Label::new(caption).truncate())
        .on_hover_text("Drag the ruler to change the range. Hold Alt to bypass snapping.");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RizzUi, app_shell::Workspace, model::MockModel, palette};
    use egui::accesskit::Toggled;
    use egui_kittest::{
        Harness,
        kittest::{NodeT, Queryable},
    };

    #[test]
    fn drums_strip_and_palette_share_the_same_host_request() {
        let entry = palette::entries(&[], &[])
            .into_iter()
            .find(|e| e.label == "Drums")
            .unwrap();
        assert_eq!(entry.item, palette::PaletteItem::Command(CommandId::Drums));
        for width in [
            480., 600., 616., 640., 900., 920., 960., 1024., 1160., 1180., 1280., 1440.,
        ] {
            let model = MockModel::empty();
            let mut h = Harness::builder()
                .with_size(vec2(width, 80.))
                .with_context_setup(theme::install)
                .build_ui_state(
                    move |ui, (intents, mode)| {
                        strip(ui, &model, intents, Some(CommandId::Drums), mode, false);
                    },
                    (Intents::default(), false),
                );
            h.run_steps(2);
            let preview = h.get_by_label("Clip previews: Musical").rect();
            if width >= 1280. {
                assert!(preview.width() >= 124.);
            }
            // The harness central panel insets the strip on both sides.
            let last = if width < 616. { "Range" } else { "Loop 8 bars" };
            assert!(h.get_by_label(last).rect().right() < preview.left());
            assert!(preview.right() <= width && preview.width() >= 28.);
            for (id, _, _) in TOOLS {
                let tool = h.get_by_label(keymap::spec(id).label);
                let expected = if id == CommandId::Drums {
                    Toggled::True
                } else {
                    Toggled::False
                };
                assert_eq!(tool.accesskit_node().toggled(), Some(expected));
            }
            h.get_by_label("Clip previews: Musical").click();
            h.run_steps(2);
            assert_eq!(h.get_by_label("Clip previews: Waveforms").rect(), preview);
            h.get_by_label("Drums").click();
            h.run_steps(2);
            assert_eq!(h.state().0.commands, [CommandId::Drums]);
            assert_eq!(tool(h.state().0.commands[0]), Some(AppMenu::Drums));
        }
    }

    #[test]
    fn preview_keyboard_reaches_arrange_and_respects_backdrop() {
        let mut h = Harness::builder()
            .with_size(vec2(1280., 720.))
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, (shell, model, workspace)| {
                    let shell = shell.get_or_insert_with(|| {
                        let mut shell = RizzUi::new(ui.ctx());
                        shell.enable_app_menu();
                        shell
                    });
                    shell.ui_in_workspace(ui, model, *workspace);
                },
                (None::<RizzUi>, MockModel::empty(), Workspace::default()),
            );
        h.run_steps(3);
        h.get_by_label("Clip previews: Musical").focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let shell = h.state().0.as_ref().unwrap();
        assert!(shell.layout.waveform_only && shell.arrange.waveform_only);
        h.state_mut().2.locked = true;
        h.run_steps(2);
        h.get_by_label("Clip previews: Waveforms").click();
        h.run_steps(2);
        assert!(h.state().0.as_ref().unwrap().layout.waveform_only);
        h.state_mut().2.locked = false;
        h.state_mut().0.as_mut().unwrap().show_shortcuts = true;
        h.run_steps(3);
        h.get_by_label("Clip previews: Waveforms").click();
        h.run_steps(2);
        assert!(h.state().0.as_ref().unwrap().layout.waveform_only);
    }
}
