//! M7 → V4 → amplitude modulation → listen spectral frames → A3.
use rizz_dsp::forge::Seed;
use rizz_dsp::motion::{
    division::{Division, Feel},
    lfo::{Clock, Frame, Lfo, LfoParams, Modulator, Origin, Rate, Shape},
    rate_pattern::{PatternStep, RatePattern, StepRate},
};
use rizz_engine::analysis::{spectral, wobble};
use std::f64::consts::TAU;

const SR: u32 = 48000;

fn render(bpm: f64, start: usize, end: usize, chunk: usize) -> Vec<f64> {
    let straight = |n| Division::new(n, Feel::Straight).unwrap();
    let beat = straight(4);
    let steps = [
        beat,
        straight(8),
        Division::new(8, Feel::Triplet).unwrap(),
        straight(16),
    ]
    .map(|d| PatternStep::new(beat, StepRate::Sync(d)));
    let pattern = RatePattern::new(&steps).unwrap();
    let params = LfoParams {
        shape: Shape::Sine,
        rate: Rate::Sync(beat),
        fine: 1.,
        phase_deg: 90.,
        origin: Origin::Transport,
        delay_bars: 0.,
        fade_bars: 0.,
        bipolar: true,
        width: 0.5,
        steps: [(0., 0.); 32],
        count: 2,
    };
    let mut audio = vec![0.; end - start];
    for (block, samples) in audio.chunks_mut(chunk).enumerate() {
        let base = start + block * chunk;
        for (i, x) in samples.iter_mut().enumerate() {
            let absolute = (base + i) as i64;
            let t = absolute as f64 / f64::from(SR);
            let mut clock = Clock {
                tick: t * bpm * 16.,
                frame: Some(Frame {
                    absolute,
                    sample_rate: SR,
                }),
                pattern: None,
                bpm,
                voice_start: 0,
                seed: Seed {
                    note_tick: 0,
                    key: 60,
                },
            };
            clock.pattern = Some(pattern.phase(clock, &params));
            let db = -12. + 6. * f64::from(Lfo::value(clock, &params));
            *x = (TAU * 750. * t).sin() * 10_f64.powf(db / 20.);
        }
    }
    audio
}

#[test]
fn listen_reads_each_beat_after_restart_and_seek() {
    for bpm in [140., 150.] {
        let edge = |beat: usize| (beat as f64 * 60. * f64::from(SR) / bpm).round() as usize;
        // Analyze the second bar with real audio either side for FFT windows.
        let end = edge(9);
        let audio = render(bpm, 0, end, end);
        for chunk in [64, 256, 480, 512, 4096] {
            assert_eq!(render(bpm, 0, end, chunk), audio);
            let seek = edge(6) + 137;
            assert_eq!(render(bpm, seek, end, chunk), audio[seek..]);
        }
        let report = spectral::analyze(&audio, SR, 0..end, Some(bpm)).unwrap();
        for (i, label) in ["1/4", "1/8", "1/8T", "1/16"].into_iter().enumerate() {
            let range = edge(4 + i)..edge(5 + i);
            let db: Vec<_> = report
                .frames
                .iter()
                .filter(|f| range.contains(&(f.at_sample as usize)))
                .map(|f| f.wobble_dbfs)
                .collect();
            let got = wobble::detect(&db, bpm);
            let expected = bpm * (i + 1) as f64 / 60.;
            assert_eq!(got.division, label, "{bpm}: {got:?}");
            assert!(
                (got.rate_hz.unwrap() / expected - 1.).abs() <= 0.03,
                "{bpm}: {got:?}"
            );
        }
    }
}
