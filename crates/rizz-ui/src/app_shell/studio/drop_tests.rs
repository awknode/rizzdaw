use std::{path::Path, sync::Arc};

use super::*;
use crate::model::{FileDragPayload, MockModel};
use egui::{DragAndDrop, Event, PointerButton, Pos2};
use egui_kittest::{Harness, kittest::Queryable};

#[derive(Debug)]
struct File(&'static str);

impl egui::DroppedFile for File {
    fn path(&self) -> &Path {
        Path::new(self.0)
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        unreachable!("UI forwards the path only")
    }
}

#[derive(Default)]
struct State {
    samples: Vec<(PathBuf, bool)>,
    intents: Intents,
    cover: Option<Pos2>,
    disabled: bool,
}

fn launcher(width: f32) -> Harness<'static, State> {
    let model = MockModel::empty();
    Harness::builder()
        .with_size(vec2(width, 200.))
        .with_context_setup(theme::install)
        .build_ui_state(
            move |ui, state: &mut State| {
                if let Some(pos) = state.cover {
                    egui::Window::new("Floating editor")
                        .fixed_pos(pos)
                        .show(ui.ctx(), |ui| {
                            ui.set_min_size(vec2(180., 120.));
                        });
                }
                if state.disabled {
                    ui.disable();
                }
                state.samples.extend(strip(
                    ui,
                    &model,
                    &mut state.intents,
                    None,
                    &mut false,
                    false,
                ));
            },
            State::default(),
        )
}

#[test]
fn os_drop_requires_one_wav_and_an_unobstructed_enabled_target() {
    let mut h = launcher(1280.);
    h.run_steps(2);
    let sampler = h.get_by_label("Sampler").rect().center();
    let drums = h.get_by_label("Drums").rect().center();
    let drop = |h: &mut Harness<'_, State>, pos, files: &[&'static str]| {
        h.input_mut().events.push(Event::PointerMoved(pos));
        for file in files {
            h.input_mut().dropped_files.push(Arc::new(File(file)));
        }
        h.step();
    };
    drop(&mut h, drums, &["hat.wav"]);
    drop(&mut h, sampler, &["hat.wav", "kick.wav"]);
    drop(&mut h, sampler, &["hat.wav.txt"]);
    h.state_mut().disabled = true;
    drop(&mut h, sampler, &["disabled.wav"]);
    h.state_mut().disabled = false;
    assert!(h.state().samples.is_empty());
    drop(&mut h, sampler, &["Samples/hat.WaV"]);
    h.state_mut().cover = Some(sampler - vec2(40., 20.));
    h.run_steps(3);
    drop(&mut h, sampler, &["covered.wav"]);
    assert_eq!(
        h.state().samples,
        [(PathBuf::from("Samples/hat.WaV"), false)]
    );
    assert!(h.state().intents.commands.is_empty());
}

#[test]
fn browser_hover_marks_target_then_primary_release_forwards_once() {
    let mut h = launcher(480.);
    h.run_steps(2);
    let pos = h.get_by_label("Sampler").rect().center();
    h.hover_at(pos);
    DragAndDrop::set_payload(
        &h.ctx,
        FileDragPayload {
            path: "kick.wav".into(),
        },
    );
    h.step();
    assert!(
        h.output()
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Drop"))
    );
    assert!(h.state().samples.is_empty());
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    h.run_steps(3);
    assert_eq!(h.state().samples, [(PathBuf::from("kick.wav"), true)]);
    assert!(h.state().intents.commands.is_empty());
    h.get_by_label("Sampler").click();
    h.run_steps(2);
    assert_eq!(h.state().intents.commands, [CommandId::Sampler]);
}
