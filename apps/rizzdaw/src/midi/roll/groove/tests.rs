use super::*;
use egui::{Rect, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};

fn pattern(notes: &[(u32, u8)]) -> Pattern {
    Pattern {
        notes: notes
            .iter()
            .map(|&(start, key)| Note {
                start,
                key,
                duration: 240,
                velocity: 100,
            })
            .collect(),
        ..Pattern::default()
    }
}

#[test]
fn painting_interpolates_fast_reverse_sweep_and_leaves_next_page_alone() {
    let mut roll = MidiStudio {
        pattern: pattern(&[(0, 60), (960, 64), (960, 67), (1920, 65), (3840, 60)]),
        ..MidiStudio::default()
    };
    let before = roll.save();
    let grid = super::super::Grid {
        rect: Rect::from_min_size(pos2(0., 0.), vec2(400., 100.)),
        lane: Rect::from_min_size(pos2(0., 110.), vec2(400., 127.)),
        start: 0,
        ticks: BAR,
        pitches: (60..72).collect(),
    };
    roll.view.paint_velocity = true;
    roll.begin(&grid, pos2(400., 110.));
    roll.update_drag(&grid, pos2(200., 110.));
    roll.update_drag(&grid, pos2(0., 237.));
    roll.finish_drag();
    assert_eq!(
        roll.pattern
            .notes
            .iter()
            .map(|n| n.velocity)
            .collect::<Vec<_>>(),
        [1, 64, 64, 127, 100]
    );
    assert_eq!(roll.undo.len(), 1);
    roll.history(false);
    assert_eq!(roll.save(), before);
}

#[test]
fn pocket_swing_strength_and_humanization_have_independent_controls() {
    let p = pattern(&[(0, 60), (240, 60), (240, 67), (960, 60)]);
    let mut s = Settings::new(&p, 1);
    s.dynamics = 0;
    s.jitter = 0;
    let pocket = s.apply(&p).unwrap();
    assert_eq!(pocket.notes[0].velocity, 110);
    assert_eq!(pocket.notes[1].start, 288);
    assert_eq!(pocket.notes[1].velocity, 100);
    s.tool = Tool::Swing;
    s.strength = 50;
    assert_eq!(s.apply(&p).unwrap().notes[1].start, 264);
    s.tool = Tool::Humanize;
    s.jitter = 24;
    s.dynamics = 12;
    let take = s.apply(&p).unwrap();
    assert_eq!(take, s.apply(&p).unwrap());
    assert_eq!(take.notes[1].start, take.notes[2].start);
    for (orig, edited) in p.notes.iter().zip(&take.notes) {
        assert!(orig.start.abs_diff(edited.start) <= 24);
        assert!(orig.velocity.abs_diff(edited.velocity) <= 12);
    }
    s.seed += 1;
    assert_ne!(take, s.apply(&p).unwrap());
}

#[test]
fn probability_preserves_linked_onsets_and_rejects_empty_takes() {
    let p = pattern(&[(0, 60), (0, 64), (240, 62), (240, 65), (480, 62), (720, 64)]);
    let mut s = Settings::new(&p, 0);
    s.tool = Tool::Probability;
    s.chance = 50;
    let take = s.apply(&p).unwrap();
    assert_eq!(take, pattern(&[(240, 62), (240, 65), (720, 64)]));
    s.seed = 2;
    assert_eq!(
        s.apply(&p).unwrap(),
        pattern(&[(0, 60), (0, 64), (240, 62), (240, 65)])
    );
    s.chance = 0;
    assert!(s.apply(&p).is_err());
    s.scope = Scope::Onset;
    assert_eq!(s.apply(&p).unwrap().notes, p.notes[2..]);
    s.chance = 100;
    assert_eq!(s.apply(&p).unwrap(), p);
}

#[test]
fn exact_gates_velocity_ramps_and_scoped_shifts_at_loop_edges() {
    let mut p = pattern(&[(0, 60), (240, 62), (480, 60), (7440, 60)]);
    let mut s = Settings::new(&p, 0);
    s.tool = Tool::Timing;
    s.scope = Scope::Pitch;
    s.shift = 200;
    s.gate = 50;
    let timed = s.apply(&p).unwrap();
    assert_eq!(timed.notes[0].duration, 120);
    assert_eq!(timed.notes[1], p.notes[1]);
    assert_eq!(timed.notes[3].start, 7640);
    assert_eq!(timed.notes[3].duration, 40);
    s.tool = Tool::Velocity;
    s.scope = Scope::Bar;
    assert_eq!(
        s.apply(&p)
            .unwrap()
            .notes
            .iter()
            .map(|n| n.velocity)
            .collect::<Vec<_>>(),
        [64, 88, 112, 100]
    );
    s.tool = Tool::Repeats;
    s.scope = Scope::Note;
    s.count = 3;
    s.gate = 100;
    p.notes[0].duration = 239;
    let repeats = s.apply(&p).unwrap();
    assert_eq!(
        repeats.notes[0..3]
            .iter()
            .map(|n| (n.start, n.duration))
            .collect::<Vec<_>>(),
        [(0, 79), (79, 80), (159, 80)]
    );
    assert_eq!(repeats.notes[3..], p.notes[1..]);
    p.notes[0].duration = 2;
    assert!(s.apply(&p).is_err());
}

