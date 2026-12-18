use super::*;

#[test]
fn locked_strum_undo_redo_and_reopen_keep_exact_gates() {
    let mut s = MidiStudio::default();
    s.pattern.scale = Scale::Major;
    s.view.lock = true;
    let empty = s.save();
    let settings = Stamp {
        ms: 120,
        beat: 8,
        ..Default::default()
    };
    s.stamp(settings, 120., &[1]).unwrap();
    let gates = [
        (6720, 960, 60, 96),
        (6835, 845, 64, 96),
        (6950, 730, 67, 96),
    ];
    assert_eq!(s.notes(), gates);
    assert!(
        s.pattern
            .notes
            .iter()
            .all(|n| s.input_pitch(n.key) == n.key)
    );
    let encoded = s.save();
    s.history(false);
    assert_eq!(s.save(), empty);
    assert!(s.stamp(settings, 120., &[1, 5]).is_err());
    s.history(true);
    assert_eq!(s.save(), encoded);
    let mut reopened = MidiStudio::default();
    reopened.restore(&encoded).unwrap();
    assert_eq!(reopened.notes(), gates);
    assert_eq!(lane(&reopened.pattern), [(6720, "C".to_owned())]);
    assert!(reopened.undo.is_empty());
}

#[test]
fn pentatonic_uses_parent_triads_without_wrapping_missing_degrees() {
    let mut studio = MidiStudio::default();
    studio.pattern.scale = Scale::Pentatonic;
    let stamp = Stamp::default();
    assert_eq!(stamp.keys(&studio.pattern).unwrap(), [60, 64, 67]);
    for degree in [2, 6, 7] {
        assert!(studio.stamp(stamp, 120., &[1, degree]).is_err());
        assert!(studio.pattern.notes.is_empty());
        assert!(studio.undo.is_empty());
    }
    let fifth = Stamp {
        degree: 5,
        inversion: 1,
        ..stamp
    };
    assert_eq!(fifth.keys(&studio.pattern).unwrap(), [72, 76, 81]);
    studio.stamp(fifth, 120., &[5]).unwrap();
    assert_eq!(lane(&studio.pattern), [(0, "Am".to_owned())]);
}

#[test]
fn c_major_voicings_and_inversions() {
    let p = Pattern {
        scale: Scale::Major,
        ..Pattern::default()
    };
    let mut s = Stamp::default();
    for (voice, expected) in [
        (Voice::Close, [60, 64, 67]),
        (Voice::Open, [60, 67, 76]),
        (Voice::Drop2, [52, 60, 67]),
        (Voice::Spread, [48, 64, 79]),
    ] {
        s.voice = voice;
        assert_eq!(s.keys(&p).unwrap(), expected);
    }
    s.voice = Voice::Close;
    for (q, expected) in [
        (Quality::Sus2, vec![60, 62, 67]),
        (Quality::Sus4, vec![60, 65, 67]),
        (Quality::Add9, vec![60, 64, 67, 74]),
        (Quality::Seventh, vec![60, 64, 67, 71]),
    ] {
        s.quality = q;
        assert_eq!(s.keys(&p).unwrap(), expected);
    }
    s.inversion = 3;
    assert_eq!(s.keys(&p).unwrap(), [71, 72, 76, 79]);
    s.degree = 2;
    s.inversion = 1;
    assert_eq!(s.keys(&p).unwrap(), [65, 69, 72, 74]);
    assert_eq!(name(&s.keys(&p).unwrap()), "Dm7");
}

#[test]
fn strum_rounds_absolute_starts_and_keeps_release() {
    let p = Pattern::default();
    for down in [true, false] {
        let s = Stamp {
            ms: 120,
            down,
            ..Stamp::default()
        };
        let out = s.stage(&p, 120., &[1]).unwrap();
        assert_eq!(
            out.notes.iter().map(|n| n.start).collect::<Vec<_>>(),
            [0, 115, 230]
        );
        assert_eq!(out.notes[0].key, if down { 67 } else { 60 });
        assert!(out.notes.iter().all(|n| n.start + n.duration == 960));
        assert_eq!(lane(&out), [(0, "C".to_owned())]);
    }
}

#[test]
fn f_minor_progression_is_one_edit_or_none() {
    let mut studio = MidiStudio::default();
    studio.pattern.scale = Scale::Minor;
    studio.pattern.root = 5;
    let original = studio.pattern.clone();
    let progression = [1, 6, 3, 7];
    assert!(
        studio
            .stamp(
                Stamp {
                    beat: 7,
                    ..Stamp::default()
                },
                120.,
                &progression
            )
            .is_err()
    );
    assert!(studio.undo.is_empty());
    assert_eq!(studio.pattern, original);
    studio.stamp(Stamp::default(), 120., &progression).unwrap();
    assert_eq!(
        studio
            .pattern
            .notes
            .iter()
            .map(|n| n.key)
            .collect::<Vec<_>>(),
        [65, 68, 72, 73, 77, 80, 68, 72, 75, 75, 79, 82]
    );
    assert_eq!(studio.undo.len(), 1);
    studio.history(false);
    assert_eq!(studio.pattern, original);
}
