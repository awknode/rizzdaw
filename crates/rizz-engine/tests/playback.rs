//! R-ENG-01 (clip playback) and R-ENG-02 (fades and clip gain).

mod common;

use common::*;
use rizz_core::{Db, FadeShape, Samples, TempoBpm, Ticks};
use rizz_engine::CompileIssueKind;

/// R-ENG-01 example: 120 BPM / 48 kHz, clip at tick 960 starts at sample
/// 24,000; with block 512 the first non-zero sample is in block 46 at
/// offset 448. A unit impulse at media sample 0 appears at output 24,000.
#[test]
fn impulse_lands_at_sample_24000_block_46_offset_448() {
    assert!(alloc_guard::is_installed());
    let mut p = Proj::new();
    let m = p.mono(impulse(96_000));
    p.add_track(hard_left(track(vec![clip(m, 960, BAR)])));
    let (l, r) = render(p.compile(512), 512, 48_000);
    assert_eq!(nonzero(&l), vec![24_000]);
    assert_eq!(l[24_000], 1.0);
    assert!(nonzero(&r).is_empty(), "pan -1 → right silent");
    let first = nonzero(&l)[0];
    assert_eq!((first / 512, first % 512), (46, 448));
    assert_eq!(46 * 512, 23_552);
}

#[test]
fn centre_pan_impulse_on_both_channels() {
    let mut p = Proj::new();
    let m = p.mono(impulse(96_000));
    p.add_track(track(vec![clip(m, 960, BAR)]));
    let (l, r) = render(p.compile(256), 333, 30_000);
    assert_eq!(nonzero(&l), vec![24_000]);
    assert_eq!(nonzero(&r), vec![24_000]);
    assert!(approx(l[24_000], CENTRE, 1e-4) && approx(r[24_000], CENTRE, 1e-4));
}

/// Overlapping clips: the later clip replaces the earlier (no summing).
#[test]
fn overlapping_clips_latest_wins() {
    let mut p = Proj::new();
    let a = p.mono(dc(0.5, 200_000));
    let b = p.mono(dc(0.25, 200_000));
    // a covers beats 0..4, b covers beats 1..2 → 0.5, 0.25, 0.5, 0.5.
    p.add_track(hard_left(track(vec![
        clip(a, 0, 4 * BEAT),
        clip(b, BEAT, BEAT),
    ])));
    let (l, _) = render(p.compile(512), 512, 96_000);
    assert_eq!(l[0], 0.5);
    assert_eq!(l[23_999], 0.5);
    assert_eq!(l[24_000], 0.25);
    assert_eq!(l[47_999], 0.25);
    assert_eq!(l[48_000], 0.5);
    assert_eq!(l[95_999], 0.5);
}

#[test]
fn explicit_crossfade_blends_stereo_at_absolute_frames_across_blocks() {
    let mut p = Proj::new();
    let a = p.add_media(vec![dc(0.5, 96_000), dc(0., 96_000)]);
    let b = p.add_media(vec![dc(0., 96_000), dc(-0.25, 96_000)]);
    let left = clip(a, 0, 2 * BEAT);
    let pair = serde_json::json!({"org.rizzdaw.crossfade.v1":left.id().to_string()});
    let right = clip(b, BEAT, 2 * BEAT)
        .with_passthrough(rizz_core::Passthrough::from_json(pair.to_string()));
    p.add_track(track(vec![left, right]));
    let (l, r) = render(p.compile(512), 333, 60_000);
    assert_eq!((l.clone(), r.clone()), render(p.compile(128), 128, 60_000));
    assert!(approx(l[24_000], 0.5 * CENTRE, 1e-6));
    assert_eq!(r[24_000], 0.);
    assert!(approx(l[36_000], 0.25, 1e-6));
    assert!(approx(r[36_000], -0.125, 1e-6));
    assert_eq!(l[48_000], 0.);
    assert!(approx(r[48_000], -0.25 * CENTRE, 1e-6));
}

#[test]
fn stale_or_ambiguous_pair_does_not_blend() {
    for third in [false, true] {
        let mut p = Proj::new();
        let a = p.mono(dc(0.5, 96_000));
        let b = p.mono(dc(0.25, 96_000));
        let left = clip(a, 0, 2 * BEAT);
        let from = if third {
            left.id()
        } else {
            rizz_core::ClipId::new()
        };
        let pair = serde_json::json!({"org.rizzdaw.crossfade.v1":from.to_string()});
        let right = clip(b, BEAT, 2 * BEAT)
            .with_passthrough(rizz_core::Passthrough::from_json(pair.to_string()));
        let mut clips = vec![left, right];
        if third {
            clips.push(clip(a, BEAT + 480, BEAT));
        }
        p.add_track(hard_left(track(clips)));
        let (l, _) = render(p.compile(512), 512, 32_000);
        assert_eq!(l[24_000], 0.25);
    }
}

