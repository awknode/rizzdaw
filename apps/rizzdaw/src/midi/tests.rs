use super::*;
use egui::{Event, PointerButton, Pos2, RawInput, Rect, pos2};

fn note(key: u8) -> Note {
    Note {
        start: 960,
        duration: 480,
        key,
        velocity: 100,
    }
}

#[test]
fn absolute_timing_attack_release_pitch_and_polyphony() {
    let mut studio = MidiStudio::default();
    studio.pattern.notes.push(note(69));
    let a = studio.render(120., 48000).unwrap();
    assert_eq!(a.len(), 192000);
    assert!(a[..=24000].iter().all(|s| *s == [0.; 2]));
    assert!(a[24001][0] > 0. && a[24001][0] < 0.001);
    let peak = |slice: &[[f32; 2]]| slice.iter().map(|s| s[0].abs()).fold(0., f32::max);
    assert!(peak(&a[24000..24100]) < 0.06);
    assert!(peak(&a[25000..26000]) > 0.1);
    let crossings = a[25000..29801]
        .windows(2)
        .filter(|w| w[0][0] < 0. && w[1][0] >= 0.)
        .count();
    assert_eq!(crossings, 44);
    assert!(peak(&a[36000..37000]) > 0.08);
    assert!(peak(&a[40000..40800]) < 0.005);
    assert!(a[40800..].iter().all(|s| *s == [0.; 2]));
    studio.pattern.notes[0].key = 60;
    let b = studio.render(120., 48000).unwrap();
    studio.pattern.notes.push(note(69));
    let chord = studio.render(120., 48000).unwrap();
    assert_eq!(chord, studio.render(120., 48000).unwrap());
    for ((x, y), z) in a.iter().zip(b).zip(chord) {
        assert_eq!(z, [x[0] + y[0]; 2]);
    }
    assert_eq!(studio.render(123., 44100).unwrap().len(), 172098);
    assert!(studio.render(f64::NAN, 48000).is_err());
    assert!(studio.render(120., 0).is_err());
    let soft = studio.audition(60, 30, 48000);
    let loud = studio.audition(60, 120, 48000);
    assert_eq!(peak(&loud), 4. * peak(&soft));
    assert_eq!(loud.last(), Some(&[0.; 2]));
}

#[test]
fn restore_is_validated_transactionally_and_edits_are_bounded() {
    let mut studio = MidiStudio::default();
    let p = &mut studio.pattern;
    p.scale = Scale::Minor;
    p.notes = vec![
        Note {
            start: 125,
            ..note(64)
        },
        Note {
            start: 7660,
            duration: 20,
            ..note(67)
        },
    ];
    p.quantize();
    p.conform();
    p.transpose(12).unwrap();
    assert!(p.transpose(60).is_err());
    assert_eq!(studio.notes(), [(240, 480, 75, 100), (7440, 20, 79, 100)]);
    let saved = studio.save();
    let mut loaded = MidiStudio::default();
    loaded.restore(&saved).unwrap();
    let rev = loaded.revision();
    for (field, value) in [
        ("duration", 0),
        ("start", u32::MAX),
        ("velocity", 128),
        ("key", 128),
    ] {
        let mut bad = saved.clone();
        bad["notes"][0][field] = value.into();
        assert!(loaded.restore(&bad).is_err());
    }
    assert_eq!(loaded.revision(), rev);
    assert_eq!(loaded.save(), saved);
}

pub(super) fn frame(ctx: &egui::Context, studio: &mut MidiStudio, events: Vec<Event>) {
    let screen = Rect::from_min_max(Pos2::ZERO, pos2(920., 460.));
    let raw = RawInput {
        screen_rect: Some(screen),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(raw, |ui| {
        studio.ui(ui, 120., Some(0));
        assert!(
            screen.contains_rect(ui.min_rect()),
            "overflow {:?}",
            ui.min_rect()
        );
    });
    output.textures_delta.clear();
}

#[test]
fn preview_and_audition_are_non_destructive_then_one_undo_restores_everything() {
    use egui_kittest::{Harness, kittest::Queryable};
    let mut studio = MidiStudio::default();
    studio.pattern.notes.push(note(69));
    let before = studio.save();
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(920., 460.))
        .build_ui_state(|ui, s: &mut MidiStudio| s.ui(ui, 120., None), studio);
    for label in ["Generate", "02\nG", "Am", "Cancel"] {
        h.get_by_label(label).click();
        h.run();
        assert_eq!(h.state().save(), before);
        assert_eq!(h.state().revision(), 0);
    }
    assert_eq!(
        h.state_mut().take_triggers(),
        [(67, 92), (71, 78), (74, 84), (69, 92), (72, 78), (76, 84)]
    );
    for label in ["Generate", "Arpeggio", "Minor", "Drift", "Replace 1 note"] {
        h.get_by_label(label).click();
        h.run();
    }
    let spec = serde_json::json!({"style":"arp", "scale":"minor", "bars":2, "progression":[6,4]});
    let expected = rizz_engine::compose::generate(&spec).unwrap();
    assert_eq!(h.state().save(), expected);
    assert_eq!(h.state().revision(), 1);
    h.get_by_label("Undo").click();
    h.run();
    assert_eq!(h.state().save(), before);
    h.get_by_label("Redo").click();
    h.run();
    assert_eq!(h.state().save(), expected);
}

