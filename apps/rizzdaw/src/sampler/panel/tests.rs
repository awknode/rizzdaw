use super::Sampler;
use egui_kittest::{Harness, kittest::Queryable};

#[test]
fn sampler_keyboard_maps_all_octaves_and_persists_layer_edits() {
    let size = egui::vec2(960., 210.);
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(size)
        .build_ui_state(
            |ui, s: &mut Sampler| s.ui(ui, 120., None),
            Sampler::default(),
        );
    h.get_by_label("Keys + layers").click();
    h.run();
    assert!(h.get_by_label("B4\n71").rect().bottom() <= size.y);
    h.get_by_label("Chromatic").click();
    h.run();
    h.get_by_label("Oct −").click();
    h.run();
    h.get_by_label("C3\n48").click();
    h.run();
    assert_eq!(h.state_mut().take_triggers(), [(48, 110)]);
    assert_eq!(h.state().audition(48, 110, 48000).len(), 24000);
    h.get_by_label("Duplicate").click();
    h.run();
    h.get_by_label("Ping-pong").click();
    h.run();
    let saved = h.state().save();
    assert_eq!(saved["layers"][1]["zone"]["bounce"], true);
    let mut recalled = Sampler::default();
    recalled.restore(&saved).unwrap();
    assert_eq!(recalled.save(), saved);
    h.get_by_label("Remove layer").click();
    h.run();
    assert_eq!(h.state().save(), saved["layers"][0]);
}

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
