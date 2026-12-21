use super::*;
use egui::{Context, Event, Id, Pos2, RawInput};
use rizzdaw_cli::Staging;
use std::{sync::Arc, time::Duration};

#[derive(Debug)]
struct Wav(PathBuf);

impl egui::DroppedFile for Wav {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        unreachable!("decode belongs to the sampler worker")
    }
}

fn frame(ctx: &Context, app: &mut RizzApp, mut input: RawInput) {
    input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 720.)));
    ctx.run_ui(input, |ui| app.ui(ui)).textures_delta.clear();
}

fn drop_file(pos: Pos2, path: &Path) -> RawInput {
    RawInput {
        events: vec![Event::PointerMoved(pos)],
        dropped_files: vec![Arc::new(Wav(path.to_owned()))],
        ..Default::default()
    }
}

fn exercise(floating: bool) {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let ctx = Context::default();
    let mut app = RizzApp::null_audio(&ctx, dir.path()).unwrap();
    app.shell.layout.studio_floating = floating;
    app.shell.layout.dock_open = false;
    app.studio.switch(Some(Tab::Sampler));
    let path = dir.path().join("pulse.WAV");
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..4096 {
        writer.write_sample((i % 64 * 256) as i16).unwrap();
    }
    writer.finalize().unwrap();
    for _ in 0..6 {
        frame(&ctx, &mut app, RawInput::default());
    }
    let pos = if floating {
        ctx.memory(|m| m.area_rect(Id::unique("studio-window")))
            .unwrap()
            .lerp_inside(vec2(0.25, 0.48))
    } else {
        egui::pos2(640., 560.)
    };
    let tracks = app.session.document().tracks().len();
    if floating {
        assert!(app.shell.last_central_rect.contains(pos));
        frame(&ctx, &mut app, drop_file(pos, &path));
    } else {
        DragAndDrop::set_payload(
            &ctx,
            FileDragPayload {
                path: path.display().to_string(),
            },
        );
        frame(
            &ctx,
            &mut app,
            RawInput {
                events: vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
    }
    for _ in 0..100 {
        frame(&ctx, &mut app, RawInput::default());
        if app.session.studio_data().is_some() && !app.session.busy() {
            // Sampler::ui can install the WAV after RizzApp has drained the
            // browser receipts for this frame. Exercise the next drain for
            // both origins before checking that only Files updated Recent.
            frame(&ctx, &mut app, RawInput::default());
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let patch = &app.session.studio_data().expect("decoded sampler draft")["sampler"];
    if floating {
        assert!(app.session.settings.sound_recent.is_empty());
    } else {
        assert_eq!(
            app.session.settings.sound_recent.as_slice(),
            [path.to_str().unwrap()]
        );
    }
    assert_eq!(patch["source"]["File"]["path"], serde_json::json!(path));
    assert_eq!(app.session.document().tracks().len(), tracks);
    assert!(app.session.document().media().is_empty());
    assert!(!app.studio.dialog_open());

    // With a real source installed, every accepted drop must ask to replace it.
    if !floating {
        app.shell.show_shortcuts = true;
        frame(&ctx, &mut app, drop_file(pos, &path));
        assert!(!app.studio.dialog_open());
        app.shell.show_shortcuts = false;
        for _ in 0..3 {
            frame(&ctx, &mut app, RawInput::default());
        }
    }
    let mut multiple = drop_file(pos, &path);
    multiple.dropped_files.push(Arc::new(Wav(path.clone())));
    frame(&ctx, &mut app, multiple);
    assert!(!app.studio.dialog_open());
    frame(&ctx, &mut app, drop_file(pos, Path::new("wrong.mp3")));
    assert!(!app.studio.dialog_open());
    frame(&ctx, &mut app, drop_file(pos, &path));
    assert!(app.studio.dialog_open());
    assert_eq!(app.session.document().tracks().len(), tracks);
}

#[test]
fn floating_os_drop_over_arrangement() {
    exercise(true);
}

#[test]
fn docked_files_drag_and_replace_guard() {
    exercise(false);
}
