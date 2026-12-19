use super::{tests::Folder, *};

fn note(start: i64, duration: i64, key: u8, velocity: u8) -> Note {
    Note {
        start,
        duration,
        key,
        velocity,
    }
}

fn clip(ctl: &DocumentController, id: ClipId) -> Arc<Clip> {
    ctl.project().tracks()[0].clip(id).unwrap().clone()
}

fn phrase(notes: &[Note]) -> Result<(Folder, DocumentController, ClipId)> {
    let dir = Folder(std::env::temp_dir().join(format!("quantize-{}", ClipId::new())));
    fs::create_dir(&dir.0)?;
    let path = DocumentController::create(&dir.0.join("Phrase.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    let id = ctl.append_midi(ctl.project().tracks()[0].id())?;
    let first = notes.iter().map(|n| n.start).min().unwrap();
    ctl.paste_notes(&clip(&ctl, id), notes, first)?;
    Ok((dir, ctl, id))
}

#[test]
fn quantize_selection_rounds_both_ways_on_the_current_grid() -> Result<()> {
    let notes = [
        note(373, 91, 60, 80),
        note(47, 311, 70, 1), // Unselected, off grid.
        note(267, 73, 64, 127),
        note(480, 217, 67, 94), // Halfway between 320 and 640.
    ];
    let (_dir, mut ctl, id) = phrase(&notes)?;
    ctl.set_midi_step(&clip(&ctl, id), 320)?;
    let source = clip(&ctl, id);
    for (strength, starts) in [(100, [320, 47, 320, 640]), (50, [346, 47, 294, 560])] {
        ctl.quantize_notes(&source, &[3, 0, 2], strength)?;
        let mut expected = notes;
        for (n, start) in expected.iter_mut().zip(starts) {
            n.start = start;
        }
        assert_eq!(
            DocumentController::midi_grid(&clip(&ctl, id))?.notes,
            expected
        );
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&source, &clip(&ctl, id)));
    }
    Ok(())
}

#[test]
fn quantize_rejects_invalid_batches_and_no_ops_preserve_redo() -> Result<()> {
    let (_dir, mut ctl, id) = phrase(&[
        note(200, 97, 60, 88),
        note(220, 48, 60, 90),
        note(3540, 300, 65, 70), // Moving to 3600 would truncate the tail.
        note(3839, 1, 67, 100),
    ])?;
    let source = clip(&ctl, id);
    let track = ctl.project().tracks()[0].id();
    ctl.set_track_locked(track, true)?;
    assert!(ctl.quantize_notes(&source, &[0], 100).is_err());
    assert!(ctl.undo()?);
    // At half strength the second note vacates the first one's destination.
    ctl.quantize_notes(&source, &[0, 1], 50)?;
    let moved = clip(&ctl, id);
    assert!(ctl.undo()?);
    let before = ctl.project().clone();
    assert!(ctl.quantize_notes(&moved, &[0], 100).is_err());
    for strength in [0, 101] {
        assert!(ctl.quantize_notes(&source, &[0], strength).is_err());
    }
    for indices in [
        &[][..],
        &[0, 0],
        &[0, usize::MAX],
        &[0, 1],
        &[0, 2],
        &[0, 3],
    ] {
        assert!(ctl.quantize_notes(&source, indices, 100).is_err());
    }
    assert!(ctl.quantize_notes(&source, &[0], 50).is_err()); // Stationary 220.
    ctl.quantize_notes(&source, &[0, 1], 1)?; // Both movements round to zero.
    assert!(Arc::ptr_eq(&before, ctl.project()));
    assert!(ctl.redo()?);
    assert!(Arc::ptr_eq(&moved, &clip(&ctl, id)));
    Ok(())
}

#[test]
fn quantize_keeps_existing_doubles() -> Result<()> {
    let (_dir, mut ctl, id) = phrase(&[note(201, 51, 60, 80), note(201, 83, 60, 97)])?;
    ctl.quantize_notes(&clip(&ctl, id), &[1, 0], 100)?;
    let doubled = clip(&ctl, id);
    assert_eq!(
        DocumentController::midi_grid(&doubled)?.notes,
        [note(240, 51, 60, 80), note(240, 83, 60, 97)]
    );
    ctl.quantize_notes(&doubled, &[0], 100)?;
    assert!(Arc::ptr_eq(&doubled, &clip(&ctl, id)));
    Ok(())
}
