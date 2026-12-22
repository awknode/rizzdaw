// Only the ignored, explicitly selected test below may probe a native file.
use super::*;
use rizz_audio_io::{
    AudioSettings,
    fake::{FakeBackend, FakeDevice},
};
use rizz_core::plugin_api::PluginFormatId;

const TEST: &str =
    "controller::plugins::tests::interop::installed::clap::installed_clap_aux_input_journey";

fn authorize(consent: &str, id: &str) -> Result<()> {
    ensure!(
        consent == "trusted-installed-effect",
        "Explicit CLAP opt-in required"
    );
    ensure!(
        !id.is_empty()
            && !id.chars().any(|c| c.is_whitespace() || c.is_control())
            && !id.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("vst3:"))
            && !id.starts_with("org.rizzdaw."),
        "Expected an exact third-party CLAP plugin ID, not a fixture or VST3 class"
    );
    Ok(())
}

#[test]
fn rejects_missing_consent_and_project_fixture_ids_without_loading() {
    assert!(authorize("", "com.example.fx").is_err());
    for id in [
        "",
        " com.example.fx",
        "vst3:1234",
        "VST3:1234",
        "org.rizzdaw.test-plugin",
        "org.rizzdaw.layout.aux",
    ] {
        assert!(authorize("trusted-installed-effect", id).is_err());
    }
    assert!(authorize("trusted-installed-effect", "com.example.fx").is_ok());
}

#[test]
#[ignore = "requires explicit authorization for one installed CLAP compressor with a key input"]
fn installed_clap_aux_input_journey() -> Result<()> {
    ensure!(
        env::args_os().any(|arg| arg == "--exact") && env::args_os().any(|arg| arg == TEST),
        "Select only --exact {TEST}"
    );
    let input = |key: &str| env::var(key).with_context(|| format!("Set {key}"));
    let plugin = input("RIZZ_TEST_CLAP_ID")?;
    authorize(&input("RIZZ_TEST_CLAP_ALLOW")?, &plugin)?;
    ensure!(
        input("RIZZ_CLAP_KEY")? == "1" && env::var_os("RIZZ_MAIN_ONLY").is_none(),
        "Set RIZZ_CLAP_KEY=1 and unset RIZZ_MAIN_ONLY before scanning"
    );
    let width = input("RIZZ_TEST_CLAP_AUX_WIDTH")?.parse::<usize>()?;
    ensure!(matches!(width, 1 | 2), "Expected auxiliary width 1 or 2");
    let param = parameter_id(&input("RIZZ_TEST_CLAP_PARAM_ID")?)?;
    let values = positions(&input("RIZZ_TEST_CLAP_VALUES")?)?;
    let state = state_control(&input("RIZZ_TEST_CLAP_AUX_STATE")?, param)?;
    let module =
        PathBuf::from(env::var_os("RIZZ_TEST_CLAP_EFFECT").context("RIZZ_TEST_CLAP_EFFECT")?);
    ensure!(
        module.is_absolute()
            && module
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("clap"))
            && fs::symlink_metadata(&module)?.is_file(),
        "Expected one absolute regular .clap file"
    );

    // scan_one executes the entire module, including other factory entries.
    // A descriptor match is not a substitute for trusting the file first.
    let key = FileKey::from_file(&module)?;
    let plugins = rizz_plugin_clap::scan_one(&module)?;
    ensure!(
        key == FileKey::from_file(&module)?,
        "Module changed during scan"
    );
    let mut matches = plugins.iter().filter(|d| d.id == plugin);
    let effect = matches.next().context("Requested CLAP ID not found")?;
    ensure!(matches.next().is_none(), "Ambiguous CLAP ID");
    ensure!(
        effect.format == PluginFormatId::Clap
            && effect.path == module
            && effect.is_effect
            && !effect.is_instrument
            && rizz_plugin_clap::clap_key_width(effect) == Some(width)
            && effect.is_supported(),
        "Requested class is not a supported CLAP effect; check host auxiliary support"
    );
    let layout = effect
        .audio_ports
        .as_ref()
        .context("Missing CLAP port layout")?;
    ensure!(
        layout.inputs == [2, width as u32] && layout.outputs == [2],
        "Expected stereo main plus one {width}-channel key and stereo output, found {layout:?}"
    );
    eprintln!(
        "Installed CLAP: {} · {} · {} · {} · key width {width}",
        effect.vendor, effect.name, effect.version, plugin
    );
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key,
        status: EntryStatus::Ok { plugins },
    });
    aux_journey(cache, plugin, width, (param, values), state)
}

