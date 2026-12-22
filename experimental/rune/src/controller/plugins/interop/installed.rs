// Installed effects have no fixture transfer function. Qualify an external-key
// compressor by comparing matched renders, not by comparing state hashes.
use super::*;
use rizz_engine::{
    automation::{Lane, Lanes, Parameter, Point, Shape},
    mix::v2::{DeviceKey, Patch, Tap},
};

mod clap {
    include!("clap.rs");
}

fn state_control(text: &str, automated: u32) -> Result<(u32, f64)> {
    let (id, value) = text.split_once('=').context("Expected ParamID=position")?;
    let id = parameter_id(id)?;
    let value = value.parse::<f64>()?;
    ensure!(
        id != automated && (0.0..=1.0).contains(&value),
        "Choose a separate state parameter and a finite normalized value"
    );
    Ok((id, value))
}

fn tone(path: &Path, rate: u32, frames: u32, hz: f64, peak: f64) -> Result<()> {
    let mut wav = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )?;
    let step = std::f64::consts::TAU * hz / f64::from(rate);
    for i in 0..frames {
        let sample = (peak * (step * f64::from(i)).sin()) as f32;
        wav.write_sample(sample)?;
        wav.write_sample(sample)?;
    }
    wav.finalize()?;
    Ok(())
}

// Two stereo RMS windows, 1–1.25 s and 3–3.25 s, well inside each plateau.
fn levels(ctl: &Controller, label: &str) -> Result<[f64; 2]> {
    let rate = ctl.render_rate();
    let mut wav = hound::WavReader::open(ctl.export_wav()?)?;
    assert_eq!(wav.spec().channels, 2);
    assert_eq!(wav.spec().sample_rate, rate);
    assert_eq!(wav.duration(), 4 * rate);
    measure(
        rate,
        label,
        wav.samples::<f32>().map(|s| s.map_err(Into::into)),
    )
}

fn measure(rate: u32, label: &str, samples: impl Iterator<Item = Result<f32>>) -> Result<[f64; 2]> {
    let mut power = [0.; 2];
    let second = rate as usize;
    let window = second..second + second / 4;
    let mut count = 0;
    for (i, sample) in samples.enumerate() {
        ensure!(i < 8 * second, "{label}: too many samples");
        count += 1;
        let sample = f64::from(sample?);
        ensure!(sample.is_finite(), "{label}: non-finite output");
        let frame = i / 2;
        if window.contains(&(frame % (2 * second))) {
            power[frame / (2 * second)] += sample * sample;
        }
    }
    ensure!(count == 8 * second, "{label}: incomplete stereo render");
    let db = power.map(|p| 10. * (p / f64::from(2 * (rate / 4))).log10());
    eprintln!("{label}: early {:.3}, late {:.3} dBFS", db[0], db[1]);
    ensure!(
        db.iter().all(|v| (-90.0..0.0).contains(v)),
        "{label}: silent or excessive RMS"
    );
    Ok(db)
}

fn matches_reference(actual: f64, reference: f64) -> Result<()> {
    ensure!(
        (actual - reference).abs() <= 0.2,
        "Expected {reference:.3} ± 0.2 dBFS, measured {actual:.3}"
    );
    Ok(())
}

fn check_contrast(dry: [f64; 2], stepped: [f64; 2]) -> Result<()> {
    // A can be unity and B can exactly compensate the late ducking. Then
    // a renderer stuck in bypass would also pass the stepped comparison.
    ensure!(
        (0..2).any(|i| (stepped[i] - dry[i]).abs() >= 1.),
        "Choose A or B to make the stepped render differ from dry by ≥1 dB"
    );
    Ok(())
}

fn check_sources(post: [f64; 2], early: [f64; 2], late: [f64; 2]) -> Result<()> {
    ensure!(
        post[0] - early[0] >= 1. && post[1] - late[1] >= 1.,
        "Expected ≥1 dB of ducking to follow the selected pre-fader source"
    );
    matches_reference(early[1], post[1]).context("Early key did not release")?;
    matches_reference(late[0], post[0]).context("Late key affected the early window")
}

