use super::{Signal, Tap, review};
use crate::{DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, compile};
use rizz_core::{Document, MediaRef, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId};
use std::{f64::consts::TAU, sync::Arc};

const A: TrackId = TrackId::from_u128(1);
const B: TrackId = TrackId::from_u128(2);
const REV: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct NoMedia;
impl MediaProvider for NoMedia {
    fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
        None
    }
}

fn project() -> Document {
    Document::new(ProjectMeta::new(
        ProjectId::from_u128(3),
        "Test",
        "2026-01-01T00:00:00Z",
        "1",
    ))
    .with_track(Arc::new(Track::new(A, "a", Rgb::new(1, 2, 3))))
    .with_track(Arc::new(Track::new(B, "b", Rgb::new(4, 5, 6))))
}

fn tone(frames: usize, hz: f64, gain: f64) -> Vec<f32> {
    (0..frames)
        .map(|i| (gain * (TAU * i as f64 * hz / 48000.).sin()) as f32)
        .collect()
}

#[test]
fn coincident_tones_survive_polarity_but_alternation_is_not_overlap() {
    let doc = project();
    let plan = compile(
        &doc,
        &NoMedia,
        &DspProcessorFactory,
        &NoPlugins,
        EngineConfig::default(),
    )
    .unwrap();
    // 6,400 frames, 25 frames/tick, 9 complete windows; bin 40 = 937.5 Hz.
    let mut a = tone(6400, 937.5, 0.5);
    let mut b = a.clone();
    let compare = |a: &[f32], b: &[f32]| {
        let opposite: Vec<_> = a.iter().map(|v| -v).collect();
        let signals = [
            Signal {
                tap: Tap::IndependentDry(A),
                left: a,
                right: Some(&opposite),
            },
            Signal {
                tap: Tap::IndependentDry(B),
                left: b,
                right: None,
            },
        ];
        let r = review(
            REV,
            &doc,
            &plan,
            Ticks(960)..Ticks(1216),
            &signals,
            &[],
            || false,
        )
        .unwrap();
        assert_eq!(r.spectral.windows, 9);
        assert_eq!(r.spectral.covered_frames, 6144);
        r.spectral.pairs.into_iter().next().unwrap()
    };
    let pair = compare(&a, &b);
    assert_eq!(pair.shared_windows, 9);
    let band = &pair.strongest[0];
    assert_eq!(band.hz, 937.5);
    // A periodic Hann puts 2/3 of sine power in the central bin. Stereo sums.
    assert!((band.power_a - 1. / 6.).abs() < 1e-7);
    assert!((band.power_b - 1. / 12.).abs() < 1e-7);
    assert!((24000..=28096).contains(&band.start_frame));
    assert_eq!(compare(&a, &tone(6400, 3000., 0.5)).shared_windows, 0);
    a[3200..].fill(0.);
    b[..3200].fill(0.);
    let separated = compare(&a, &b);
    assert_eq!(separated.coincident_windows, 0);
    assert!(separated.strongest.is_empty());
}
