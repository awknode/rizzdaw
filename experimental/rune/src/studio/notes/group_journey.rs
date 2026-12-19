use super::tests::{cell_key, key, studio_runtime};
use super::{Controller, Studio, current, selected_note_index};
use rune::{Mods, PhysicalInput, Runtime};
use std::sync::Arc;

fn selected_pair() -> anyhow::Result<Runtime<Studio>> {
    let mut rt = studio_runtime()?;
    rt.frame(0.);
    let before = rt.state.song.doc().clone();
    rt.click(&cell_key(&rt.state, 64, 240));
    rt.frame(0.016);
    rt.physical_input(PhysicalInput::Modifiers(Mods {
        shift: true,
        ..Default::default()
    }));
    rt.frame(0.016);
    rt.click(&cell_key(&rt.state, 66, 720));
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    rt.frame(0.016);
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    assert_pair_selected(&rt.state);
    Ok(rt)
}

// The two attacks open Lantern call. Check membership against the live clip,
// so a selection still pointing at a previous snapshot cannot pass.
fn assert_pair_selected(s: &Studio) {
    let primary = selected_note_index(s, current(s).unwrap());
    assert_eq!(s.notes.batch.count(), 2);
    assert!((0..2).all(|i| s.notes.batch.contains(primary, i)));
}

fn published(s: &Studio) -> Vec<(u8, i64, i64, u8)> {
    Controller::midi_grid(current(s).unwrap())
        .expect("MIDI clip")
        .notes
        .iter()
        .map(|n| (n.key, n.start, n.duration, n.velocity))
        .collect()
}

#[test]
fn change_grid_then_soft_and_full_snap_keep_only_selected_attacks() -> anyhow::Result<()> {
    let mut rt = selected_pair()?;
    let original = published(&rt.state);
    rt.click("notes-grid-320");
    rt.frame(0.016);
    assert_eq!(published(&rt.state), original, "changing grid moved notes");
    assert_pair_selected(&rt.state);
    let unsnapped = rt.state.song.doc().clone();
    rt.click("notes-snap-50");
    rt.frame(0.016);
    let notes = published(&rt.state);
    assert_eq!(notes[..2], [(64, 280, 360, 87), (66, 680, 194, 96)]);
    assert_eq!(notes[2..], original[2..]);
    assert_pair_selected(&rt.state);
    let half = rt.state.song.doc().clone();
    rt.update(|_, tx| tx.focus("notes-toolbar", true));
    rt.frame(0.016);
    key(&mut rt, rune::Key::Right);
    assert_eq!(
        rt.state.notes.toolbar_cursor.as_deref(),
        Some("notes-snap-100")
    );
    key(&mut rt, rune::Key::Enter);
    let notes = published(&rt.state);
    assert_eq!(notes[..2], [(64, 320, 360, 87), (66, 640, 194, 96)]);
    assert_eq!(notes[2..], original[2..]);
    assert_pair_selected(&rt.state);
    assert!(rt.state.song.ctl.undo()?);
    assert!(Arc::ptr_eq(&half, rt.state.song.doc()));
    assert!(rt.state.song.ctl.undo()?);
    assert!(Arc::ptr_eq(&unsnapped, rt.state.song.doc()));
    Ok(())
}

#[test]
fn note_group_toolbar_edits_keep_the_pair_until_remove_and_undo() -> anyhow::Result<()> {
    let mut rt = selected_pair()?;
    let original = published(&rt.state);
    // No re-selection between clicks. Lengthen before shortening: the second
    // attack is shorter than one grid step and must retain its own length.
    for (control, pair) in [
        ("notes-edit-5", [(65, 240, 360, 87), (67, 720, 194, 96)]),
        ("notes-edit-5", [(66, 240, 360, 87), (68, 720, 194, 96)]),
        ("notes-edit-4", [(65, 240, 360, 87), (67, 720, 194, 96)]),
        ("notes-edit-1", [(65, 480, 360, 87), (67, 960, 194, 96)]),
        ("notes-edit-3", [(65, 480, 600, 87), (67, 960, 434, 96)]),
        ("notes-edit-0", [(65, 240, 600, 87), (67, 720, 434, 96)]),
        ("notes-edit-2", [(65, 240, 360, 87), (67, 720, 194, 96)]),
        (
            "notes-velocity-10",
            [(65, 240, 360, 97), (67, 720, 194, 106)],
        ),
    ] {
        rt.click(control);
        rt.frame(0.016);
        let notes = published(&rt.state);
        assert_eq!(notes[..2], pair, "{control}: {}", rt.state.notice);
        assert_eq!(notes[2..], original[2..], "{control} changed other notes");
        assert_pair_selected(&rt.state);
    }

    let edited = rt.state.song.doc().clone();
    rt.click("notes-remove");
    rt.frame(0.016);
    assert_eq!(published(&rt.state), original[2..]);
    assert!(rt.state.song.ctl.undo()?);
    assert!(Arc::ptr_eq(&edited, rt.state.song.doc()));
    Ok(())
}

#[test]
fn note_group_drag_first_attack_one_step_commits_once_on_release() -> anyhow::Result<()> {
    let mut rt = selected_pair()?;
    let before = rt.state.song.doc().clone();
    let original = published(&rt.state);
    let from = rt.find(&cell_key(&rt.state, 64, 240)).unwrap();
    let to = rt.find(&cell_key(&rt.state, 64, 480)).unwrap();
    rt.pointer_down(from.0, from.1);
    rt.frame(0.016);
    rt.pointer_move(to.0, to.1);
    rt.frame(0.016);
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    rt.pointer_up(to.0, to.1);
    rt.frame(0.016);

    let notes = published(&rt.state);
    assert_eq!(notes[..2], [(64, 480, 360, 87), (66, 960, 194, 96)]);
    assert_eq!(notes[2..], original[2..]);
    assert_pair_selected(&rt.state);
    assert!(rt.state.song.ctl.undo()?);
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    Ok(())
}
