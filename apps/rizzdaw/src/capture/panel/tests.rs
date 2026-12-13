use super::*;
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

#[test]
fn loop_range_opts_into_repetition_without_overwriting_the_saved_bar_count() {
    let mut recorder = Recorder::default();
    recorder.devices = Some(Vec::new());
    recorder.prefs = Default::default();
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(vec2(1260., 330.))
        .build_ui_state(
            |ui, (r, range): &mut (Recorder, Option<(i64, i64)>)| {
                r.punch_options(ui, *range);
                let at = r.punch_start(*range).unwrap_or(0);
                r.ui(ui, Path::new("."), 120., at);
            },
            (recorder, None),
        );
    h.run_steps(3);
    assert!(
        h.get_by_label("Punch loop range")
            .accesskit_node()
            .is_disabled()
    );
    h.state_mut().1 = Some((480, 2180));
    h.run_steps(3);
    h.get_by_label("Punch loop range").click();
    h.run_steps(3);
    h.get_by_label("Start  ·  Bar 1 · Beat 1 + 480/960");
    h.get_by_label("Out  ·  Bar 1 · Beat 3 + 260/960");
    assert_eq!(h.state().0.max_passes(), 8);
    h.state_mut().0.prefs.extra_passes = 7;
    h.state_mut().1 = Some((0, 200000));
    h.run_steps(3);
    assert_eq!(h.state().0.prefs.extra_passes, 1);
    h.state_mut().1 = None;
    h.run_steps(3);
    h.get_by_label("Manual stop");
    assert_eq!(h.state().0.prefs.punch, None);
    assert_eq!(h.state().0.prefs.extra_passes, 0);
}

#[test]
fn wide_drawer_paints_settings_and_history_above_footer() {
    for size in [vec2(1260., 220.), vec2(1420., 280.), vec2(1900., 480.)] {
        let mut recorder = Recorder::default();
        recorder.simulate_passes(Path::new("Take.wav"));
        recorder.take_finished().unwrap().unwrap();
        let mut h = Harness::builder()
            .with_context_setup(rizz_ui::theme::install)
            .with_size(size)
            .build_ui_state(
                |ui, r: &mut Recorder| r.ui(ui, Path::new("."), 120., 5280),
                recorder,
            );
        h.run_steps(3);
        let footer = h.get_by_label("Takes folder").rect();
        assert!(footer.bottom() <= size.y, "{footer:?}");
        for label in [
            "Record",
            "Start  ·  Bar 2 · Beat 2 + 480/960",
            "2 passes · one WAV per pass",
            "Save input preferences",
            "During take",
            "Check timing",
            "Add as new track",
            "00:02.000",
            "Bar 1 · Beat 1  ·  Mono  ·  48000 Hz",
            "Saved",
            "Use headphones to avoid feedback and click bleed.",
        ] {
            assert!(
                h.output().shapes.iter().any(|item| {
                    matches!(&item.shape, egui::Shape::Text(text) if text.galley.text()==label
                    && item.clip_rect.contains_rect(text.visual_bounding_rect())
                    && text.visual_bounding_rect().bottom() < footer.top())
                }),
                "{size:?} hidden: {label}"
            );
        }
        h.get_by_label("2 bars").click();
        h.run_steps(3);
        assert_eq!(h.state().prefs.click.count_bars, 2);
    }
}

#[test]
fn narrow_multi_pass_keeps_pass_summary_above_settings() {
    let mut recorder = Recorder::default();
    recorder.simulate_passes(Path::new("Take.wav"));
    recorder.take_finished().unwrap().unwrap();
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(vec2(540., 320.))
        .build_ui_state(
            |ui, r: &mut Recorder| r.ui(ui, Path::new("."), 120., 5280),
            recorder,
        );
    h.run_steps(3);
    let input = h.get_by_label("Save input preferences").rect();
    assert!(h.output().shapes.iter().any(|item| {
        matches!(&item.shape, egui::Shape::Text(text) if text.galley.text()=="2 passes · one WAV per pass"
            && !text.galley.elided && item.clip_rect.contains_rect(text.visual_bounding_rect())
            && text.visual_bounding_rect().bottom() < input.top())
    }));
}

#[test]
fn missing_saved_input_blocks_record_until_reselected_or_refreshed() {
    let mut recorder = Recorder::default();
    recorder.devices = Some(Vec::new());
    recorder.prefs.device = Some("mic".into());
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(vec2(1260., 220.))
        .build_ui_state(
            |ui, r: &mut Recorder| r.ui(ui, Path::new("."), 120., 0),
            recorder,
        );
    h.run_steps(3);
    h.get_by_label("CHECK INPUT");
    assert!(h.get_by_label("Record").accesskit_node().is_disabled());
    h.state_mut().devices = Some(vec![("mic".into(), "Mic".into())]);
    h.run_steps(3);
    h.get_by_label("READY");
    assert!(!h.get_by_label("Record").accesskit_node().is_disabled());
}

#[test]
fn remaining_wav_time_and_input_loss_do_not_block_record_controls() {
    let mut r = Recorder::default();
    r.devices = Some(Vec::new());
    r.worker = Some(std::thread::spawn(|| Err(String::new())));
    r.live.rate.store(48000, Relaxed);
    r.live.riff_limit.store(536870895, Relaxed);
    r.live.frames.store(536870895 - 48000 * 3661, Relaxed);
    assert!(r.live.begin_take());
    assert!(r.live.loss(24000, false));
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(vec2(1260., 260.))
        .build_ui_state(|ui, r: &mut Recorder| r.ui(ui, Path::new("."), 120., 0), r);
    h.run_steps(3);
    h.get_by_label("WAV remaining 01:01:01 · continues automatically");
    h.get_by_label("Input loss at take frame 24000 · missing audio replaced by silence");
    h.get_by_label("Stop").click();
    h.run_steps(3);
    assert!(h.state().live.stop.load(Relaxed));
}

#[test]
fn count_in_can_be_cancelled_before_first_frame() {
    let mut r = Recorder::default();
    r.devices = Some(Vec::new());
    r.worker = Some(std::thread::spawn(|| Err(String::new())));
    r.live.beats_left.store(4, Relaxed);
    r.live.mute_output("Output unavailable".into());
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(vec2(1260., 190.))
        .build_ui_state(|ui, r: &mut Recorder| r.ui(ui, Path::new("."), 120., 0), r);
    h.run_steps(3);
    h.get_by_label("4 beats");
    h.get_by_label("VISUAL ONLY");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    h.get_by_label("FINALIZING");
    assert!(!h.state().live.begin_take());
}
