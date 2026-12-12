//! Native creation tools and timeline shortcuts. Loop state lives only in
//! the document. All range edits use the same undoable path as the ruler.

use egui::{Align, Frame, Layout, RichText, Ui, vec2};
use rizz_core::{Ticks, edit::EditCommand};

use super::{
    Intents,
    about::AQUA,
    transport::{AppMenu, format_bbt, samples_to_ticks},
};
use crate::keymap::{self, CommandId};
use crate::model::{ModelAction, UiModel};
use crate::theme::{self, BG, Icon, TEXT, TEXT_DIM};
use crate::widgets::Button;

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

pub(super) fn strip(ui: &mut Ui, model: &dyn UiModel, intents: &mut Intents) {
    egui::Panel::top("studio-strip")
        .exact_size(44.)
        .frame(Frame::NONE.fill(BG))
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                let compact = ui.available_width() < 1160.;
                ui.add_space(12.);
                if !compact {
                    ui.label(RichText::new("STUDIO").font(theme::mono(12.)).color(AQUA));
                    ui.add_space(8.);
                }
                for (id, _, icon) in TOOLS {
                    let title = keymap::spec(id).label;
                    let mut button = Button::new(title);
                    if !compact {
                        button = button.with_icon(icon);
                    }
                    if ui
                        .add(
                            button
                                .icon_tint(match id {
                                    CommandId::Drums => theme::TRACK_COLORS[2],
                                    CommandId::Record => theme::DANGER,
                                    CommandId::Ideas => theme::WARNING,
                                    CommandId::Sampler | CommandId::MixMap => AQUA,
                                    _ => theme::TRACK_COLORS[7],
                                })
                                .tooltip(match id {
                                    CommandId::Drums => "Build a beat in the drum grid".to_owned(),
                                    CommandId::MixMap => {
                                        "Open Mix Map for routing, effects and automation"
                                            .to_owned()
                                    }
                                    CommandId::Ideas => {
                                        "Preview a mix idea for the selected track".to_owned()
                                    }
                                    _ => format!("Open {title}"),
                                }),
                        )
                        .clicked()
                    {
                        intents.command(id);
                    }
                }
                let gap = if compact { 4. } else { 16. };
                ui.add_space(gap);
                ui.separator();
                ui.add_space(gap);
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
                if ui
                    .add_enabled(
                        selected,
                        Button::new("Selection")
                            .enabled(selected)
                            .full_name("Loop Selection".into())
                            .tooltip("Loop from first selected clip start to last end"),
                    )
                    .clicked()
                {
                    intents.command(CommandId::LoopSelection);
                }
                for (id, bars) in PRESETS {
                    let label = keymap::spec(id).label;
                    let active = doc.loop_enabled
                        && doc.loop_range.is_some_and(|(a, b)| b - a == bars * BAR);
                    if ui
                        .add(
                            Button::new(bars.to_string())
                                .min_size(vec2(36., 28.))
                                .selected(active)
                                .full_name(label.into())
                                .tooltip(format!("{label} from the bar containing the playhead")),
                        )
                        .clicked()
                    {
                        intents.command(id);
                    }
                }
                ui.label(RichText::new("bars").color(TEXT_DIM));
                ui.add_space(12.);
                let caption = match doc.loop_range {
                    Some((a, b)) => format!(
                        "{}  →  {}",
                        format_bbt(a as f64).trim(),
                        format_bbt(b as f64).trim()
                    ),
                    None => "Drag the ruler to set a loop".into(),
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(caption)
                            .font(theme::mono(12.))
                            .color(if doc.loop_enabled { TEXT } else { TEXT_DIM }),
                    )
                    .truncate(),
                )
                .on_hover_text("Drag the ruler to change the range. Hold Alt to bypass snapping.");
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::MockModel, palette};
    use egui_kittest::{Harness, kittest::Queryable};

    #[test]
    fn drums_strip_and_palette_share_the_same_host_request() {
        let entry = palette::entries(&[], &[])
            .into_iter()
            .find(|e| e.label == "Drums")
            .unwrap();
        assert_eq!(entry.item, palette::PaletteItem::Command(CommandId::Drums));
        for width in [960., 1280.] {
            let model = MockModel::empty();
            let mut h = Harness::builder()
                .with_size(vec2(width, 80.))
                .with_context_setup(theme::install)
                .build_ui_state(
                    move |ui, intents| strip(ui, &model, intents),
                    Intents::default(),
                );
            h.run_steps(2);
            assert!(h.get_by_label("Loop 8 bars").rect().right() <= width);
            h.get_by_label("Drums").click();
            h.run_steps(2);
            assert_eq!(h.state().commands, [CommandId::Drums]);
            assert_eq!(tool(h.state().commands[0]), Some(AppMenu::Drums));
        }
    }
}
