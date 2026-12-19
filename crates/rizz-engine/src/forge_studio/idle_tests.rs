use super::{Event, StudioInstrument};
use crate::alloc_guard::{assert_no_alloc, is_installed};

const ON: Event = Event::NoteOn {
    sample: 0,
    channel: 0,
    pitch: 60,
    note_id: 1,
    velocity: 1.,
};
const OFF: Event = Event::AllNotesOff { sample: 0 };

fn prepare(patch: &str, rate: u32) -> StudioInstrument {
    assert!(is_installed());
    StudioInstrument::prepare(patch, rate, 512).unwrap()
}

fn block<const N: usize>(synth: &mut StudioInstrument, events: &[Event]) -> [[f32; N]; 2] {
    let mut out = [[f32::NAN; N]; 2];
    let [left, right] = &mut out;
    synth.process(events, left, right).unwrap();
    out
}

#[test]
fn release_drains_before_sleep_and_rolling_restart_matches_continuous_rendering() {
    let patch = r#"{"version":1,"set":{"env1.release":0,"osc1.random":0.8,
        "osc1.unison":3,"osc1.warp.mode":"sync-aa","osc1.warp.amount":0.5,
        "filter1.mode":"comb","filter1.resonance":0.8}}"#;
    let mut parked = prepare(patch, 48_000);
    let mut running = prepare(patch, 48_000);
    assert_no_alloc(|| {
        for synth in [&mut parked, &mut running] {
            assert!(synth.is_idle());
            assert_ne!(block::<512>(synth, &[ON]), [[0.; 512]; 2]);
            assert!(!synth.is_idle());
            // The minimum ENV1 release is 1 ms, including its zero endpoint.
            assert_ne!(block::<47>(synth, &[OFF]), [[0.; 47]; 2]);
            assert!(!synth.is_idle());
            assert_eq!(block::<1>(synth, &[]), [[0.; 1]; 2]);
            assert!(synth.is_idle());
        }
        for _ in 0..8 {
            assert_eq!(block::<512>(&mut running, &[]), [[0.; 512]; 2]);
            assert!(running.is_idle());
        }
        let positions: [i64; 512] = std::array::from_fn(|i| 512 + 48 + 4096 + i as i64);
        let restart = |synth: &mut StudioInstrument| {
            let mut out = [[0.; 512]; 2];
            let [left, right] = &mut out;
            synth
                .process_following(&[ON], &positions, 0, left, right)
                .unwrap();
            assert!(!synth.is_idle());
            out
        };
        let expected = restart(&mut running);
        assert_ne!(expected, [[0.; 512]; 2]);
        assert_eq!(restart(&mut parked), expected);
    });
}

#[test]
fn silent_gate_pedal_and_long_release_are_not_idle() {
    let mut synth = prepare(
        r#"{"version":1,"set":{"osc1.level":0,"env1.release":1}}"#,
        48_000,
    );
    assert_no_alloc(|| {
        assert_eq!(block::<512>(&mut synth, &[ON]), [[0.; 512]; 2]);
        assert!(!synth.is_idle());
        let pedal = Event::Sustain {
            sample: 0,
            on: true,
        };
        assert_eq!(block::<512>(&mut synth, &[pedal, OFF]), [[0.; 512]; 2]);
        assert!(!synth.is_idle());
        synth.release_all();
        for _ in 0..24 {
            assert_eq!(block::<512>(&mut synth, &[]), [[0.; 512]; 2]);
            assert!(!synth.is_idle());
        }
    });
}

#[test]
fn panic_requires_the_full_fade_even_from_silence() {
    let mut synth = prepare(r#"{"version":1,"set":{}}"#, 44_100);
    assert_no_alloc(|| {
        assert_ne!(block::<512>(&mut synth, &[ON]), [[0.; 512]; 2]);
        synth.panic();
        assert!(!synth.is_idle());
        assert_ne!(block::<44>(&mut synth, &[]), [[0.; 44]; 2]);
        assert!(!synth.is_idle());
        assert_eq!(block::<1>(&mut synth, &[]), [[0.; 1]; 2]);
        assert!(synth.is_idle());
        let panic = Event::Panic { sample: 1 };
        assert_eq!(block::<45>(&mut synth, &[panic]), [[0.; 45]; 2]);
        assert!(!synth.is_idle());
        assert_eq!(block::<1>(&mut synth, &[]), [[0.; 1]; 2]);
        assert!(synth.is_idle());
        assert_ne!(block::<512>(&mut synth, &[ON]), [[0.; 512]; 2]);
        assert!(!synth.is_idle());
    });
}

#[test]
fn same_sample_retrigger_and_release_leave_a_steal_fade_after_voice_retirement() {
    let mut synth = prepare(r#"{"version":1,"set":{"polyphony":1}}"#, 48_000);
    assert_no_alloc(|| {
        // Neither attack had a chance to sound. Reusing the slot while its
        // fade is still active would nevertheless suppress the next attack.
        assert_eq!(block::<47>(&mut synth, &[ON, ON, OFF]), [[0.; 47]; 2]);
        assert!(!synth.is_idle());
        assert_eq!(block::<1>(&mut synth, &[]), [[0.; 1]; 2]);
        assert!(synth.is_idle());
    });
}