#[test]
fn rejects_ambiguous_controls_and_nonselective_ducking() {
    for invalid in ["", "5=0", "4294967295=0", "9=NaN", "9=-0.1", "9=1.1"] {
        assert!(state_control(invalid, 5).is_err());
    }
    let post = [-20., -20.];
    let early = [-23., -20.];
    let late = [-20., -23.];
    assert!(check_sources(post, early, late).is_ok());
    assert!(check_sources(post, late, early).is_err());
    assert!(check_sources(post, post, post).is_err());
    assert!(check_sources(post, [-23.; 2], [-23.; 2]).is_err());
    assert!(check_contrast(post, [-20.1, -19.9]).is_err());
    assert!(check_contrast(post, early).is_ok());
    assert!(check_contrast(post, late).is_ok());
}

#[test]
#[ignore = "requires a trusted installed VST3 compressor, explicit aux width and two safe controls"]
fn installed_vst3_aux_input_journey() -> Result<()> {
    // Validate the additional opt-in before even scanning the explicit module.
    ensure!(
        env::var_os("RIZZ_MAIN_ONLY").is_none(),
        "Unset RIZZ_MAIN_ONLY"
    );
    let width = env::var("RIZZ_TEST_VST3_AUX_WIDTH")
        .context("RIZZ_TEST_VST3_AUX_WIDTH")?
        .parse::<usize>()?;
    ensure!(matches!(width, 1 | 2), "Expected auxiliary width 1 or 2");
    let (param, [a, b]) = parameter_probe()?;
    let (marker, position) = state_control(
        &env::var("RIZZ_TEST_VST3_AUX_STATE").context("RIZZ_TEST_VST3_AUX_STATE")?,
        param,
    )?;
    let (cache, plugin) = scan_effect()?;
    aux_journey(cache, plugin, width, (param, [a, b]), (marker, position))
}

