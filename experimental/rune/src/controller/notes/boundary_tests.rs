use super::{tests::Folder, *};
use rizz_core::edit::TrimEdge;
use rizz_engine::{forge_patch::RecipeBanks, forge_print::BoundSource, forge_score::CompiledNote};

const END: i64 = 15_360; // Four bars at 960 PPQ.
const CUT: i64 = END - 120;

fn phrase(count: usize) -> Vec<Note> {
    let mut notes: Vec<_> = (0..count - 1)
        .map(|i| Note {
            start: i as i64 * 90,
            duration: 60,
            key: 48 + (i % 12) as u8,
            velocity: 90,
        })
        .collect();
    // A later trim must keep the first tick of this note, not discard it.
    notes.push(Note {
        start: CUT - 1,
        duration: 2,
        key: 72,
        velocity: 101,
    });
    notes
}

fn schedule(ctl: &DocumentController, id: TrackId) -> Result<Vec<CompiledNote>> {
    let doc = ctl.project();
    let track = doc.track(id).unwrap();
    let (_, notes) = BoundSource::live_midi(
        doc,
        track,
        track.native_instrument().unwrap(),
        &ctl.audio.map,
        &mut RecipeBanks::default(),
    )?;
    Ok(notes)
}

#[test]
fn six_boundaries_distinguish_rejected_placements_from_trimmed_attacks() -> Result<()> {
    let dir = Folder(std::env::temp_dir().join(format!("edges-{}", ClipId::new())));
    fs::create_dir(&dir.0)?;
    let path = DocumentController::create(&dir.0.join("Edges.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    let track = ctl.add_forge_track("Floor Pillow")?;
    let clip =
        |c: &DocumentController, id| c.project().track(track).unwrap().clip(id).unwrap().clone();

    // Three repetitions of 161 + 162 attacks, each with one intended pickup
    // per clip. Capture the first pair and append the rest via real SMFs.
    let mut ids = Vec::new();
    for i in 0..6 {
        let body = phrase(161 + i % 2);
        let midi = dir.0.join(format!("phrase-{}.mid", i % 2));
        let id = if i < 2 {
            let id = ctl.record_midi(track, i as i64 * END, body.clone())?;
            ctl.export_midi(&clip(&ctl, id), &midi)?;
            id
        } else {
            ctl.import_midi(track, &midi)?
        };
        let source = clip(&ctl, id);
        assert_eq!(source.start().get(), i as i64 * END);
        assert_eq!(DocumentController::midi_grid(&source)?.notes, body);
        ids.push(id);
    }

    let pickup = Note {
        start: 0,
        duration: 121,
        key: 76,
        velocity: 110,
    };
    let before = ctl.project().clone();
    for &id in &ids {
        // A clipboard duration is explicit: one tick too long rejects the
        // entire paste. A caller ignoring these six errors would count 969.
        let err = ctl
            .paste_notes(&clip(&ctl, id), &[pickup], CUT)
            .unwrap_err();
        assert_eq!(err.to_string(), "Paste outside pattern");
        assert!(Arc::ptr_eq(&before, ctl.project()));
    }
    assert_eq!(schedule(&ctl, track)?.len(), 969);

    for &id in &ids {
        // Drawing instead uses the available part of the default grid step.
        ctl.add_note(&clip(&ctl, id), CUT, pickup.key, pickup.velocity)?;
        let source = clip(&ctl, id);
        let grid = DocumentController::midi_grid(&source)?;
        assert_eq!(
            grid.notes.last(),
            Some(&Note {
                start: CUT,
                duration: 120,
                ..pickup
            })
        );
        // Only the last selected note would overflow. The first may not move.
        let delta = MidiTransform {
            ticks: 1,
            ..Default::default()
        };
        assert!(
            ctl.transform_notes(&source, &[0, grid.notes.len() - 1], delta)
                .is_err()
        );
        assert!(Arc::ptr_eq(&source, &clip(&ctl, id)));
    }
    let full = schedule(&ctl, track)?;
    assert_eq!(full.len(), 975);
    for &id in &ids {
        ctl.trim_clip(id, TrimEdge::End, -120)?;
    }
    // Step entry must not report a successful attack hidden by the end
    // trim. The underlying pattern still has room for all of these notes.
    let before = ctl.project().clone();
    let id = ids[0];
    let trimmed_clip = clip(&ctl, id);
    assert_eq!(ctl.midi_window(&trimmed_clip), 0..CUT);
    let depth = ctl.undo_stack().undo_len();
    assert!(ctl.add_note(&trimmed_clip, CUT, 78, 100).is_err());
    let first = Note {
        key: 79,
        duration: 1,
        ..pickup
    };
    let hidden = Note {
        start: 1,
        key: 80,
        ..first
    };
    assert!(
        ctl.paste_notes(&trimmed_clip, &[first, hidden], CUT - 1)
            .is_err()
    );
    assert_eq!(depth, ctl.undo_stack().undo_len());
    assert!(Arc::ptr_eq(&before, ctl.project()));
    for (start, length) in [(CUT, 1), (CUT - 1, 2), (1, i64::MAX)] {
        assert!(
            ctl.insert_note(&clip(&ctl, id), start, 77, length, 100)
                .is_err()
        );
        assert!(Arc::ptr_eq(&before, ctl.project()));
    }
    ctl.insert_note(&clip(&ctl, id), CUT - 1, 77, 1, 100)?;
    assert!(
        schedule(&ctl, track)?
            .iter()
            .any(|n| n.key == 77 && n.start == (CUT - 1) * 25 && n.off == CUT * 25)
    );
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(&before, ctl.project()));
    ctl.slip_clip(id, 60)?;
    let slipped = clip(&ctl, id);
    assert_eq!(ctl.midi_window(&slipped), 60..CUT + 60);
    assert!(ctl.insert_note(&slipped, 59, 77, 1, 100).is_err());
    ctl.insert_note(&slipped, 60, 77, 1, 100)?;
    assert!(
        schedule(&ctl, track)?
            .iter()
            .any(|n| n.key == 77 && n.start == 0 && n.off == 25)
    );
    assert!(ctl.undo()? && ctl.undo()?);
    assert!(Arc::ptr_eq(&before, ctl.project()));
    let reopened = DocumentController::open(ctl.save_copy()?, true)?;
    let trimmed = schedule(&reopened, track)?;
    assert_eq!(trimmed.len(), 969);
    for (i, &id) in ids.iter().enumerate() {
        let source = clip(&reopened, id);
        let grid = DocumentController::midi_grid(&source)?;
        assert_eq!(grid.notes.len(), 162 + i % 2);
        assert_eq!(grid.notes.last().unwrap().start, CUT);
        let cut = i as i64 * END + CUT;
        // At 120 BPM and 48 kHz each tick spans exactly 25 frames.
        let attack = full.iter().find(|n| n.note_tick == cut).unwrap();
        assert_eq!(
            (attack.key, attack.start, attack.off),
            (76, cut * 25, (cut + 120) * 25)
        );
        assert!(!trimmed.iter().any(|n| n.note_tick == cut));
        let crossing = trimmed.iter().find(|n| n.note_tick == cut - 1).unwrap();
        assert_eq!(
            (crossing.key, crossing.start, crossing.off),
            (72, (cut - 1) * 25, cut * 25)
        );
    }
    Ok(())
}
