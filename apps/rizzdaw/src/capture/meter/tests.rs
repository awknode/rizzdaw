use super::*;
use rizz_engine::alloc_guard::assert_no_alloc;

impl Recorder {
    pub(crate) fn simulate_meter(&mut self) {
        self.probe = Some(Probe {
            peaks: Arc::default(),
            job: None,
        });
    }
}

#[test]
fn selected_channels_publish_finite_peaks_without_allocation() {
    let peaks = Peaks::default();
    assert_no_alloc(|| {
        peaks.sample(&[1., -0.75, -0.5, 1., f32::NAN, f32::INFINITY], 3, 1, true);
        peaks.sample(&[i16::MAX, 8192, 16384], 3, 1, true);
    });
    let read = || {
        peaks
            .values
            .each_ref()
            .map(|v| f32::from_bits(v.swap(0, Relaxed)))
    };
    assert_eq!(read(), [0.75, 0.5]);
    assert_eq!(read(), [0., 0.]);
    assert_no_alloc(|| peaks.sample(&[-8192i16, 16384], 2, 0, false));
    assert_eq!(read(), [0.25, 0.]);
}

#[test]
fn route_recall_is_by_track_and_never_carries_monitor_consent() {
    let mut r = Recorder::default();
    r.prefs = Preferences::default();
    let [a, b] = [TrackId::new(), TrackId::new()];
    r.select_input_for(Some(a));
    r.prefs.device = Some("Desk".into());
    r.prefs.stereo = true;
    r.prefs.channel = 2;
    r.prefs.monitor = true;
    r.select_input_for(Some(b));
    assert!(!r.prefs.monitor && !r.prefs.stereo && r.prefs.device.is_none());
    r.prefs.device = Some("Mic".into());
    r.prefs.channel = 4;
    r.prefs.offset_ms = -35;
    r.select_input_for(Some(a));
    assert!(r.prefs.stereo && !r.prefs.monitor && !r.metering());
    assert_eq!(r.prefs.device.as_deref(), Some("Desk"));
    assert_eq!(r.prefs.channel, 2);
    assert_eq!(r.prefs.offset_ms, -35);
    r.select_input_for(None);
    assert!(r.prefs.device.is_none());
    r.select_input_for(Some(b));
    assert_eq!(r.prefs.device.as_deref(), Some("Mic"));
    assert_eq!(r.prefs.channel, 4);
}

#[cfg(target_os = "linux")]
#[test]
fn opt_in_only_and_releases_on_switch() {
    use egui_kittest::{Harness, kittest::Queryable};
    let config = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/rizz-audio-io/tests/alsa-null.conf"
    );
    if std::env::var("ALSA_CONFIG_PATH").as_deref() != Ok(config) {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .env("ALSA_CONFIG_PATH", config)
                .args([
                    "--exact",
                    "capture::meter::tests::opt_in_only_and_releases_on_switch"
                ])
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let folder = dir.path().join("Takes");
    let mut recorder = Recorder::default();
    recorder.prefs = Preferences::default();
    recorder.select_input_for(Some(TrackId::new()));
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(1260., 360.))
        .build_ui_state(
            |ui, r: &mut Recorder| {
                r.poll();
                r.ui(ui, &folder, 120., 0);
            },
            recorder,
        );
    h.run_steps(4);
    assert!(!h.state().metering());
    for action in ["Stereo", "Stop meter", "disarm"] {
        h.get_by_label("Meter input").click();
        h.run_steps(5);
        h.get_by_label("METERING");
        h.get_by_label("IN 01");
        let probe = h.state().probe.as_ref().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while probe.peaks.packets.load(Relaxed) == 0 {
            assert!(Instant::now() < deadline, "No callbacks from the null PCM");
            thread::sleep(Duration::from_millis(5));
        }
        let handle = Arc::downgrade(&probe.peaks);
        assert!(!h.state().active());
        if action == "disarm" {
            h.state_mut().select_input_for(None);
        } else {
            h.get_by_label(action).click();
        }
        h.run_steps(4);
        assert!(handle.upgrade().is_none());
        assert!(h.state().input_peaks().is_none());
        assert!(!folder.exists());
    }
}
