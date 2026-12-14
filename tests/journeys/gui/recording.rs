//! Q7 recording acceptance: an explicit overdub at bar 5 lands at frame 384,000.
use super::*;
use egui::{Event, PointerButton};
use rizz_ui::views::arrange::GridStep;

fn right_click(h: &mut App, pos: Pos2) {
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.event(Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(1);
    }
    h.run_steps(6);
}

#[test]
fn q7_overdub_here_at_bar_five_lands_on_frame_384000() {
    let case = Case::new("GUI-Q7");
    let take = Take::arrange(&case.dir);
    save(&case.song(), &take.doc, &take.ext);
    let mut h = launch(&case.dir, Some(case.song()));
    {
        let arrange = &mut h.state_mut().as_mut().unwrap().shell.arrange;
        arrange.set_view(0.05, 0.);
        arrange.grid = GridStep::Bar;
    }
    h.run_steps(2);
    let before = session(&h).document().clone();
    let undo = session(&h).undo_len();
    let track = before.tracks()[0].id();
    assert_eq!(session(&h).doc().tempo_bpm, 120.0);
    assert_eq!(session(&h).engine().sample_rate, 48_000);
    // Bar 5 starts at tick 15360. At 120 BPM / 48 kHz that is 384,000 frames.
    let pos = lane(&h, 0, 15_360);
    right_click(&mut h, pos);
    h.get_by_label("Bar 5 · Beat 1");
    h.get_by_label("Overdub here").click();
    h.run_steps(4);
    let take = h
        .state()
        .as_ref()
        .unwrap()
        .shell
        .arrange
        .take
        .clone()
        .expect("armed take view");
    assert_eq!(take.phase, "Ready");
    assert_eq!(take.target.track, Some(track));
    assert_eq!(take.target.at, 15_360);
    until(&mut h, "overdub seek", |s| {
        s.engine().position_samples == 384_000
    });
    h.get_by_label("OVERDUB");
    assert!(Arc::ptr_eq(&before, session(&h).document()));
    assert_eq!(session(&h).undo_len(), undo);

    punch::record(&mut h, Some(take.target), 0, false);
    let after = session(&h).document();
    assert_eq!(after.tracks().len(), before.tracks().len());
    let lane = &after.tracks()[0];
    assert_eq!(lane.id(), track);
    let original = before.tracks()[0].clips();
    assert_eq!(lane.clips().len(), original.len() + 1);
    let overdub = lane
        .clips()
        .iter()
        .find(|clip| !original.iter().any(|old| old.id() == clip.id()))
        .unwrap();
    assert_eq!(overdub.start().get() * 25, 384_000);
    assert_eq!(overdub.source_offset().get(), 0);
    let media = &after.media()[&overdub.media()];
    let wav = hound::WavReader::open(media.path_absolute()).unwrap();
    assert_eq!(wav.spec().sample_rate, 48_000);
    assert_eq!(wav.duration(), 96_000);
    assert_eq!(session(&h).undo_len(), undo + 1);
}
