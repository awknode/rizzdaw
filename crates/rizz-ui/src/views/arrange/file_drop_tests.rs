use super::*;
use crate::{RizzUi, app_shell::Workspace, model::DocumentController};
use egui::{Context, Event, Key, RawInput, pos2, vec2};
use rizz_core::{Rgb, TrackId};
use std::{path::Path, sync::Arc};

#[derive(Debug)]
struct Wav(&'static str);

impl egui::DroppedFile for Wav {
    fn path(&self) -> &Path {
        Path::new(self.0)
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        unreachable!("the UI only forwards paths")
    }
}

fn drop_at(pos: Pos2) -> RawInput {
    RawInput {
        events: vec![Event::PointerMoved(pos)],
        dropped_files: vec![Arc::new(Wav("snare.wav")), Arc::new(Wav("hat.wav"))],
        ..Default::default()
    }
}

fn draw(ctx: &Context, mut input: RawInput, show: impl FnMut(&mut Ui)) -> egui::FullOutput {
    input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.)));
    let mut output = ctx.run_ui(input, show);
    output.textures_delta.clear();
    output
}

#[test]
fn browser_midi_lane_uses_the_arrange_grid_and_never_imports_audio() {
    use crate::app_shell::docks::{MidiDestination, MidiPlacement, MidiSource};
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let mut view = ArrangeView::default();
    view.set_view(0.05, 0.);
    let mut model = DocumentController::empty();
    let id = TrackId::new();
    model
        .edit(EditCommand::AddTrack {
            id,
            name: "Keys".into(),
            color: Rgb::new(20, 70, 100),
            index: None,
        })
        .unwrap();
    let mut intents = Intents::default();
    draw(&ctx, RawInput::default(), |ui| {
        view.show(ui, ui.max_rect(), &model, &mut intents)
    });
    for (modifiers, expected) in [(egui::Modifiers::NONE, 960), (egui::Modifiers::ALT, 1060)] {
        let pos = pos2(HEADER_WIDTH + 53., RULER_HEIGHT + 20.);
        egui::DragAndDrop::set_payload(
            &ctx,
            MidiSource {
                path: "Bass.mid".into(),
                catalog: Default::default(),
                epoch: 7,
                generation: 11,
            },
        );
        let mut received = None;
        draw(
            &ctx,
            RawInput {
                events: vec![
                    Event::ModifiersChanged(modifiers),
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                view.show(ui, ui.max_rect(), &model, &mut intents);
                if let Some(p) = MidiPlacement::take(&ctx) {
                    received = Some(p);
                }
                assert!(MidiPlacement::take(&ctx).is_none());
            },
        );
        let p = received.unwrap();
        assert_eq!(p.destination, MidiDestination::Lane(id, expected));
        assert_eq!((p.source.epoch, p.source.generation), (7, 11));
        assert!(intents.actions.is_empty());
    }
}

#[test]
fn browser_chain_drop_resolves_actual_lane_without_importing_files() {
    use crate::app_shell::docks::{LibraryAction, LibraryMailbox, LibraryTarget, SoundKind};
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let mut view = ArrangeView::default();
    let mut model = DocumentController::empty();
    let track = TrackId::new();
    model
        .edit(EditCommand::AddTrack {
            id: track,
            name: "Bass".into(),
            color: Rgb::new(100, 120, 130),
            index: None,
        })
        .unwrap();
    let mut intents = Intents::default();
    let mut received = None;
    let mut frame = |input| {
        draw(&ctx, input, |ui| {
            view.show(ui, ui.max_rect(), &model, &mut intents);
            if let Some(action) = LibraryMailbox::take(&ctx) {
                received = Some(action);
            }
        });
    };
    frame(RawInput::default());
    egui::DragAndDrop::set_payload(&ctx, SoundKind::Chain("Slate Punch"));
    let pos = pos2(HEADER_WIDTH + 53., RULER_HEIGHT + 20.);
    frame(RawInput {
        events: vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            },
        ],
        ..Default::default()
    });
    assert!(
        matches!(received,Some(LibraryAction{kind:SoundKind::Chain("Slate Punch"),target:LibraryTarget::Track(id)}) if id==track)
    );
    assert!(intents.actions.is_empty());
}