/// Mono → both channels; stereo L→L, R→R; >2 channels: 1 and 2 only, with
/// a warning.
#[test]
fn channel_mapping() {
    let mut p = Proj::new();
    let st = p.add_media(vec![dc(0.5, 10_000), dc(-0.25, 10_000)]);
    p.add_track(track(vec![clip(st, 0, BEAT / 4)]));
    let plan = p.compile(512);
    assert!(plan.report().is_clean(), "{}", plan.report());
    let (l, r) = render(plan, 512, 1000);
    assert!(approx(l[10], 0.5 * CENTRE, 1e-6));
    assert!(approx(r[10], -0.25 * CENTRE, 1e-6));

    let mut p = Proj::new();
    let three = p.add_media(vec![dc(0.5, 10_000), dc(0.25, 10_000), dc(0.9, 10_000)]);
    p.add_track(track(vec![clip(three, 0, BEAT / 4)]));
    let plan = p.compile(512);
    assert!(
        plan.report()
            .warnings
            .iter()
            .any(|w| w.kind == CompileIssueKind::ExtraChannelsIgnored)
    );
    let (l, r) = render(plan, 512, 1000);
    assert!(approx(l[10], 0.5 * CENTRE, 1e-6));
    assert!(approx(r[10], 0.25 * CENTRE, 1e-6));
}

/// `source_offset` is at the media's native rate; compile converts it to
/// the engine rate (integrator decision).
#[test]
fn source_offset_converted_from_native_rate() {
    let mut p = Proj::new();
    // Engine-rate buffer: value = index / 2^17 (exact in f32).
    let ramp: Vec<f32> = (0..96_000).map(|k| k as f32 / 131_072.0).collect();
    // Declared at 24 kHz native: 48,000 native frames = 2 s.
    let m = p.add_media_native(vec![ramp], 24_000, 48_000);
    let c = clip(m, 0, BEAT)
        .with_source_offset(Samples(12_000))
        .unwrap(); // 0.5 s
    p.add_track(hard_left(track(vec![c])));
    let (l, _) = render(p.compile(512), 512, 100);
    assert_eq!(l[0], 24_000.0 / 131_072.0);
    assert_eq!(l[7], 24_007.0 / 131_072.0);
}

#[test]
fn source_range_clamped_to_media_with_warning() {
    let mut p = Proj::new();
    let m = p.mono(dc(0.5, 1000));
    // 1 beat = 24,000 samples but media has 1,000 frames.
    p.add_track(hard_left(track(vec![clip(m, 0, BEAT)])));
    let plan = p.compile(512);
    assert!(
        plan.report()
            .warnings
            .iter()
            .any(|w| w.kind == CompileIssueKind::SourceClamped)
    );
    let (l, _) = render(plan, 512, 2000);
    assert_eq!(l[999], 0.5);
    assert_eq!(l[1000], 0.0);
}

#[test]
fn repeated_bars_round_at_absolute_boundaries_without_source_warnings() {
    // 48 kHz × 240 / 124 = 92,903.226 frames. Bar three spans
    // [185,806, 278,710), one frame longer than the printed bar.
    let mut p = Proj::new();
    p.doc = p.doc.with_tempo(TempoBpm::new(124.0).unwrap());
    let m = p.mono(dc(0.5, 92_903));
    let bars = (0..4).map(|i| clip(m, i * BAR, BAR)).collect();
    p.add_track(hard_left(track(bars)));
    let plan = p.compile(512);
    assert!(plan.report().is_clean(), "{}", plan.report());
    let (l, _) = render(plan, 512, 278_711);
    assert_eq!(&l[278_708..], &[0.5, 0.0, 0.5]);

    // At 123 BPM bar two spans [93,659, 187,317), one frame shorter.
    let mut p = Proj::new();
    p.doc = p.doc.with_tempo(TempoBpm::new(123.0).unwrap());
    let m = p.mono(dc(0.5, 93_659));
    p.add_track(hard_left(track(vec![clip(m, BAR, BAR)])));
    let plan = p.compile(512);
    assert!(plan.report().is_clean(), "{}", plan.report());
    let (l, _) = render(plan, 512, 187_318);
    assert_eq!(&l[187_316..], &[0.5, 0.0]);
}

