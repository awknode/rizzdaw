use super::Rack;
use serde_json::json;

fn empty() -> Rack {
    Rack::preset("empty").unwrap()
}

#[test]
fn step_pan_and_pitch_are_local_to_the_hit() {
    let mut rack = empty();
    rack.resize(4, 16).unwrap();
    let pad = &mut rack.pads[0];
    pad.steps[0] = 110;
    pad.steps[8] = 110;
    pad.expression[0].pan[0] = -100;
    pad.expression[0].pitch[0] = 12;
    let audio = rack.render(120., 48000, None).unwrap();
    assert!(audio[..48000].iter().all(|f| f[1] == 0.));
    assert!(audio[..12000].iter().any(|f| f[0] != 0.));
    assert!(audio[12000..48000].iter().all(|f| f[0] == 0.));
    assert!(audio[60000..].iter().any(|f| f[1] != 0.));
}

#[test]
fn legacy_wire_format_stays_small_and_extended_controls_are_versioned() {
    let mut rack = empty();
    let steps = [0u8; 16];
    let pads = ["kick", "snare", "hat", "clap"]
        .map(|sound| json!({"sound":sound,"gain_db":0.0,"steps":steps}));
    assert_eq!(json!(rack), json!({"version":1,"swing":0,"pads":pads}));
    rack.pads[0].pan = 1;
    assert!(rack.validate().is_err());
    let mut rack = empty();
    assert!(rack.resize(17, 64).is_err());
    assert!(rack.resize(16, 48).is_err());
    rack.resize(16, 64).unwrap();
    assert_eq!(rack.bars(), 4);
    for pad in &mut rack.pads {
        pad.steps.fill(127);
        pad.extra.fill([127; 16]);
        for expr in &mut pad.expression {
            expr.shift.fill(-45);
            expr.ratchets.fill(4);
        }
    }
    let bytes = serde_json::to_vec(&rack).unwrap();
    assert!(bytes.len() < 65536);
    let restored: Rack = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(restored, rack);
    let frames = rack.render(999., 8000, None).unwrap();
    assert_eq!(frames.len(), 7688);
    assert!(frames.iter().flatten().all(|x| x.abs() < 1.));
    for (path, value) in [
        ("/length", 48),
        ("/humanize", 101),
        ("/pads/15/pan", -101),
        ("/pads/15/attack_ms", 201),
        ("/pads/15/decay_ms", 2001),
        ("/pads/15/cycle", 65),
        ("/pads/15/pitch", 13),
        ("/pads/15/extra/2/15", 128),
        ("/pads/15/expression/3/probability/15", 101),
        ("/pads/15/expression/3/shift/15", 46),
        ("/pads/15/expression/3/ratchets/15", 0),
    ] {
        let mut data = json!(rack);
        let (parent, key) = path.rsplit_once('/').unwrap();
        let target = data.pointer_mut(parent).unwrap();
        if let Ok(index) = key.parse::<usize>() {
            target[index] = json!(value);
        } else {
            target[key] = json!(value);
        }
        assert!(
            serde_json::from_value::<Rack>(data)
                .unwrap()
                .validate()
                .is_err(),
            "{path}"
        );
    }
}

#[test]
fn cycles_cross_bars_and_apply_chance_ratchets_and_offsets() {
    let mut rack = empty();
    rack.resize(16, 32).unwrap();
    let pad = &mut rack.pads[15];
    pad.sound = "slice:1".into();
    pad.cycle = 13;
    pad.steps[0] = 127;
    pad.steps[2] = 127;
    pad.expression[0].probability[0] = 0;
    pad.expression[0].shift[2] = -10;
    pad.expression[0].ratchets[2] = 2;
    rack.groove = super::Groove::Shuffle;
    let frames = rack.render(120., 8000, Some(&[[0.25; 2]; 16])).unwrap();
    assert_eq!(frames.len(), 32000);
    let onsets: Vec<_> = frames
        .iter()
        .enumerate()
        .filter_map(|(i, x)| (x[0] != 0.).then_some(i))
        .collect();
    assert_eq!(onsets, [1900, 2400, 15230, 15730, 27900, 28400]);
    rack.pads[15].expression[0].probability[2] = 0;
    assert!(!rack.active(15));
    assert!(rack.render(120., 8000, None).is_ok());
}