fn aux_journey(
    cache: ScanCache,
    plugin: String,
    width: usize,
    (param, [a, b]): (u32, [f64; 2]),
    (marker, position): (u32, f64),
) -> Result<()> {
    let path = env::temp_dir().join(format!("rune-installed-{}", Id::new()));
    fs::create_dir(&path)?;
    let root = Dir(path);
    let project = Controller::create(&root.0.join("Sidechain.rizz"))?;
    let mut ctl = Controller::open(&project, true)?;
    ctl.set_tempo(120.)?;
    let rate = ctl.render_rate();
    let main = root.0.join("main.wav");
    let key = root.0.join("key.wav");
    tone(&main, rate, 4 * rate, 440., 0.125)?;
    tone(&key, rate, 3 * rate / 2, 220., 0.8)?;
    let owner = ctl.project().tracks()[0].id();
    ctl.import_audio(&main, owner, 0)?;
    // Same label, different IDs. No key tone should reach the mix directly.
    let early = ctl.add_track("Key")?;
    let late = ctl.add_track("Key")?;
    for (source, tick) in [(early, 0), (late, 3840)] {
        ctl.import_audio(&key, source, tick)?;
        ctl.set_mute(source, true)?;
    }

    let dry = levels(&ctl, "No insert")?;
    ctl.adopt_scan(cache.clone());
    let target = DeviceTarget::Track(owner);
    let device = ctl.add_effect(target, &plugin)?;
    settle(&mut ctl)?;
    let (instance, initial) = binding(ctl.project(), device, &plugin)?;
    let address = (owner, device, instance);
    let route = |ctl: &mut Controller, source, tap| {
        ctl.set_effect_key(
            ctl.document_revision(),
            owner,
            device,
            instance,
            Some(source),
            tap,
        )
    };
    let active = |ctl: &mut Controller, keyed| -> Result<()> {
        settle(ctl)?;
        assert_eq!(ctl.effect_key_width(instance), Some(width));
        assert_eq!(
            ctl.audio.plugins.host.keyed_activation(instance),
            Some(keyed)
        );
        Ok(())
    };
    let control = |ctl: &Controller| -> Result<GenericParam> {
        ctl.plugin_automation_params(address)?
            .into_iter()
            .find(|p| p.info.id == param)
            .context("Expected a live continuous automatable effect parameter")
    };
    let state = |ctl: &Controller| -> Result<()> {
        ensure!(
            (read_control(ctl, instance, marker, true)? - position).abs() <= EPS,
            "State control {marker} did not recall {position}"
        );
        Ok(())
    };
    active(&mut ctl, false)?;
    route(&mut ctl, late, Tap::PreFader)?;
    active(&mut ctl, true)?;
    let old = read(&ctl, instance, param)?;
    ensure!(
        (old - a).abs() > 2. * EPS && (old - b).abs() > 2. * EPS,
        "Choose non-default automation values"
    );
    ensure!(
        (read_control(&ctl, instance, marker, true)? - position).abs() > 2. * EPS,
        "Choose a non-default state control position"
    );
    control(&ctl)?;
    ctl.play()?;
    ctl.set_effect_param(target, device, marker, position)?;
    active(&mut ctl, true)?;
    ctl.stop()?;
    active(&mut ctl, true)?;
    // Calibrate both positions without any automation, leaving the live knob
    // at B. Ignoring the first point or the later step must both fail.
    let manual = |ctl: &mut Controller, value, label: &str| -> Result<([f64; 2], f64)> {
        ctl.play()?;
        ctl.set_effect_param(target, device, param, value)?;
        active(ctl, true)?;
        ctl.stop()?;
        active(ctl, true)?;
        state(ctl)?;
        expect(ctl, instance, param, value)?;
        // The knob accepts normalized positions, but a CLAP automation lane
        // carries the actual plain value (for example -6 dB, not 0.25).
        let plain = control(ctl)?.value.context("Missing plain gain readback")?;
        Ok((levels(ctl, label)?, plain))
    };
    let (fixed_a, plain_a) = manual(&mut ctl, a, "Late key, manual A")?;
    let (fixed_b, plain_b) = manual(&mut ctl, b, "Late key, manual B")?;
    check_contrast(dry, [fixed_a[0], fixed_b[1]])?;
    ensure!(
        (0..2).all(|i| (fixed_a[i] - fixed_b[i]).abs() >= 1.),
        "Choose gain positions that differ by ≥1 dB in both windows"
    );

    let lane = Lane {
        device,
        parameter: Parameter::Plugin {
            plugin_id: plugin.clone(),
            id: param,
        },
        points: vec![
            Point {
                tick: 0,
                value: plain_a,
                shape: Shape::Step,
            },
            Point {
                tick: 3840,
                value: plain_b,
                shape: Shape::Step,
            },
        ],
    };
    let insert = |ctl: &mut Controller, point| -> Result<()> {
        let snapshot = ctl.project().clone();
        let row = control(ctl)?;
        ctl.edit_plugin_automation(
            &snapshot,
            ctl.document_revision(),
            address,
            &row,
            None,
            Some(point),
        )?;
        active(ctl, true)
    };
    insert(&mut ctl, lane.points[0])?;
    let second = levels(&ctl, "Late key, constant A")?;
    matches_reference(second[0], fixed_a[0])?;
    matches_reference(second[1], fixed_a[1])?;
    route(&mut ctl, early, Tap::PreFader)?;
    active(&mut ctl, true)?;
    let first = levels(&ctl, "Early key, constant A")?;
    route(&mut ctl, early, Tap::PostFader)?;
    active(&mut ctl, true)?;
    let post = levels(&ctl, "Muted post-fader, constant A")?;
    check_sources(post, first, second)?;

    route(&mut ctl, late, Tap::PreFader)?;
    active(&mut ctl, true)?;
    insert(&mut ctl, lane.points[1])?;
    let check_document = |ctl: &Controller| -> Result<()> {
        let track = ctl.project().track(owner).context("Missing effect owner")?;
        assert_eq!(
            Patch::read(track).map_err(anyhow::Error::msg)?.device_keys,
            [DeviceKey {
                device,
                source: late,
                tap: Tap::PreFader
            }]
        );
        assert_eq!(
            Lanes::read(track)
                .map_err(anyhow::Error::msg)?
                .lanes
                .as_slice(),
            std::slice::from_ref(&lane)
        );
        Ok(())
    };
    let verify = |ctl: &mut Controller, label: &str| -> Result<()> {
        active(ctl, true)?;
        check_document(ctl)?;
        assert_eq!(binding(ctl.project(), device, &plugin)?.0, instance);
        state(ctl)?;
        let row = control(ctl)?;
        let ids = ctl.plugin_automation_ids(instance, std::slice::from_ref(&row));
        assert_eq!(ids, [param]);
        assert_eq!(ctl.plugin_automation_lane(address, &row)?, lane);
        let stepped = levels(ctl, label)?;
        matches_reference(stepped[0], fixed_a[0]).context("Missing initial automation value A")?;
        matches_reference(stepped[1], fixed_b[1]).context("Missing step to B")
    };
    verify(&mut ctl, "Late key, A → B")?;
    route(&mut ctl, late, Tap::PostFader)?;
    active(&mut ctl, true)?;
    let muted = levels(&ctl, "Muted post-fader, A → B")?;
    matches_reference(muted[0], fixed_a[0])?;
    ensure!(muted[1] - fixed_b[1] >= 1., "Expected late ducking at B");
    assert!(ctl.undo()?);
    verify(&mut ctl, "Undo tap change")?;
    let saved = ctl.save_copy()?;
    drop(ctl);

    if !plugin.starts_with("vst3:") {
        let expected = [fixed_a[0], fixed_b[1]];
        for (tap, reference) in [(Tap::PreFader, expected), (Tap::PostFader, muted)] {
            clap::live(&saved, &cache, address, late, tap, reference)?;
        }
    }

    let mut ctl = Controller::open_preserving(&saved, true)?;
    let offline = ctl.project().clone();
    check_document(&ctl)?;
    let (saved_instance, blob) = binding(&offline, device, &plugin)?;
    assert_eq!(saved_instance, instance);
    assert_ne!(blob, initial);
    assert_eq!(ctl.offline_inserts(), 1);
    assert!(ctl.activate_effect(device).is_err());
    assert!(ctl.export_wav().is_err());
    assert!(ctl.plugin_automation_params(address).is_err());
    assert!(route(&mut ctl, early, Tap::PostFader).is_err());
    assert!(Arc::ptr_eq(&offline, ctl.project()));
    let mut ctl = reopen_bypassed(ctl, owner, device)?;
    check_document(&ctl)?;
    ctl.adopt_scan(cache);
    assert!(!ctl.plugin_live(instance));
    assert!(ctl.export_wav().is_err());
    ctl.activate_effect(device)?;
    let bypassed = |ctl: &mut Controller, label: &str| -> Result<()> {
        active(ctl, true)?;
        check_document(ctl)?;
        state(ctl)?;
        let snapshot = ctl.project().clone();
        let revision = ctl.document_revision();
        assert!(ctl.set_effect_param(target, device, param, a).is_err());
        assert!(ctl.plugin_automation_params(address).is_err());
        let rows = ctl.effect_params(instance)?;
        assert!(ctl.plugin_automation_ids(instance, &rows).is_empty());
        let row = rows
            .iter()
            .find(|p| p.info.id == param)
            .context("Missing gain in bypass")?;
        let step = Some(lane.points[1]);
        assert!(
            ctl.edit_plugin_automation(&snapshot, revision, address, row, step, None)
                .is_err()
        );
        assert!(Arc::ptr_eq(&snapshot, ctl.project()));
        assert_eq!(ctl.document_revision(), revision);
        let rendered = levels(ctl, label)?;
        matches_reference(rendered[0], dry[0]).context("Bypass changed the early window")?;
        matches_reference(rendered[1], dry[1]).context("Bypass changed the keyed window")
    };
    bypassed(&mut ctl, "Reopened and activated in bypass")?;
    ctl.change_effect(target, device, Some(true))?;
    verify(&mut ctl, "Re-enabled A → B")?;
    assert!(ctl.undo()?);
    bypassed(&mut ctl, "Undo enable")?;
    assert!(ctl.redo()?);
    verify(&mut ctl, "Redo enable")
}
