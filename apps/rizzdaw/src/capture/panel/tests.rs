use super::*;
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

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
            "Last full pass imports · Backing does not restart or sync",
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
fn narrow_multi_pass_keeps_backing_warning_above_settings() {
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
        matches!(&item.shape, egui::Shape::Text(text) if text.galley.text()=="Last full pass imports · Backing does not restart or sync"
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