#[test]
fn repeatable_stems_preserve_random_draws_solo_and_mute() {
    let mut rack = Rack::default();
    rack.resize(8, 64).unwrap();
    rack.humanize = 100;
    rack.seed = u32::MAX;
    rack.pads[7].cycle = 1;
    rack.pads[7].steps[0] = 100;
    rack.pads[7].expression[0].probability[0] = 55;
    let stem = rack.stem(7).unwrap();
    assert!(rack.stem(8).is_err());
    let expected = stem.render(137., 8000, None).unwrap();
    assert!(expected.iter().any(|x| x[0] != 0.));
    rack.pads[7].solo = true;
    assert!(!rack.active(0));
    assert_eq!(rack.render(137., 8000, None).unwrap(), expected);
    rack.seed = 42;
    assert_ne!(rack.render(137., 8000, None).unwrap(), expected);
    rack.pads[7].mute = true;
    assert!(!rack.active(7));
    assert!(
        rack.render(137., 8000, None)
            .unwrap()
            .iter()
            .all(|x| *x == [0.; 2])
    );
}

#[test]
fn pitched_slice_audition_respects_pan_and_attack_decay() {
    let mut rack = empty();
    rack.resize(4, 16).unwrap();
    rack.pads[0].sound = "slice:1".into();
    rack.pads[0].pitch = 12;
    rack.pads[0].pan = -100;
    let sample = vec![[0.5; 2]; 16000];
    assert_eq!(rack.hit(0, 8000, Some(&sample)).unwrap().len(), 500);
    rack.pads[0].attack_ms = 10;
    rack.pads[0].decay_ms = 20;
    let hit = rack.hit(0, 8000, Some(&sample)).unwrap();
    assert_eq!(hit.len(), 240);
    assert_eq!(hit[40], [0.25, 0.]);
    assert_eq!(hit[80], [0.5, 0.]);
    assert_eq!(hit[160], [0.25, 0.]);
}

#[test]
fn presets_are_distinct_reproducible_bars() {
    assert_eq!(Rack::default(), Rack::preset("pulse").unwrap());
    let mut renders = Vec::new();
    for name in ["pulse", "breaks", "house", "empty"] {
        let rack = Rack::preset(name).unwrap();
        let bytes = serde_json::to_vec(&rack).unwrap();
        let restored: Rack = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(restored, rack);
        let bar = rack.render(120., 48_000, None).unwrap();
        assert_eq!(bar.len(), 96_000);
        assert_eq!(restored.render(120., 48_000, None).unwrap(), bar);
        assert_eq!(bar.iter().flatten().all(|&x| x == 0.), name == "empty");
        assert!(!renders.contains(&bar));
        renders.push(bar);
    }
    assert!(Rack::preset("unknown").is_err());
}

#[test]
fn swing_is_absolute_only_on_odd_steps_and_does_not_drift() {
    let mut rack = empty();
    rack.pads[0].sound = "slice:1".into();
    rack.pads[0].steps[1] = 127;
    rack.pads[0].steps[2] = 127;
    // One frame per slice gives an exact onset probe with no attack ramp.
    let sample = [[0.25; 2]; 16];
    let onsets = |rack: &Rack, bpm, rate| {
        let bar = rack.render(bpm, rate, Some(&sample)).unwrap();
        let hits = bar
            .iter()
            .enumerate()
            .filter_map(|(i, x)| (x[0] != 0.).then_some(i))
            .collect::<Vec<_>>();
        (bar.len(), hits)
    };
    assert_eq!(onsets(&rack, 120., 48000), (96000, vec![6000, 12000]));
    rack.swing = 60;
    assert_eq!(onsets(&rack, 120., 48000), (96000, vec![9600, 12000]));
    rack.pads[0].steps.rotate_right(13);
    assert_eq!(onsets(&rack, 137., 44100), (77255, vec![67599, 75324]));
}

