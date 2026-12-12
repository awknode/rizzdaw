use super::*;
use crate::{app_shell::Intents, model::MockModel, theme, views::arrange::ArrangeView};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use std::sync::Arc;

fn canvas(width: f32, height: f32, length: i64) -> Canvas {
    Canvas {
        wave: Rect::from_min_max(pos2(1., 0.), pos2(width - 1., height)),
        viewport: Rect::EVERYTHING,
        start: 0.,
        length,
        ppt: f64::from(width) / length as f64,
        color: theme::ACCENT_A,
        alpha: 1.,
    }
}

fn note(tick: u32, length: u32, key: u8) -> NoteMark {
    NoteMark {
        tick,
        length,
        key,
        velocity: 100,
    }
}

fn roll(notes: Vec<NoteMark>) -> Music {
    Music::Roll {
        notes,
        tone: "Keys".into(),
    }
}

// Inspect the actual batched egui shapes, excluding translucent guides,
// onset gleams and beat dividers from the event list.
fn marks(canvas: Canvas, music: Music, offset: f64, span: f64) -> Vec<Rect> {
    let bounds = canvas.wave.intersect(canvas.viewport);
    let mut shapes = vec![];
    paint(
        &mut shapes,
        &ClipPreview {
            music: Arc::new(music),
            offset,
            span,
        },
        canvas,
    );
    shapes
        .into_iter()
        .filter_map(|s| {
            let Shape::Rect(r) = s else {
                panic!("unbounded decoration")
            };
            assert!(
                r.rect.is_positive() && bounds.contains_rect(r.rect),
                "{r:?}"
            );
            (r.fill.a() == 255 && r.fill != BG).then_some(r.rect)
        })
        .collect()
}

#[test]
fn compact_steps_keep_four_rows_and_velocity_even_at_overview_width() {
    let mut steps = [[0; 16]; 4];
    steps[0] = [100; 16];
    steps[1][4] = 10;
    steps[2][8] = 127;
    steps[3][15] = 64;
    for height in [20., 40.] {
        let hits = marks(
            canvas(38., height, 3840),
            Music::Beat { steps, swing: 60 },
            0.,
            3840.,
        );
        assert_eq!(hits.len(), 19);
        assert!(hits[..16].windows(2).all(|p| p[0].right() < p[1].left()));
        assert!(hits.iter().all(|r| r.width() >= 1.));
        assert!(hits[15..].windows(2).all(|p| p[0].bottom() < p[1].top()));
        assert!(hits[16].height() < hits[17].height());
        assert!(hits[18].left() > 34.);
    }
}

#[test]
fn beat_trim_uses_native_duration_and_swung_onsets_without_looping() {
    let mut steps = [[0; 16]; 4];
    steps[0][0] = 127;
    steps[1][1] = 80;
    steps[2][4] = 80;
    let music = Music::Beat { steps, swing: 50 };
    // Printed at half the timeline duration: 120 ticks per step.
    let hits = marks(canvas(1920., 40., 3840), music.clone(), 150., 1920.);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].left(), 15.);
    assert_eq!(hits[1].left(), 165.);
    assert!(marks(canvas(299., 40., 299), music, 181., 1920.).is_empty());
}

#[test]
fn zoom_and_trim_preserve_roll_offsets_pitch_and_silence() {
    let phrase = roll(vec![
        note(0, 240, 60),
        note(240, 480, 60),
        note(960, 240, 62),
        note(1440, 12, 61),
    ]);
    for width in [120., 600.] {
        let notes = marks(canvas(width, 28., 960), phrase.clone(), 480., 3840.);
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].left(), 1.);
        assert!(notes[0].right() <= width / 4.);
        assert_eq!(notes[1].left(), width / 2.);
        assert!(notes[1].bottom() < notes[0].top());
    }
    assert!(marks(canvas(120., 28., 240), phrase, 720., 3840.).is_empty());
}

