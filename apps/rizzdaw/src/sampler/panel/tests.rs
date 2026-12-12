use super::Sampler;
use egui_kittest::{Harness, kittest::Queryable};

#[test]
fn halve_targets_selected_slice_not_cursor_and_stops_at_capacity() {
    let mut sampler = Sampler::default();
    sampler.patch.selected = 2;
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(960., 210.))
        .build_ui_state(|ui, s: &mut Sampler| s.ui(ui, 120., None), sampler);
    h.get_by_label("Halve slice").click();
    h.run();
    assert_eq!(&h.state().patch.edges[2..=4], &[24000, 30000, 36000]);
    assert_eq!(h.state().cursor, 30000);
    assert_eq!(h.state().patch.selected, 3);
    h.get_by_label("04/09 · 125.0 ms");
    h.state_mut().patch.divide(16);
    h.run();
    let before = h.state().save();
    h.get_by_label("Halve slice").click();
    h.run();
    assert_eq!(h.state().save(), before);
    assert_eq!(h.state().cursor, 30000);
}

#[test]
fn offline_clip_never_offers_the_previous_file_for_retry() {
    let mut sampler = Sampler {
        audio: None,
        ..Default::default()
    };
    sampler.patch.source = crate::sampler::Source::File {
        path: "previous.wav".into(),
        hash: "a".repeat(64),
        frames: 96000,
        rate: 48000,
    };
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(510., 250.))
        .build_ui_state(|ui, s: &mut Sampler| s.ui(ui, 120., None), sampler);
    h.get_by_label("Retry saved source");
    h.state_mut().clip_offline = true;
    h.state_mut().message = "Cannot open sample · missing.wav".into();
    h.run();
    h.get_by_label("Cannot open sample · missing.wav");
    assert!(h.query_by_label("Retry saved source").is_none());
    assert!(h.query_by_label("previous.wav").is_none());
}
