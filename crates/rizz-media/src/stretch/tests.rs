use super::*;

fn stereo(left: Vec<f32>) -> DecodedBuffer {
    let right = left.iter().map(|x| -x).collect();
    DecodedBuffer::new(vec![left, right], 48000).unwrap()
}

fn sine(i: usize, hz: f32) -> f32 {
    (std::f32::consts::TAU * hz * i as f32 / 48000.).sin() * 0.5
}

#[test]
fn duration_and_pitch_are_independent_and_channels_stay_linked() {
    let source = stereo((0..48000).map(|i| sine(i, 440.)).collect());
    for (length, semitones, cents, mode, hz) in [
        (24000, 0, 0, Mode::Beats, 440.),
        (96000, 0, 0, Mode::Tonal, 440.),
        (48000, 12, 0, Mode::Balanced, 880.),
        (48000, -12, 0, Mode::Balanced, 220.),
        (72000, 7, 0, Mode::Balanced, 659.26),
        (72000, 1, -50, Mode::Tonal, 452.89),
        (36000, 0, -50, Mode::Balanced, 427.47),
    ] {
        let params = Transform {
            semitones,
            cents,
            mode,
            ..Default::default()
        };
        let channels = process(&source, 0, 48000, length, &params).unwrap();
        assert_eq!(channels[0].len(), length);
        assert!(
            channels[0]
                .iter()
                .zip(&channels[1])
                .all(|(l, r)| (l + r).abs() < 1e-5)
        );
        let body = &channels[0][2400..length - 2400];
        let cycles = body.windows(2).filter(|w| w[0] <= 0. && w[1] > 0.).count();
        let frequency = cycles as f64 * 48000. / body.len() as f64;
        assert!(
            (frequency - hz).abs() < 3.,
            "{length}, {params:?}: {frequency} Hz"
        );
        assert!(body.iter().map(|x| x * x).sum::<f32>() / body.len() as f32 > 0.10);
    }
}

#[test]
fn markers_pin_attacks_and_reverse_stays_within_trim() {
    let mut data = vec![-1.; 50000];
    data[1000..49000].fill(0.);
    data[13000] = 0.25;
    data[37000] = 0.75;
    let source = stereo(data);
    let mut params = Transform {
        reverse: true,
        ..Default::default()
    };
    let out = process(&source, 1000, 48000, 48000, &params).unwrap();
    assert_eq!(out[0][11999], 0.75);
    assert_eq!(out[0][35999], 0.25);
    params.reverse = false;
    params.markers = vec![
        Marker {
            source: 250,
            destination: 500,
        },
        Marker {
            source: 750,
            destination: 800,
        },
    ];
    let out = process(&source, 1000, 48000, 60000, &params).unwrap();
    assert_eq!(out[0][30000], 0.25);
    assert_eq!(out[0][48000], 0.75);
    assert!(out[0].iter().all(|&x| x >= 0.));
    params.markers[1].destination = 499;
    assert!(process(&source, 1000, 48000, 60000, &params).is_err());
}

#[test]
fn invalid_and_extreme_inputs_are_bounded() {
    let source = stereo(vec![0.; 100]);
    let params = Transform {
        semitones: 12,
        cents: 99,
        ..Default::default()
    };
    assert_eq!(process(&source, 99, 16, 17, &params).unwrap()[0], [0.; 17]);
    assert!(process(&source, usize::MAX, 100, 100, &params).is_err());
    assert!(process(&source, 0, 100, usize::MAX, &params).is_err());
    assert!(process(&stereo(vec![f32::NAN; 20]), 0, 20, 20, &params).is_err());
}

#[test]
fn estimates_pulse_and_major_minor_and_abstains_on_silence() {
    let mut clicks = vec![0.; 192000];
    for i in (0..192000).step_by(24000) {
        clicks[i] = 1.;
    }
    assert_eq!(estimate(&stereo(clicks), 0, 192000).bpm, Some(120.));
    for (notes, name) in [
        ([261.63, 329.63, 392.], "C major"),
        ([220., 261.63, 329.63], "A minor"),
    ] {
        let chord = stereo(
            (0..48000)
                .map(|i| notes.iter().map(|&hz| sine(i, hz)).sum())
                .collect(),
        );
        assert_eq!(estimate(&chord, 0, 48000).key.as_deref(), Some(name));
    }
    assert_eq!(
        estimate(&stereo(vec![0.; 192000]), 0, 192000),
        Estimate::default()
    );
}