#[test]
fn ghost_notes_only_use_free_space_even_with_unsorted_or_doubled_notes() {
    let p = pattern(&[(480, 60), (0, 60), (240, 60), (960, 64), (960, 64)]);
    let mut s = Settings::new(&p, 0);
    s.tool = Tool::Ghost;
    let take = s.apply(&p).unwrap();
    assert_eq!(take.notes.len(), 6);
    assert_eq!(
        take.notes[5],
        Note {
            start: 720,
            key: 64,
            duration: 120,
            velocity: 30
        }
    );
}

#[test]
fn scale_chord_inversion_strum_and_arp_respect_voicing_and_note_ends() {
    let mut p = pattern(&[(240, 61)]);
    p.notes[0].duration = 960;
    let mut s = Settings::new(&p, 0);
    s.tool = Tool::ScaleFit;
    s.scale = Scale::Minor;
    assert_eq!(s.apply(&p).unwrap().notes[0].key, 60);
    s.tool = Tool::Chord;
    let chord = s.apply(&p).unwrap();
    let keys = |p: &Pattern| p.notes.iter().map(|n| n.key).collect::<Vec<_>>();
    assert_eq!(keys(&chord), [60, 63, 67]);
    s.inversion = 1;
    s.seventh = true;
    assert_eq!(keys(&s.apply(&p).unwrap()), [72, 63, 67, 70]);
    s.tool = Tool::Inversion;
    assert_eq!(keys(&s.apply(&chord).unwrap()), [72, 63, 67]);
    s.tool = Tool::Strum;
    s.down = true;
    let strum = s.apply(&chord).unwrap();
    assert_eq!(keys(&strum), [67, 63, 60]);
    assert_eq!(strum.notes[2].start, 288);
    assert!(strum.notes.iter().all(|n| n.start + n.duration == 1200));
    s.tool = Tool::Arp;
    s.gate = 50;
    let arp = s.apply(&chord).unwrap();
    assert_eq!(keys(&arp), [67, 63, 60, 67]);
    assert_eq!(arp.notes[3].start, 960);
    assert!(arp.notes.iter().all(|n| n.duration == 120));
}

#[test]
fn range_capacity_and_external_edit_guard_the_draft() {
    let p = pattern(&[(0, 127)]);
    let mut s = Settings::new(&p, 0);
    s.tool = Tool::Chord;
    assert!(s.apply(&p).is_err());
    let mut roll = MidiStudio {
        pattern: pattern(&[(0, 60)]),
        ..Default::default()
    };
    roll.pattern.notes.resize(4096, p.notes[0]);
    let original = roll.save();
    let mut edit = Edit::new(&roll.pattern, 0);
    s.tool = Tool::Repeats;
    edit.refresh(&roll.pattern, s);
    roll.groove = Some(edit);
    assert!(roll.groove_preview().is_err());
    roll.commit_groove();
    assert_eq!(roll.save(), original);
    assert!(roll.undo.is_empty());
    roll.groove = Some(Edit::new(&roll.pattern, 0));
    roll.changed();
    assert!(roll.groove_preview().unwrap().is_none());
}

#[test]
fn groove_panel_auditions_without_editing_then_commits_one_persistent_snapshot() {
    let roll = MidiStudio {
        pattern: pattern(&[(0, 60), (240, 62), (480, 64)]),
        ..Default::default()
    };
    let before = roll.save();
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(vec2(840., 320.))
        .build_ui_state(|ui, roll: &mut MidiStudio| roll.ui(ui, 120., None), roll);
    for label in ["Groove", "Reroll", "Cancel", "Groove"] {
        h.get_by_label(label).click();
        h.run();
        assert_eq!(h.state().save(), before);
        assert_eq!(h.state().revision(), 0);
    }
    let preview = h.state().groove_preview().unwrap().unwrap();
    let audio = preview.render(120., 12000).unwrap();
    assert_ne!(audio, h.state().render(120., 12000).unwrap());
    h.get_by_label("Commit groove").click();
    h.run();
    assert_eq!(h.state().undo.len(), 1);
    let mut loaded = MidiStudio::default();
    loaded.restore(&h.state().save()).unwrap();
    assert_eq!(loaded.render(120., 12000).unwrap(), audio);
    h.get_by_label("Undo").click();
    h.run();
    assert_eq!(h.state().save(), before);
    h.get_by_label("Redo").click();
    h.run();
    assert_eq!(h.state().save(), preview.save());
}
