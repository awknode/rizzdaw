use super::*;
use crate::{AppOptions, AppPaths};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use rizz_ui::model::ModelAction;
use std::sync::Arc;

#[test]
fn record_midi_with_song_retries_at_cursor_and_keeps_the_existing_roll() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut session = Session::new(&AppOptions {
        paths: Some(AppPaths::under(dir.path())),
        null_audio: true,
        ..Default::default()
    })
    .unwrap();
    let mut studio = Studio::default();
    session.tick().unwrap();
    studio.poll(&mut session);
    studio.switch(Some(Tab::Midi));
    let mut draft = studio.midi.save();
    draft["notes"] = serde_json::json!([{"key":34,"velocity":111,"start":0,"duration":240}]);
    studio.midi.restore(&draft).unwrap();
    studio.sync(&mut session);
    let saved = session.studio_data().cloned();
    session.audio.transport(TransportCmd::Seek(Ticks(4800)));
    let before = session.document().clone();
    let obstacle = session.paths.local.join("Prints");
    std::fs::create_dir_all(&session.paths.local).unwrap();
    std::fs::write(&obstacle, b"blocked").unwrap();
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(1150., 420.))
        .build_ui_state(
            |ui, (studio, session): &mut (Studio, Session)| {
                session.tick().unwrap();
                studio.poll(session);
                studio.ui(ui, session);
            },
            (studio, session),
        );
    let deadline = Instant::now() + Duration::from_secs(15);
    while cursor(&h.state().1) != 4800 {
        assert!(Instant::now() < deadline);
        h.run_steps(2);
    }
    assert!(h.get_by_label("Record MIDI").accesskit_node().is_disabled());
    h.get_by_label("Keys A–K").click();
    h.run_steps(3);
    h.get_by_label("Record MIDI").click();
    h.run_steps(3);
    assert!(h.state().0.exclusive());
    while !h.state().1.engine().playing {
        assert!(Instant::now() < deadline);
        h.run_steps(2);
    }
    h.key_press(egui::Key::A);
    h.run_steps(3);
    h.get_by_label("Stop & add MIDI").click();
    h.run_steps(3);
    while h.state().0.pending_pattern.is_some() || h.state().1.engine().playing {
        assert!(Instant::now() < deadline);
        h.run_steps(2);
    }
    assert!(Arc::ptr_eq(h.state().1.document(), &before));
    assert!(
        h.state().0.status.contains("unchanged"),
        "{}",
        h.state().0.status
    );
    std::fs::remove_file(obstacle).unwrap();
    h.get_by_label("Retry MIDI import").click();
    h.run_steps(3);
    while h.state().0.pending_pattern.is_some() {
        assert!(Instant::now() < deadline);
        h.run_steps(2);
    }
    let (studio, s) = h.state_mut();
    assert!(!studio.exclusive(), "{}", studio.status);
    assert_eq!(studio.midi.save(), draft);
    assert_eq!(s.studio_data(), saved.as_ref());
    assert_eq!(s.document().tracks().len(), before.tracks().len() + 1);
    let clip = pattern::selected(s).unwrap();
    assert_eq!(clip.start(), Ticks(4800));
    assert_eq!(clip.length(), Ticks(3840));
    studio.follow_clip(s);
    assert!(studio.can_update(s));
    let notes = studio.midi.notes();
    assert_eq!(notes.len(), 1);
    assert_ne!(notes[0].2, 34);
    assert_eq!(notes[0].3, 100);
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(s.document(), &before));
}