// Feed the live engine through its device callback. Each tap starts from the
// same saved state on a fresh instance, with no hardware or wall-clock races.
pub(super) fn live(
    saved: &Path,
    cache: &ScanCache,
    (owner, device, instance): (TrackId, DeviceId, Id),
    source: TrackId,
    tap: Tap,
    reference: [f64; 2],
) -> Result<()> {
    let mut ctl = Controller::open_preserving(saved, true)?;
    let driver = FakeBackend::new();
    driver.add_device(FakeDevice::new("callback", "CLAP callback"));
    driver.set_default(Some("callback"));
    ctl.replace_output(Some(AudioSettings::default()), Box::new(driver.clone()))?;
    ctl.adopt_scan(cache.clone());
    assert!(!ctl.plugin_live(instance));
    ctl.activate_effect(device)?;
    driver.render(256).context("Missing activation callback")?;
    assert_eq!(
        ctl.audio.plugins.host.keyed_activation(instance),
        Some(true)
    );
    assert_eq!(
        ctl.audio.plan.device_key_peak(device).map(|p| p.0),
        Some(source)
    );
    if tap == Tap::PostFader {
        ctl.set_effect_key(
            ctl.document_revision(),
            owner,
            device,
            instance,
            Some(source),
            tap,
        )?;
        driver.render(256).context("Missing route callback")?;
    }
    let rate = ctl.render_rate();
    let frames = 4 * rate as usize;
    let mut samples = Vec::with_capacity(2 * frames);
    ctl.seek(0)?;
    ctl.play()?;
    for start in (0..frames).step_by(256) {
        let n = (frames - start).min(256);
        let block = driver.render(n).context("Missing playback callback")?;
        ensure!(block.len() == 2 * n, "Expected stereo callback");
        samples.extend(block);
        if (start..start + n).contains(&(3 * rate as usize)) {
            let (actual, peak) = ctl
                .audio
                .plan
                .device_key_peak(device)
                .context("Missing live key meter")?;
            assert_eq!(actual, source);
            match tap {
                Tap::PreFader => ensure!(peak > 0.1, "Silent pre-fader key"),
                Tap::PostFader => ensure!(peak == 0., "Muted post-fader key leaked"),
            }
        }
    }
    ctl.stop()?;
    let label = format!("Live CLAP callback {tap:?}");
    let actual = measure(rate, &label, samples.into_iter().map(Ok))?;
    for (value, expected) in actual.into_iter().zip(reference) {
        matches_reference(value, expected).with_context(|| label.clone())?;
    }
    Ok(())
}

#[test]
fn callback_windows_require_complete_finite_stereo_and_keep_their_order() -> Result<()> {
    let rate = 100;
    let mut samples = vec![0.0f32; 800];
    samples[200..250].fill(0.5);
    samples[600..650].fill(0.25);
    let read = |s: &[f32]| measure(rate, "module-free", s.iter().copied().map(Ok));
    let [early, late] = read(&samples)?;
    matches_reference(early, -6.0206)?;
    matches_reference(late, -12.0412)?;
    assert!(read(&samples[..799]).is_err());
    samples[0] = f32::NAN;
    assert!(read(&samples).is_err());
    Ok(())
}