#[test]
fn slices_preserve_stereo_gain_velocity_and_the_last_remainder() {
    let mut rack = empty();
    let mut pcm = vec![[0.; 2]; 1601];
    pcm[..100].fill([0.25, -0.5]);
    pcm[1500..].fill([-0.5, 0.125]);
    rack.pads[0].sound = "slice:1".into();
    rack.pads[1].sound = "slice:16".into();
    rack.pads[0].steps[0] = 127;
    rack.pads[1].steps[1] = 64;
    rack.pads[1].gain_db = -6.0;
    let last = rack.hit(1, 48000, Some(&pcm)).unwrap();
    assert_eq!(last.len(), 101);
    assert_eq!(last[0], [0.; 2]);
    assert_eq!(last[100], [0.; 2]);
    assert!((last[50][0] + 0.250594).abs() < 1e-6);
    let bar = rack.render(120., 48000, Some(&pcm)).unwrap();
    assert_eq!(bar[50], [0.25, -0.5]);
    assert!((bar[6050][0] + 0.126283).abs() < 1e-6);
    assert_eq!(bar[6050][1], -0.25 * bar[6050][0]);
    assert!(bar[6101..].iter().all(|&x| x == [0.; 2]));
}

#[test]
fn audition_matches_full_steps_and_velocity_changes_timbre() {
    let mut rack = empty();
    let mut signatures = Vec::new();
    for sound in ["kick", "snare", "clap", "hat", "perc"] {
        rack.pads[0].sound = sound.into();
        let hit = rack.hit(0, 48000, None).unwrap();
        assert!(hit.iter().any(|x| x[0].abs() > 0.15));
        assert!(!signatures.contains(&hit[..256].to_vec()));
        signatures.push(hit[..256].to_vec());
        rack.pads[0].steps[0] = 127;
        rack.pads[0].steps[8] = 32;
        let bar = rack.render(120., 48000, None).unwrap();
        assert_eq!(&bar[..hit.len()], hit);
        let soft = &bar[48000..48000 + hit.len()];
        let energy = |x: &[[f32; 2]]| x.iter().map(|f| f[0] * f[0]).sum::<f32>();
        assert!(energy(soft) > 0. && energy(soft) < energy(&hit) * 0.1);
        assert!(
            soft.iter()
                .zip(&hit)
                .any(|(a, b)| (a[0] * 127. / 32. - b[0]).abs() > 0.01)
        );
    }
}

#[test]
fn intense_overlaps_stay_finite_and_release_before_loop_boundary() {
    let mut rack = Rack {
        swing: 60,
        ..Rack::default()
    };
    for pad in &mut rack.pads {
        pad.steps.fill(127);
        pad.gain_db = 6.;
    }
    let bar = rack.render(999., 8000, None).unwrap();
    assert!(bar.iter().flatten().all(|x| x.abs() < 1.));
    assert_eq!(bar.first(), Some(&[0.; 2]));
    assert_eq!(bar.last(), Some(&[0.; 2]));
}

#[test]
fn rejects_invalid_drafts_and_bad_audio_before_use() {
    for key in ["version", "swing", "pads"] {
        let mut data = json!(empty());
        data[key] = match key {
            "version" => json!(2),
            "swing" => json!(61),
            _ => json!([]),
        };
        assert!(
            serde_json::from_value::<Rack>(data)
                .unwrap()
                .validate()
                .is_err()
        );
    }
    let mut data = json!(empty());
    data["pads"][0]["sample_path"] = json!("hidden.wav");
    assert!(serde_json::from_value::<Rack>(data).is_err());
    for invalid in ["slice:0", "slice:17", "slice:01", "slice:+1", "other"] {
        let mut rack = empty();
        rack.pads[0].sound = invalid.into();
        assert!(rack.validate().is_err());
    }
    for gain in [f32::NAN, -60.1, 6.1] {
        let mut rack = empty();
        rack.pads[0].gain_db = gain;
        assert!(rack.validate().is_err());
    }
    assert!(empty().render(f64::NAN, 48000, None).is_err());
    assert!(empty().hit(4, 48000, None).is_err());
    assert!(empty().hit(0, u32::MAX, None).is_err());
    let mut rack = empty();
    rack.pads[0].steps[0] = 128;
    assert!(rack.validate().is_err());
    rack.pads[0].steps[0] = 127;
    rack.pads[0].sound = "slice:3".into();
    assert!(rack.render(120., 48000, None).is_err());
    assert!(rack.hit(0, 48000, Some(&[[0.; 2]; 15])).is_err());
    assert!(rack.hit(0, 48000, Some(&[[f32::NAN; 2]; 16])).is_err());
}
