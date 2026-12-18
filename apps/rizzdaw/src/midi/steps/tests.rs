use super::*;

#[test]
fn comparing_octaves_leaves_steps_valid_until_apply() {
    let mut editor = MidiStudio::default();
    editor.pattern.scale = super::super::Scale::Major;
    editor.view.lock = true;
    editor.stamp_test_strum();
    let rev = editor.revision();
    let source = editor.save();
    let mut pending = Sequence::read(&editor, 32);
    pending.cells[4].on = true;
    let audition = editor.variation_preview(rev, 1, 0).unwrap();
    assert_eq!(editor.save(), source);
    assert_eq!(editor.revision(), rev);
    assert_eq!(
        audition.notes(),
        [(0, 960, 72, 96), (115, 845, 76, 96), (230, 730, 79, 96)]
    );
    editor.apply_variation(rev, 1, 0).unwrap();
    assert_eq!(editor.save(), audition.save());
    assert!(pending.commit(&mut editor).is_err());
    editor.history(false);
    assert_eq!(editor.save(), source);
    assert!(pending.commit(&mut editor).is_err());
    editor.history(true);
    let mut reopened = MidiStudio::default();
    reopened.restore(&editor.save()).unwrap();
    assert_eq!(reopened.save(), audition.save());
}

#[test]
fn locked_strum_invalidates_pending_steps_and_survives_baked_edits() {
    for count in [16, 32, 64] {
        let mut editor = MidiStudio::default();
        editor.pattern.scale = super::super::Scale::Major;
        editor.view.lock = true;
        let mut pending = Sequence::read(&editor, count);
        pending.cells[0].on = true;
        editor.stamp_test_strum();
        let strum = editor.save();
        assert!(pending.commit(&mut editor).is_err());
        assert_eq!(editor.undo.len(), 1);
        assert_eq!(editor.save(), strum);

        let mut seq = Sequence::read(&editor, count);
        let width = seq.width;
        let last = &mut seq.cells[count - 1];
        last.on = true;
        last.key = editor.input_pitch(66);
        last.accent = true;
        last.gate(width, 75);
        seq.commit(&mut editor).unwrap();
        let baked = editor.save();
        assert_eq!(
            editor.notes(),
            [
                (0, 960, 60, 96),
                (115, 845, 64, 96),
                (230, 730, 67, 96),
                (7680 - width, width * 3 / 4, 65, 126),
            ]
        );
        editor.history(false);
        assert_eq!(editor.save(), strum);
        editor.history(true);
        assert_eq!(editor.save(), baked);
        let mut reopened = MidiStudio::default();
        reopened.restore(&baked).unwrap();
        let read = Sequence::read(&reopened, count);
        assert_eq!(read.render().unwrap(), editor.pattern);
        assert!(read.cells[count - 1].accent);
    }
}

#[test]
fn identical_project_replacement_drops_unapplied_steps() {
    let mut editor = MidiStudio::default();
    let saved = editor.save();
    editor.restore(&saved).unwrap();
    let mut pending = editor.resume_steps();
    pending.cells[0].on = true;
    editor.step_draft = Some(pending);
    let reopened = editor.resume_steps();
    assert_eq!(reopened.render().unwrap().notes.len(), 1);
    let revision = editor.revision();
    editor.step_draft = Some(reopened);

    // Studio resets the editor before restoring the next project's draft.
    editor = MidiStudio::default();
    editor.restore(&saved).unwrap();
    assert_eq!(editor.revision(), revision);
    assert_eq!(editor.save(), saved);
    assert_eq!(editor.resume_steps().render().unwrap(), editor.pattern);
    assert!(editor.undo.is_empty());
}

#[test]
fn exact_wire_notes_at_each_size_and_one_undo() {
    for (count, width) in [(16, 480), (32, 240), (64, 120)] {
        let mut s = MidiStudio::default();
        let prior = s.pattern.clone();
        let mut seq = Sequence::read(&s, count);
        let c = &mut seq.cells[count - 1];
        c.on = true;
        c.gate(width, 75);
        c.accent = true;
        seq.commit(&mut s).unwrap();
        assert_eq!(
            s.pattern.notes,
            [Note {
                key: 60,
                start: 7680 - width,
                duration: width * 3 / 4,
                velocity: 126
            }]
        );
        let mut reopened = MidiStudio::default();
        reopened.restore(&s.save()).unwrap();
        let read = Sequence::read(&reopened, count);
        assert!(read.cells[count - 1].accent);
        assert_eq!(read.render().unwrap(), s.pattern);
        assert_eq!(s.undo.len(), 1);
        s.history(false);
        assert_eq!(s.pattern, prior);
        assert!(seq.commit(&mut s).is_err());
    }
}

#[test]
fn probability_is_baked_and_accent_saturates() {
    let s = MidiStudio::default();
    let mut seq = Sequence::read(&s, 16);
    for c in &mut seq.cells {
        c.on = true;
        c.base = 110;
        c.accent = true;
        c.chance = 50;
    }
    seq.cells[0].chance = 0;
    seq.cells[15].chance = 100;
    let p = seq.render().unwrap();
    assert_eq!(p, seq.render().unwrap());
    assert!(p.notes.iter().all(|n| n.velocity == 127 && n.start != 0));
    assert_eq!(p.notes.last().unwrap().start, 7200);
    seq.seed = 1;
    assert_ne!(seq.render().unwrap(), p);
}

#[test]
fn off_grid_long_polyphonic_and_foreign_pitches_survive() {
    let mut s = MidiStudio::default();
    s.pattern.scale = super::super::Scale::Major;
    for (key, start, duration) in [
        (61, 0, 200),
        (60, 0, 127),
        (64, 0, 120),
        (62, 3, 300),
        (65, 480, 481),
    ] {
        s.pattern.notes.push(Note {
            key,
            start,
            duration,
            velocity: 71,
        });
    }
    let original = s.pattern.clone();
    let mut seq = Sequence::read(&s, 16);
    assert_eq!(seq.render().unwrap(), original);
    seq.cells[0].accent = true;
    seq.commit(&mut s).unwrap();
    let mut expected = original;
    expected.notes[1].velocity = 101;
    assert_eq!(s.pattern, expected);
}
