// Included in plugins::tests::interop to share Dir and the real poll/settle loop.
// Opt in only for a trusted, independently installed native effect: scan_one
// and activation execute the module in this test process. No system cache,
// native editor, installation changes, or binary copies are required.
//
// RIZZ_TEST_VST3_EFFECT: absolute native module file, not the bundle directory.
// RIZZ_TEST_VST3_CLASS_ID: exact vst3:<hex> ID if multiple effects are present.
// RIZZ_TEST_VST3_PARAM_ID: decimal VST3 ParamID (never an enumeration index).
// RIZZ_TEST_VST3_VALUES: two safe, distinct, non-default normalized positions
// separated by a comma. Choose a continuous, persistent knob, not a switch,
// program, meter or tempo-dependent control. The generic API cannot identify
// every multistep VST3 parameter. Quantization outside EPS fails the probe.
use super::*;
use std::env;

mod detector {
    include!("interop/detector.rs");
}

// Separate opt-in for a real auxiliary input; see docs/rune/installed-vst3.md.
mod installed {
    include!("interop/installed.rs");
}

const EPS: f64 = 1e-5;

fn positions(text: &str) -> Result<[f64; 2]> {
    let (a, b) = text
        .split_once(',')
        .context("Expected two normalized values: A,B")?;
    let values = [a.trim().parse::<f64>()?, b.trim().parse::<f64>()?];
    ensure!(
        values.iter().all(|v| (0.0..=1.0).contains(v)) && (values[0] - values[1]).abs() > 2. * EPS,
        "Choose two distinct finite positions in [0,1]"
    );
    Ok(values)
}

fn parameter_id(text: &str) -> Result<u32> {
    let param = text
        .parse::<u32>()
        .context("Expected a decimal VST3 ParamID")?;
    ensure!(param != u32::MAX, "Reserved VST3 parameter ID");
    Ok(param)
}

fn parameter_probe() -> Result<(u32, [f64; 2])> {
    let param =
        parameter_id(&env::var("RIZZ_TEST_VST3_PARAM_ID").context("RIZZ_TEST_VST3_PARAM_ID")?)?;
    let values = positions(&env::var("RIZZ_TEST_VST3_VALUES").context("RIZZ_TEST_VST3_VALUES")?)?;
    Ok((param, values))
}

fn installed_class(id: &str) -> Result<()> {
    let hex = id.strip_prefix("vst3:").context("Expected vst3:<hex>")?;
    ensure!(
        hex.len() == 32
            && hex
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "Expected 32 lowercase hex digits after vst3:"
    );
    // All rizz-vst3-fixture classes start with RIZZFXTR, not just its BUSS
    // detectors. In particular its default Gain class can pass a state probe.
    ensure!(
        !hex.starts_with("52495a5a46585452"),
        "The in-tree VST3 fixture is not an installed third-party effect"
    );
    Ok(())
}

#[test]
fn installed_probe_rejects_fixture_classes_and_invalid_selectors() {
    for id in [
        "vst3:52495a5a465854524741494e00000001",
        "vst3:52495a5a465854524d554c5400000004",
        "vst3:52495a5a465854524255535300000014",
        "vst3:1234",
        "vst3:00112233445566778899aabbccddeezz",
        "",
    ] {
        assert!(installed_class(id).is_err(), "{id}");
    }
    assert!(installed_class("vst3:00112233445566778899aabbccddeeff").is_ok());
}

fn scan_effect() -> Result<(ScanCache, String)> {
    let module =
        PathBuf::from(env::var_os("RIZZ_TEST_VST3_EFFECT").context("RIZZ_TEST_VST3_EFFECT")?);
    ensure!(
        module.is_absolute() && rizz_plugin::is_vst3_binary(&module) && module.is_file(),
        "Expected the absolute path of a native VST3 module file"
    );
    let class = env::var_os("RIZZ_TEST_VST3_CLASS_ID")
        .map(|s| s.into_string().ok().context("Invalid VST3 class ID"))
        .transpose()?;
    if let Some(id) = &class {
        installed_class(id)?;
    }
    let key = FileKey::from_file(&module)?;
    let plugins = rizz_plugin_clap::scan_one(&module)?;
    ensure!(
        key == FileKey::from_file(&module)?,
        "Module changed during scan"
    );
    let mut effects = plugins.iter().filter(|d| {
        d.id.starts_with("vst3:")
            && d.is_effect
            && !d.is_instrument
            && d.is_supported()
            && class.as_ref().is_none_or(|id| id == &d.id)
    });
    let effect = effects
        .next()
        .context("No matching supported VST3 effect")?;
    ensure!(
        effects.next().is_none(),
        "Ambiguous effect: set RIZZ_TEST_VST3_CLASS_ID"
    );
    installed_class(&effect.id)?;
    eprintln!("VST3 effect: {} ({})", effect.name, effect.id);
    let id = effect.id.clone();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key,
        status: EntryStatus::Ok { plugins },
    });
    Ok((cache, id))
}