#[test]
fn full_length_generator_fits_and_all_styles_restore_and_render() {
    let ctx = egui::Context::default();
    rizz_ui::theme::install(&ctx);
    for style in ["chords", "bass", "arp"] {
        let spec = serde_json::json!({"style":style,"bars":16,"scale":"minor","tone":"Prism",
            "root":61,"swing":60,"progression":[2,7]});
        let value = rizz_engine::compose::generate(&spec).unwrap();
        let mut studio = MidiStudio::default();
        studio.restore(&value).unwrap();
        assert_eq!(studio.save(), value);
        assert!(
            studio
                .pattern
                .notes
                .iter()
                .all(|n| studio.pattern.in_scale(n.key))
        );
        let audio = studio.render(120., 12000).unwrap();
        assert!(
            audio
                .chunks(24000)
                .all(|bar| bar.iter().any(|s| s[0].abs() > 0.05))
        );
        let mut g = generate::Generator::new(&studio.pattern);
        g.style = style;
        g.degrees.fill(2);
        studio.generator = Some(g);
        frame(&ctx, &mut studio, vec![]);
        assert_eq!(studio.save(), value);
    }
}

#[test]
fn computer_chord_triggers_once_and_releases() {
    let ctx = egui::Context::default();
    let mut studio = MidiStudio::default();
    studio.input.keyboard = true;
    let chord = |pressed| {
        [egui::Key::A, egui::Key::D, egui::Key::G]
            .into_iter()
            .map(|key| Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
            .collect()
    };
    frame(&ctx, &mut studio, chord(true));
    assert_eq!(studio.take_triggers(), [(60, 100), (64, 100), (67, 100)]);
    frame(&ctx, &mut studio, vec![]);
    frame(&ctx, &mut studio, chord(false));
    assert!(studio.take_triggers().is_empty());
    frame(&ctx, &mut studio, chord(true));
    assert_eq!(studio.take_triggers().len(), 3);
}

#[test]
fn native_920_panel_draw_move_resize_velocity_and_erase() {
    let ctx = egui::Context::default();
    rizz_ui::theme::install(&ctx);
    let mut studio = MidiStudio::default();
    frame(&ctx, &mut studio, vec![]);
    let gesture = |studio: &mut MidiStudio, from, to, button| {
        let event = |pos, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Default::default(),
        };
        frame(
            &ctx,
            studio,
            vec![Event::PointerMoved(from), event(from, true)],
        );
        frame(&ctx, studio, vec![Event::PointerMoved(to)]);
        frame(&ctx, studio, vec![event(to, false)]);
    };
    gesture(
        &mut studio,
        pos2(65., 200.),
        pos2(98., 200.),
        PointerButton::Primary,
    );
    assert_eq!(studio.notes().len(), 1);
    let old = studio.notes()[0];
    assert_eq!((old.0, old.1), (0, 480));
    gesture(
        &mut studio,
        pos2(65., 200.),
        pos2(173., 215.),
        PointerButton::Primary,
    );
    assert_eq!(studio.notes()[0], (960, 480, old.2 - 1, 100));
    gesture(
        &mut studio,
        pos2(214., 215.),
        pos2(270., 215.),
        PointerButton::Primary,
    );
    assert_eq!(studio.notes()[0].1, 960);
    gesture(
        &mut studio,
        pos2(162., 403.),
        pos2(162., 415.),
        PointerButton::Primary,
    );
    assert!(studio.notes()[0].3 < 60);
    gesture(
        &mut studio,
        pos2(176., 215.),
        pos2(176., 215.),
        PointerButton::Secondary,
    );
    assert!(studio.notes().is_empty());
    assert_eq!(studio.undo.len(), 5);
    studio.history(false);
    assert_eq!(studio.notes().len(), 1);
}
