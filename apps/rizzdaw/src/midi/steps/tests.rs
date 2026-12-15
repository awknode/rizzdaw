use super::*;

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
