mod common;

use common::{Variant, plugin_path};
use rizz_plugin_clap::{render_instrument, scan_one};
use std::path::Path;

const PULSE: &str = "org.rizzdaw.test-pulse";

#[test]
fn prints_overlapping_same_key_and_end_release_at_exact_frames() {
    let path = plugin_path(Variant::Instrument);
    let scanned = scan_one(&path).unwrap();
    assert_eq!(scanned.len(), 1);
    assert!(scanned[0].is_instrument);
    assert_eq!(scanned[0].id, PULSE);

    // 25 frames/tick. Unsorted, including overlapping voices on one key,
    // a simultaneous retrigger and an off exactly at the end of the print.
    let notes = [(32, 16, 64, 127), (20, 12, 60, 64), (3, 19, 60, 127)];
    let out = render_instrument(&path, PULSE, &notes, 48, 120., 48_000).unwrap();
    assert_eq!(out.len(), 1205);
    for (i, &pair) in out.iter().enumerate() {
        let x = match i {
            0..75 => 0.0,
            75..500 => 1.0,
            500..550 => 1.0 + 64.0 / 127.0,
            550..800 => 64.0 / 127.0,
            800..1200 => 1.0,
            _ => 0.125,
        };
        assert_eq!(pair, [x, -x], "frame {i}");
    }
}

#[test]
fn releases_on_block_boundary_and_retains_pattern_silence() {
    let path = plugin_path(Variant::Instrument);
    // 16 frames/tick. Release exactly at frame 512, not 511 or 513.
    let out = render_instrument(&path, PULSE, &[(0, 32, 0, 127)], 64, 125., 32_000).unwrap();
    assert_eq!(out.len(), 1024);
    assert!(out[..512].iter().all(|v| *v == [1., -1.]));
    assert!(out[512..517].iter().all(|v| *v == [0.125, -0.125]));
    assert!(out[517..].iter().all(|v| *v == [0.; 2]));
}

#[test]
fn rejects_bad_score_before_loading_and_refuses_effects() {
    let path = plugin_path(Variant::Normal);
    let note = [(0, 1, 60, 127)];
    let render = |notes: &[(u32, u32, u8, u8)], length, bpm, rate| {
        render_instrument(&path, rizz_test_plugin::PLUGIN_ID, notes, length, bpm, rate).unwrap_err()
    };
    let effect_error = render(&note, 960, 120., 48_000);
    assert!(effect_error.contains("instrument ID"));
    for invalid in [
        (0, 0, 60, 127),
        (1, 960, 60, 127),
        (u32::MAX, 1, 60, 127),
        (0, 1, 128, 1),
        (0, 1, 60, 0),
        (0, 1, 60, 128),
    ] {
        assert_ne!(render(&[invalid], 960, 120., 48_000), effect_error);
    }
    assert_ne!(render(&[], 960, 120., 48_000), effect_error);
    assert_ne!(render(&note, u32::MAX, 120., 48_000), effect_error);
    assert_ne!(render(&note, 960, f64::NAN, 48_000), effect_error);
    assert_ne!(render(&note, 960, 120., 0), effect_error);
    assert!(
        render_instrument(Path::new("relative.clap"), PULSE, &note, 960, 120., 48_000)
            .unwrap_err()
            .contains("absolute")
    );
    assert!(render_instrument(&path, "bad\0id", &note, 960, 120., 48_000).is_err());
}