#[test]
fn repeated_bars_still_warn_for_real_source_shortages() {
    let mut p = Proj::new();
    p.doc = p.doc.with_tempo(TempoBpm::new(124.0).unwrap());
    let short = p.mono(dc(0.5, 92_902));
    let truncated = p.add_media_native(vec![dc(0.5, 92_903)], SR, 92_904);
    p.add_track(track(vec![
        clip(short, 0, BAR),       // One frame short, no rounding difference.
        clip(short, 2 * BAR, BAR), // Two frames short, only one due to rounding.
    ]));
    p.add_track(track(vec![clip(truncated, 2 * BAR, BAR)]));
    let plan = p.compile(512);
    let warnings = &plan.report().warnings;
    let count = |kind| warnings.iter().filter(|w| w.kind == kind).count();
    assert_eq!(count(CompileIssueKind::Validation), 2);
    assert_eq!(count(CompileIssueKind::SourceClamped), 3);
}

#[test]
fn missing_media_is_silent_with_warning() {
    let mut p = Proj::new();
    let m = p.mono(dc(0.5, 1000));
    p.media.buffers.clear(); // not decoded yet
    p.add_track(track(vec![clip(m, 0, BEAT)]));
    let plan = p.compile(512);
    assert!(
        plan.report()
            .warnings
            .iter()
            .any(|w| w.kind == CompileIssueKind::MediaUnavailable)
    );
    let (l, r) = render(plan, 512, 2000);
    assert!(nonzero(&l).is_empty() && nonzero(&r).is_empty());
}

/// R-ENG-02: DC 1.0 media with a 1-beat linear fade-in → the midpoint of the
/// fade is 0.5 ± 1e-4.
#[test]
fn linear_fade_in_midpoint_is_half() {
    let mut p = Proj::new();
    let m = p.mono(dc(1.0, 200_000));
    let c = clip(m, 0, 4 * BEAT)
        .with_fades(Ticks(BEAT), Ticks(0), FadeShape::Linear)
        .unwrap();
    p.add_track(hard_left(track(vec![c])));
    let (l, _) = render(p.compile(512), 512, 48_000);
    assert!(approx(l[12_000], 0.5, 1e-4), "{}", l[12_000]);
    assert_eq!(l[0], 0.0);
    assert_eq!(l[24_000], 1.0);
}

#[test]
fn equal_power_and_linear_fade_out_shapes() {
    let mut p = Proj::new();
    let m = p.mono(dc(1.0, 200_000));
    let ep = clip(m, 0, 4 * BEAT)
        .with_fades(Ticks(BEAT), Ticks(BEAT), FadeShape::EqualPower)
        .unwrap();
    p.add_track(hard_left(track(vec![ep])));
    let (l, _) = render(p.compile(512), 512, 96_000);
    // Fade in: sin(x·π/2) at x = 0.5.
    assert!(approx(l[12_000], (std::f32::consts::FRAC_PI_4).sin(), 1e-4));
    // Fade out over the last beat (samples 72,000..96,000): cos(x·π/2).
    assert!(approx(l[72_000], 1.0, 1e-6));
    assert!(approx(l[84_000], (std::f32::consts::FRAC_PI_4).cos(), 1e-4));
    assert!(l[95_999] < 1e-3);

    let mut p = Proj::new();
    let m = p.mono(dc(1.0, 200_000));
    let lin = clip(m, 0, 4 * BEAT)
        .with_fades(Ticks(0), Ticks(BEAT), FadeShape::Linear)
        .unwrap();
    p.add_track(hard_left(track(vec![lin])));
    let (l, _) = render(p.compile(512), 512, 96_000);
    assert!(approx(l[84_000], 0.5, 1e-4));
}

/// Clip gain is `10^(dB/20)`; `-inf` dB is silence.
#[test]
fn clip_gain_linear_multiplier() {
    let mut p = Proj::new();
    let m = p.mono(dc(0.5, 10_000));
    p.add_track(hard_left(track(vec![
        clip(m, 0, BEAT / 4)
            .with_gain_db(Db::new(-6.0).unwrap())
            .unwrap(),
    ])));
    let (l, _) = render(p.compile(512), 512, 100);
    assert!(approx(l[5], 0.5 * 10f32.powf(-6.0 / 20.0), 1e-6));

    let mut p = Proj::new();
    let m = p.mono(dc(0.5, 10_000));
    p.add_track(hard_left(track(vec![
        clip(m, 0, BEAT / 4).with_gain_db(Db::NEG_INF).unwrap(),
    ])));
    let (l, _) = render(p.compile(512), 512, 100);
    assert!(nonzero(&l).is_empty());
}