#[test]
fn compact_mono_stabs_survive_borders_and_dense_repeats_are_bounded() {
    let mut notes = vec![note(0, 1, 60); 4095];
    notes.push(note(3839, 1, 60));
    let hits = marks(canvas(38., 23., 3840), roll(notes), 0., 3840.);
    assert_eq!(hits.len(), 2);
    for r in hits {
        assert!(r.width() >= 2. && r.height() > 2.);
        assert!((r.center().y - 11.5).abs() < 0.01);
    }
}

#[test]
fn crop_to_viewport_does_not_rescale_or_pull_in_offscreen_notes() {
    let mut c = canvas(3840., 210., 3840);
    c.viewport = Rect::from_min_max(pos2(900., 90.), pos2(1200., 110.));
    let phrase = roll(vec![
        note(0, 1, 64),
        note(480, 480, 64),
        note(1080, 360, 64),
    ]);
    let notes = marks(c, phrase, 0., 3840.);
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].left(), 900.);
    assert_eq!(notes[1].x_range(), 1080. ..=1200.);
}

#[test]
fn quiet_marks_contrast_against_all_track_beds() {
    for color in theme::TRACK_COLORS {
        let mut c = canvas(100., 40., 3840);
        c.color = color;
        let mut shapes = vec![];
        let plot = Plot {
            shapes: &mut shapes,
            canvas: c,
            bounds: Rect::EVERYTHING,
            offset: 0.,
            end: 3840.,
        };
        let bed = lerp_color(BG, color, 0.16);
        let selected = lerp_color(bed, Color32::WHITE, 0.09);
        assert!(theme::contrast_ratio(plot.ink(1), selected) >= 3.);
    }
}

#[test]
fn native_preview_keeps_clip_accessibility_and_click_target_and_switches_gpu_path() {
    #[derive(Default)]
    struct Host {
        view: ArrangeView,
        followed: bool,
        demo: bool,
        missing: bool,
    }
    let mut model = MockModel::demo(1);
    let clips = &mut model.doc_mut().tracks[0].clips;
    clips.truncate(1);
    let id = clips[0].id;
    let media = clips[0].media;
    let mut host = Host::default();
    Arc::make_mut(&mut host.view.previews).insert(
        id,
        ClipPreview {
            music: Arc::new(roll(vec![note(0, 240, 64)])),
            offset: 0.,
            span: 3840.,
        },
    );
    let mut h = Harness::builder()
        .with_size(vec2(1250., 280.))
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, host: &mut Host| {
                model.doc_mut().tracks[0].clips[0].media = media.filter(|_| !host.missing);
                host.view.show_workspace(
                    ui,
                    ui.max_rect(),
                    &model,
                    &mut Intents::default(),
                    !host.demo,
                );
                host.followed |= host.view.clicked_clip == Some(id);
            },
            host,
        );
    h.run_steps(3);
    let node = h.get_by_label("clip Drums 1");
    let desc = node.accesskit_node().description().unwrap();
    assert!(desc.contains("MIDI piano roll · Keys · 1 note"));
    let gpu = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .any(|s| matches!(s.shape, Shape::Callback(_)))
    };
    assert!(!gpu(h.output()));
    node.hover();
    h.run_steps(60);
    assert!(
        h.output().shapes.iter().any(
            |s| matches!(&s.shape, Shape::Text(t) if t.galley.text().contains("Drag to move"))
        )
    );
    h.get_by_label("clip Drums 1").click();
    h.run_steps(3);
    assert!(h.state().followed);
    h.state_mut().view.waveform_only = true;
    h.run_steps(2);
    assert!(gpu(h.output()));
    h.state_mut().view.waveform_only = false;
    h.state_mut().demo = true;
    h.run_steps(2);
    assert!(gpu(h.output()));
    h.state_mut().demo = false;
    h.state_mut().missing = true;
    h.run_steps(2);
    assert!(!gpu(h.output()));
    assert!(
        h.get_by_label("clip Drums 1")
            .accesskit_node()
            .description()
            .is_none()
    );
}
