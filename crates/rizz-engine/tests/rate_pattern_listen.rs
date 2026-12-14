//! M7 → V4 → amplitude modulation → listen spectral frames → A3.
mod common;
use rizz_dsp::forge::Seed;
use rizz_dsp::motion::{
    division::{Division, Feel},
    lfo::{Clock, Frame, Lfo, LfoParams, Modulator, Origin, Rate, Shape},
    rate_pattern::{PatternStep, RatePattern, StepRate},
};
use rizz_engine::analysis::{spectral, wobble};
use std::f64::consts::TAU;

const SR: u32 = 48000;

#[test]
fn reopened_track_seeks_into_triplet_and_holds_fractional_endpoint() {
    use rizz_core::{BuiltinKind, Passthrough, TempoBpm};
    use rizz_engine::modulators::{KEY, rate_pattern, read};
    use rizz_persist::{Extensions, NoCodec, SaveOptions, open_project, save_atomic};
    use serde_json::{Value, json};
    use std::sync::Arc;

    for mode in ["reset", "continuous"] {
        let mut p = common::Proj::new();
        p.doc = p.doc.with_tempo(TempoBpm::new(140.).unwrap());
        let filter = common::builtin(BuiltinKind::Filter);
        let mut steps: Vec<_> = ["1/4", "1/8", "1/8T", "1/16"]
            .map(|rate| json!({"length":"1/4","rate":rate}))
            .into();
        steps.push(json!({"length":"1/16","rate":"1/4"}));
        steps.push(json!({"length":"1/4","rate":"hold"}));
        let wire = json!({(KEY):{"version":1,"modulators":[{"slot":1,
            "source":{"type":"lfo","sync":"1/4","retrigger":"transport","shape":"sine","pattern":{"mode":mode,"steps":steps}},
            "targets":[{"device":filter.id(),"param":"freq_hz","depth":0.5,"polarity":"bipolar"}]}]}});
        let id = p.add_track(
            common::track(vec![])
                .with_devices(vec![Arc::new(filter)])
                .with_passthrough(Passthrough::from_json(wire.to_string())),
        );
        let path = std::env::temp_dir().join(format!("m7-{id}.rizz"));
        save_atomic(
            &path,
            &p.doc,
            &Extensions::default(),
            &NoCodec,
            &SaveOptions::default(),
        )
        .unwrap();
        let doc = open_project(&path, &NoCodec).unwrap().document;
        let track = doc.track(id).unwrap();
        assert!(read(track).unwrap().is_some());
        let data: Value = serde_json::from_str(track.passthrough().as_json().unwrap()).unwrap();
        let pattern =
            rate_pattern(&data[KEY]["modulators"][0]["source"]["pattern"], "pattern").unwrap();
        let params = LfoParams {
            shape: Shape::Sine,
            rate: Rate::Sync(Division::new(4, Feel::Straight).unwrap()),
            fine: 1.,
            phase_deg: 0.,
            origin: Origin::Transport,
            delay_bars: 0.,
            fade_bars: 0.,
            bipolar: true,
            width: 0.5,
            steps: [(0., 0.); 32],
            count: 2,
        };
        let at = |tick: i32| {
            let mut c = Clock {
                tick: f64::from(tick),
                frame: None,
                bpm: doc.tempo().get(),
                voice_start: 0,
                seed: Seed {
                    note_tick: 0,
                    key: 60,
                },
                pattern: None,
            };
            let phase = pattern.phase(c, &params);
            c.pattern = Some(phase);
            (phase.cycle, phase.fraction, Lfo::value(c, &params))
        };
        let seek = at(2000);
        assert_eq!(seek, (if mode == "reset" { 0 } else { 3 }, 0.25, 1.));
        let line: Vec<_> = (0..5040).map(at).collect();
        assert_eq!(line[2000], seek);
        assert_eq!(line[4080].1, 0.25);
        assert!(line[4080..].iter().all(|x| *x == line[4080]));
        assert_eq!(at(5040).1, if mode == "reset" { 0. } else { 0.25 });
    }
}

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