#[test]
fn shell_dialogs_block_os_drops_until_dismissed() {
    for unsaved in [false, true] {
        let ctx = Context::default();
        let mut shell = RizzUi::new(&ctx);
        shell.enable_app_menu();
        shell.arrange.set_view(0.05, 0.);
        let mut model = DocumentController::empty();
        let id = TrackId::new();
        model
            .edit(EditCommand::AddTrack {
                id,
                name: "Kit".into(),
                color: Rgb::new(128, 160, 200),
                index: None,
            })
            .unwrap();
        let frame = |input: RawInput, shell: &mut RizzUi, model: &mut DocumentController| {
            draw(&ctx, input, |ui| shell.ui(ui, model));
        };
        frame(RawInput::default(), &mut shell, &mut model);
        let pos = shell.last_central_rect.min + vec2(HEADER_WIDTH + 53., RULER_HEIGHT + 20.);
        if unsaved {
            assert!(!shell.request_close(&model));
        } else {
            shell.show_shortcuts = true;
        }
        frame(RawInput::default(), &mut shell, &mut model);
        assert!(ctx.memory(|m| m.top_modal_layer().is_some()));
        frame(drop_at(pos), &mut shell, &mut model);
        assert!(model.import_requests.is_empty());
        let mut dismiss = RawInput::default();
        dismiss.events.push(Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        });
        frame(dismiss, &mut shell, &mut model);
        frame(RawInput::default(), &mut shell, &mut model);
        assert!(!shell.show_shortcuts && !shell.unsaved_dialog_open());
        frame(drop_at(pos), &mut shell, &mut model);
        assert_eq!(
            model.import_requests,
            [(vec!["snare.wav".into(), "hat.wav".into()], Some(id), 960)]
        );
    }
}

#[test]
fn floating_editor_blocks_only_covered_lanes_even_when_it_owns_keys() {
    let ctx = Context::default();
    let mut shell = RizzUi::new(&ctx);
    shell.enable_app_menu();
    let mut model = DocumentController::empty();
    let mut frame = |input| {
        draw(&ctx, input, |ui| {
            egui::Window::new("Studio")
                .fixed_pos(pos2(620., 170.))
                .show(&ctx, |ui| {
                    ui.set_min_size(vec2(560., 260.));
                });
            shell.ui_in_workspace(
                ui,
                &mut model,
                Workspace {
                    editor_focus: true,
                    ..Default::default()
                },
            );
        });
        model.import_requests.len()
    };
    frame(RawInput::default());
    assert_eq!(frame(drop_at(pos2(850., 250.))), 0);
    assert_eq!(frame(drop_at(pos2(560., 250.))), 1);
    assert_eq!(model.import_requests[0].1, None);
}

#[test]
fn opening_modal_and_disabled_ui_suppress_hover_and_release_together() {
    let ctx = Context::default();
    let mut view = ArrangeView::default();
    let model = DocumentController::empty();
    let mut frame = |modal, disabled| {
        let mut input = drop_at(pos2(430., 130.));
        input.hovered_files.push(Default::default());
        let mut intents = Intents::default();
        let output = draw(&ctx, input, |ui| {
            if disabled {
                ui.disable();
            }
            view.shell_modal_open = modal;
            view.show(ui, ui.max_rect(), &model, &mut intents);
        });
        let overlay = output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == ACCENT_A.gamma_multiply(0.05)));
        (overlay, intents.actions.len())
    };
    assert_eq!(frame(true, false), (false, 0));
    assert_eq!(frame(false, true), (false, 0));
    assert_eq!(frame(false, false), (true, 1));
}

#[test]
fn browser_release_over_empty_space_keeps_alt_timing() {
    let ctx = Context::default();
    let mut view = ArrangeView::default();
    view.set_view(0.05, 0.);
    let model = DocumentController::empty();
    let mut intents = Intents::default();
    let mut frame = |input| {
        draw(&ctx, input, |ui| {
            view.show(ui, ui.max_rect(), &model, &mut intents)
        });
    };
    frame(RawInput::default());
    egui::DragAndDrop::set_payload(
        &ctx,
        FileDragPayload {
            path: "kick.wav".into(),
        },
    );
    let pos = pos2(HEADER_WIDTH + 53., RULER_HEIGHT + 20.);
    frame(RawInput {
        events: vec![
            Event::ModifiersChanged(egui::Modifiers::ALT),
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::ALT,
            },
        ],
        ..Default::default()
    });
    assert_eq!(
        intents.actions,
        [ModelAction::ImportBrowserAudio {
            path: "kick.wav".into(),
            track: None,
            at_ticks: 1060,
        }]
    );
}