// VST3 uses the legacy external-slot carrier. Resolve by device identity,
// including after the first insert is removed and the second changes index.
fn binding(doc: &Document, id: DeviceId, plugin: &str) -> Result<(Id, Blob)> {
    let slot = slots(doc)
        .find(|slot| slot.id() == id)
        .context("Missing effect slot")?;
    let DeviceKind::Clap {
        instance,
        plugin_id,
        state: Some(blob),
        ..
    } = slot.kind()
    else {
        anyhow::bail!("Missing captured state for {id}")
    };
    ensure!(
        slot.enabled() && plugin_id == plugin && !blob.as_bytes().is_empty(),
        "Expected an enabled, stateful instance of {plugin}"
    );
    Ok((*instance, blob.clone()))
}

// An empty session scan simulates a missing module. No live processor can
// legitimately rewrite opaque state while the user bypasses the saved slot.
fn reopen_bypassed(mut ctl: Controller, owner: TrackId, device: DeviceId) -> Result<Controller> {
    let mut expected = ctl
        .project()
        .track(owner)
        .context("Missing owner")?
        .devices()
        .to_vec();
    let slot = expected
        .iter_mut()
        .find(|s| s.id() == device)
        .context("Missing effect")?;
    assert!(slot.enabled());
    *slot = slot.as_ref().clone().with_enabled(false).into();
    assert!(!ctl.plugins_active());
    ctl.change_effect(DeviceTarget::Track(owner), device, Some(false))?;
    assert_eq!(ctl.project().track(owner).unwrap().devices(), expected);
    let saved = ctl.save_copy()?;
    drop(ctl);
    let ctl = Controller::open_preserving(&saved, true)?;
    assert_eq!(ctl.project().track(owner).unwrap().devices(), expected);
    assert!(!ctl.plugins_active());
    assert!(ctl.export_wav().is_err());
    Ok(ctl)
}

fn read_control(ctl: &Controller, instance: Id, param: u32, allow_switch: bool) -> Result<f64> {
    let p = ctl
        .effect_params(instance)?
        .into_iter()
        .find(|p| p.info.id == param)
        .with_context(|| format!("Missing parameter {param} on {instance}"))?;
    ensure!(
        p.is_editable() && !p.info.is_hidden && (allow_switch || !p.info.is_stepped),
        "Parameter {param} ({}) must be visible, writable and of the requested kind",
        p.info.name
    );
    let value = p
        .normalized
        .filter(|v| (0.0..=1.0).contains(v))
        .context("No finite normalized parameter readback")?;
    eprintln!("{instance} · {param} ({}) = {value:.8}", p.info.name);
    Ok(value)
}

fn read(ctl: &Controller, instance: Id, param: u32) -> Result<f64> {
    read_control(ctl, instance, param, false)
}

fn expect(ctl: &Controller, instance: Id, param: u32, expected: f64) -> Result<()> {
    let actual = read(ctl, instance, param)?;
    ensure!(
        (actual - expected).abs() <= EPS,
        "Instance {instance}, parameter {param}: expected {expected}, read {actual}"
    );
    Ok(())
}

