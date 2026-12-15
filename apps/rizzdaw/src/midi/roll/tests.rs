use super::*;
use egui::{Event, Modifiers, PointerButton};
use egui_kittest::{Harness, kittest::Queryable};

fn harness() -> Harness<'static, MidiStudio> {
    Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(vec2(960., 460.))
        .build_ui_state(
            |ui, s: &mut MidiStudio| s.ui(ui, 120., None),
            MidiStudio::default(),
        )
}

fn click(h: &mut Harness<'_, MidiStudio>, pos: Pos2, button: PointerButton, modifiers: Modifiers) {
    h.event(Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event_modifiers(
            Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            },
            modifiers,
        );
    }
    h.run();
}

#[test]
fn note_menu_triggers_only_the_chosen_action_and_each_edit_undoes_once() {
    let mut h = harness();
    let pos = pos2(180., 210.);
    click(&mut h, pos, PointerButton::Primary, Modifiers::NONE);
    let original = h.state().pattern.notes[0];
    h.state_mut().take_triggers();
    let rev = h.state().revision();
    click(&mut h, pos, PointerButton::Secondary, Modifiers::NONE);
    assert_eq!(h.state().revision(), rev);
    assert!(h.state_mut().take_triggers().is_empty());
    h.get_by_label("Duplicate note").click();
    h.run();
    assert_eq!(
        h.state().pattern.notes,
        [
            original,
            Note {
                start: original.start + 240,
                ..original
            }
        ]
    );
    click(&mut h, pos, PointerButton::Secondary, Modifiers::NONE);
    h.get_by_label("Soft · 48").click();
    h.run();
    assert_eq!(h.state().pattern.notes[0].velocity, 48);
    assert_eq!(h.state().pattern.notes[1].velocity, 100);
    click(&mut h, pos, PointerButton::Secondary, Modifiers::NONE);
    h.get_by_label("Delete note").click();
    h.run();
    assert_eq!(h.state().pattern.notes.len(), 1);
    assert_eq!(h.state().undo.len(), 4);
    for _ in 0..3 {
        h.get_by_label("Undo").click();
        h.run();
    }
    assert_eq!(h.state().pattern.notes, [original]);
}

#[test]
fn dismiss_does_not_draw_and_alt_click_erases_only_on_notes() {
    let mut h = harness();
    let pos = pos2(180., 210.);
    let blank = pos2(560., 210.);
    click(&mut h, pos, PointerButton::Primary, Modifiers::NONE);
    click(&mut h, pos, PointerButton::Secondary, Modifiers::NONE);
    h.get_by_label("Delete note");
    click(&mut h, blank, PointerButton::Primary, Modifiers::NONE);
    click(&mut h, blank, PointerButton::Primary, Modifiers::ALT);
    assert_eq!(h.state().undo.len(), 1);
    click(&mut h, pos, PointerButton::Primary, Modifiers::ALT);
    assert!(h.state().notes().is_empty());
    assert_eq!(h.state().undo.len(), 2);
}

#[test]
fn stale_target_and_overdub_cannot_apply_note_commands() {
    let mut h = harness();
    let pos = pos2(180., 210.);
    click(&mut h, pos, PointerButton::Primary, Modifiers::NONE);
    click(&mut h, pos, PointerButton::Secondary, Modifiers::NONE);
    h.get_by_label("Delete note");
    h.state_mut().history(false);
    h.run();
    assert!(h.query_by_label("Delete note").is_none());
    h.state_mut().history(true);
    let saved = h.state().notes();
    h.get_by_label("Overdub").click();
    h.run_steps(3);
    assert!(h.state().recording());
    h.state_mut().view.lock = true;
    click(
        &mut h,
        pos2(280., 210.),
        PointerButton::Primary,
        Modifiers::NONE,
    );
    click(&mut h, pos, PointerButton::Secondary, Modifiers::NONE);
    click(&mut h, pos, PointerButton::Primary, Modifiers::ALT);
    assert!(h.query_by_label("Delete note").is_none());
    assert_eq!(h.state().notes(), saved);
}
