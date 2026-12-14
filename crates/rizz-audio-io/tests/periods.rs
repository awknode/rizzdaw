//! Independent vectors for the shared-engine period diagnostic.
use rizz_audio_io::periods::SharedPeriods;

#[test]
fn microsoft_44100_example() {
    let p = SharedPeriods::new(448, 4, 48, 448).unwrap();
    for frames in [48, 96, 128, 448] {
        assert!(p.supports(frames));
    }
    for frames in [0, 4, 98, 1000] {
        assert!(!p.supports(frames));
    }
}

#[test]
fn same_default_does_not_imply_same_capabilities() {
    let coarse = SharedPeriods::new(480, 48, 96, 480).unwrap();
    let fine = SharedPeriods::new(480, 16, 64, 480).unwrap();
    for frames in [64, 128, 256] {
        assert!(!coarse.supports(frames));
        assert!(fine.supports(frames));
    }
    assert!(coarse.supports(144));
    assert!(!fine.supports(496));
}

#[test]
fn malformed_responses_cannot_advertise_periods() {
    for (default, step, min, max) in [
        (480, 0, 48, 480),
        (480, 4, 0, 480),
        (480, 4, 480, 48),
        (32, 4, 48, 480),
        (512, 4, 48, 480),
    ] {
        assert!(SharedPeriods::new(default, step, min, max).is_none());
    }
}