#[test]
#[ignore = "requires a trusted installed VST3 effect, explicit parameter ID and two safe values"]
fn installed_vst3_two_instances_restore_independently() -> Result<()> {
    let (param, [a, b]) = parameter_probe()?;
    let (cache, plugin) = scan_effect()?;
    let path = env::temp_dir().join(format!("rune-interop-{}", Id::new()));
    fs::create_dir(&path)?;
    let root = Dir(path);
    let source = Controller::create(&root.0.join("Interop.rizz"))?;
    let mut ctl = Controller::open(&source, true)?;
    let track = ctl.project().tracks()[0].id();
    let target = DeviceTarget::Track(track);
    ctl.import_audio(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow/break.wav"),
        track,
        0,
    )?;
    ctl.adopt_scan(cache.clone());
    let left = ctl.add_effect(target, &plugin)?;
    let right = ctl.add_effect(target, &plugin)?;
    settle(&mut ctl)?;
    let (first, initial_a) = binding(ctl.project(), left, &plugin)?;
    let (second, initial_b) = binding(ctl.project(), right, &plugin)?;
    assert_ne!(left, right);
    assert_ne!(first, second);
    assert!(ctl.plugin_live(first) && ctl.plugin_live(second));
    let old_a = read(&ctl, first, param)?;
    let old_b = read(&ctl, second, param)?;
    ensure!(
        [old_a, old_b]
            .iter()
            .all(|v| (a - v).abs() > 2. * EPS && (b - v).abs() > 2. * EPS),
        "Choose positions different from each instance's initial value"
    );

    ctl.change_effect(target, left, Some(false))?;
    assert!(ctl.set_effect_param(target, left, param, a).is_err());
    ctl.change_effect(target, left, Some(true))?;
    settle(&mut ctl)?;
    expect(&ctl, first, param, old_a)?;
    expect(&ctl, second, param, old_b)?;

    // Keep the null driver processing until queued edits have reached the
    // processor and the controller's debounced state capture has completed.
    ctl.play()?;
    ctl.set_effect_param(target, left, param, a)?;
    settle(&mut ctl)?;
    expect(&ctl, first, param, a)?;
    expect(&ctl, second, param, old_b)?;
    ctl.set_effect_param(target, right, param, b)?;
    settle(&mut ctl)?;
    expect(&ctl, first, param, a)?;
    expect(&ctl, second, param, b)?;
    ctl.stop()?;
    settle(&mut ctl)?;
    let saved = ctl.save_copy()?;
    drop(ctl);

    // Empty session scan simulates unavailability without moving the installed
    // module. A denied activation must leave both saved slots untouched.
    let mut ctl = Controller::open_preserving(&saved, true)?;
    let offline = ctl.project().clone();
    assert_eq!(ctl.offline_inserts(), 2);
    let (saved_a, blob_a) = binding(&offline, left, &plugin)?;
    let (saved_b, blob_b) = binding(&offline, right, &plugin)?;
    assert_eq!((saved_a, saved_b), (first, second));
    // State may include changing runtime data. Changed bytes alone are not
    // evidence of recall; verify the actual parameter on fresh instances below.
    assert_ne!(blob_a, initial_a);
    assert_ne!(blob_b, initial_b);
    assert!(ctl.activate_effect(left).is_err());
    assert!(ctl.set_effect_param(target, left, param, a).is_err());
    assert!(Arc::ptr_eq(&offline, ctl.project()));
    let mut ctl = reopen_bypassed(ctl, track, left)?;
    ctl.adopt_scan(cache);
    assert_eq!(ctl.offline_inserts(), 2);
    ctl.activate_effect(right)?;
    assert_eq!(ctl.offline_inserts(), 1);
    assert!(!ctl.plugin_live(first) && ctl.plugin_live(second));
    expect(&ctl, second, param, b)?;
    ctl.activate_effect(left)?;
    settle(&mut ctl)?;
    assert!(ctl.set_effect_param(target, left, param, b).is_err());
    expect(&ctl, first, param, a)?;
    ctl.change_effect(target, left, Some(true))?;
    settle(&mut ctl)?;
    expect(&ctl, first, param, a)?;
    expect(&ctl, second, param, b)?;

    ctl.change_effect(target, left, None)?;
    settle(&mut ctl)?;
    assert!(!ctl.plugin_live(first) && ctl.plugin_live(second));
    assert!(!slots(ctl.project()).any(|slot| slot.id() == left));
    assert_eq!(binding(ctl.project(), right, &plugin)?.0, second);
    assert!(ctl.set_effect_param(target, left, param, a).is_err());
    expect(&ctl, second, param, b)
}
