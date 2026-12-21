//! Device replacement can discard the old command queue between callbacks.
use super::*;

struct Rig {
    backend: FakeBackend,
    audio: Audio,
    host: PluginHostService,
    doc: Arc<Document>,
}

impl Rig {
    fn new() -> Self {
        Self::with_document(crate::project::untitled())
    }

    fn with_document(doc: Arc<Document>) -> Self {
        let (backend, mut audio) = fake_audio();
        let host = PluginHostService::new_with_clap(rizz_plugin::ScanCache::new());
        audio.poll(&doc).unwrap();
        audio.playback_inputs(Some(1), false);
        audio.flush(&doc, &host).unwrap();
        backend.render(256).unwrap();
        assert_eq!(audio.status().sample_rate, 48_000);
        assert!(!audio.status().playing);
        Self {
            backend,
            audio,
            host,
            doc,
        }
    }

    // Submit through the normal UI path without driving the next callback.
    fn submit(&mut self, cmd: TransportCmd) {
        self.audio.transport(cmd);
        self.audio.flush(&self.doc, &self.host).unwrap();
    }

    fn rolling() -> Self {
        Self::rolling_from(Ticks(0))
    }

    fn rolling_from(start: Ticks) -> Self {
        let mut rig = Self::new();
        if start != Ticks(0) {
            rig.submit(TransportCmd::Seek(start));
        }
        rig.submit(TransportCmd::Play);
        // At 120 BPM this advances exactly 32 ticks, past the start fade.
        for _ in 0..2 {
            rig.backend.render(400).unwrap();
        }
        assert!(rig.audio.status().playing);
        assert_eq!(rig.audio.status().position_samples, start.0 * 25 + 800);
        rig
    }

    fn preparing(handed_off: bool) -> Self {
        use rizz_core::{Passthrough, Track};
        let id = DeviceId::new();
        let fields = serde_json::json!({(rizz_engine::modulators::KEY): {
            "version": 1, "modulators": [{
                "slot": 1,
                "source": {"type":"lfo", "shape":"sine", "sync":"1/4", "retrigger":"transport"},
                "targets": [{"device":id, "param":"resonance", "depth":0.1, "polarity":"bipolar"}]
            }]
        }});
        let filter = DeviceSlot::new(id, DeviceKind::Builtin(BuiltinKind::AutoFilter));
        let track = Track::new(TrackId::new(), "Modulated", Rgb::new(4, 5, 6))
            .with_devices(vec![filter.into()])
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        let doc = (*crate::project::untitled())
            .clone()
            .with_tracks(vec![track.into()]);
        let mut rig = Self::with_document(Arc::new(doc));
        // One flush moves the pair into the replay fallback. No callback
        // runs between this request and replacement in either case.
        rig.audio.transport(TransportCmd::Seek(Ticks(960)));
        rig.submit(TransportCmd::Play);
        assert!(rig.audio.exact.pending());
        assert!(rig.audio.handle.prepared_capacity());
        if handed_off {
            rig.wait_for_preparation();
            assert!(!rig.audio.handle.prepared_capacity());
        }
        assert!(!rig.audio.status().playing);
        assert_eq!(rig.audio.status().position_samples, 0);
        rig
    }

    fn wait_for_preparation(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.audio.pending() && self.audio.handle.prepared_capacity() {
            assert!(Instant::now() < deadline, "prepared submission timed out");
            self.audio.poll(&self.doc).unwrap();
            self.audio.flush(&self.doc, &self.host).unwrap();
            std::thread::yield_now();
        }
    }

    fn switch_before_callback(&mut self, rate: u32) {
        self.audio
            .io
            .open(AudioSettings {
                sample_rate: Some(rate),
                ..Default::default()
            })
            .unwrap();
        assert!(self.audio.poll(&self.doc).unwrap());
        self.audio.flush(&self.doc, &self.host).unwrap();
    }

    fn replace(&mut self) {
        self.switch_before_callback(44_100);
        self.wait_for_preparation();
        self.backend.render(256).unwrap();
        assert_eq!(self.audio.status().sample_rate, 44_100);
    }

    fn stays_stopped(&mut self) {
        let stopped = self.audio.status();
        assert!(!stopped.playing);
        self.audio.poll(&self.doc).unwrap();
        self.audio.flush(&self.doc, &self.host).unwrap();
        self.backend.render(256).unwrap();
        assert!(!self.audio.status().playing);
        assert_eq!(
            self.audio.status().position_samples,
            stopped.position_samples
        );
    }
}

#[test]
fn save_completion_preserves_uncommitted_seek_play() {
    for handed_off in [false, true] {
        let mut rig = Rig::preparing(handed_off);
        rig.audio.save_forge_paths(&rig.doc, &rig.doc);
        rig.wait_for_preparation();
        rig.backend.render(256).unwrap();
        assert!(rig.audio.status().playing, "handed_off={handed_off}");
        assert_eq!(rig.audio.status().position_samples, 24_256);

        // Save again before the UI has settled the callback's receipt. The
        // committed seek must not rewind the next block to the same sample.
        rig.audio.save_forge_paths(&rig.doc, &rig.doc);
        rig.audio.flush(&rig.doc, &rig.host).unwrap();
        rig.wait_for_preparation();
        rig.backend.render(256).unwrap();
        assert_eq!(rig.audio.status().position_samples, 24_512);
    }
}

#[test]
fn save_completion_respects_stop_and_newer_scrub() {
    for stop in [true, false] {
        let mut rig = Rig::preparing(true);
        rig.audio.save_forge_paths(&rig.doc, &rig.doc);
        rig.submit(if stop {
            TransportCmd::Stop
        } else {
            TransportCmd::Seek(Ticks(480))
        });
        rig.backend.render(256).unwrap(); // Retire the cancelled handoff.
        assert!(!rig.audio.status().playing);
        if stop {
            rig.stays_stopped();
            assert_eq!(rig.audio.status().position_samples, 0);
        } else {
            rig.wait_for_preparation();
            rig.backend.render(256).unwrap();
            assert!(rig.audio.status().playing);
            assert_eq!(rig.audio.status().position_samples, 12_256);
        }
    }
}

#[test]
fn replacement_restores_cursor_before_unflushed_stop() {
    let mut rig = Rig::rolling_from(Ticks(960));
    // The UI has queued Stop but the driver is replaced before flush.
    rig.audio.transport(TransportCmd::Stop);
    rig.replace();
    rig.stays_stopped();
    assert_eq!(rig.audio.status().position_samples, 22_050);
}

#[test]
fn replacement_paged_stop_keeps_return_point_and_later_scrub() {
    for scrub in [false, true] {
        let mut rig = Rig::rolling_from(Ticks(960));
        rig.audio.pages.enabled = true;
        rig.audio.transport(TransportCmd::Stop);
        if scrub {
            rig.audio.transport(TransportCmd::Seek(Ticks(480)));
        }
        rig.replace();
        rig.stays_stopped();
        assert_eq!(
            rig.audio.status().position_samples,
            if scrub { 11_025 } else { 22_050 }
        );
    }
}

#[test]
fn replacement_paged_stop_survives_verification_before_first_plan() {
    let mut rig = Rig::rolling_from(Ticks(960));
    rig.audio.pages.enabled = true;
    rig.audio.transport(TransportCmd::Stop);
    rig.audio.pages.rate_pending = true;
    rig.switch_before_callback(44_100);
    assert!(rig.audio.plan.is_none());
    rig.backend.render(256).unwrap();
    assert!(!rig.audio.status().playing);
    rig.audio.pages.rate_pending = false;
    rig.audio.flush(&rig.doc, &rig.host).unwrap();
    rig.backend.render(256).unwrap();
    rig.stays_stopped();
    assert_eq!(rig.audio.status().position_samples, 22_050);
}

#[test]
fn replacement_paged_stop_after_automatic_resume_is_queued() {
    for restart in [false, true] {
        let mut rig = Rig::rolling_from(Ticks(960));
        rig.audio.pages.enabled = true;
        rig.audio.pages.rate_pending = true;
        rig.switch_before_callback(44_100);
        assert!(rig.audio.plan.is_none());
        rig.submit(TransportCmd::Stop);
        if restart {
            rig.submit(TransportCmd::Play);
        }
        rig.backend.render(256).unwrap();
        assert!(!rig.audio.status().playing);
        rig.audio.pages.rate_pending = false;
        rig.audio.flush(&rig.doc, &rig.host).unwrap();
        rig.backend.render(256).unwrap();
        if restart {
            assert!(rig.audio.status().playing);
            assert_eq!(rig.audio.status().position_samples, 22_050 + 256);
        } else {
            rig.stays_stopped();
            assert_eq!(rig.audio.status().position_samples, 22_050);
        }
    }
}

#[test]
fn replacement_honors_stop_before_callback() {
    let mut rig = Rig::rolling();
    rig.submit(TransportCmd::Stop);
    assert!(rig.audio.status().playing);
    rig.replace();
    rig.stays_stopped();
}

#[test]
fn replacement_does_not_revive_an_incomplete_stop_fade() {
    let mut rig = Rig::rolling_from(Ticks(960));
    rig.submit(TransportCmd::Stop);
    rig.backend.render(64).unwrap(); // Stop consumed, still inside the 5 ms fade.
    assert!(rig.audio.status().playing);
    assert_eq!(rig.audio.status().position_samples, 24_864);
    rig.replace();
    rig.stays_stopped();
    assert_eq!(rig.audio.status().position_samples, 22_050);
}

#[test]
fn replacement_preserves_latest_unconsumed_seek_stopped_and_rolling() {
    for playing in [false, true] {
        let mut rig = if playing { Rig::rolling() } else { Rig::new() };
        rig.submit(TransportCmd::Seek(Ticks(480)));
        rig.submit(TransportCmd::Seek(Ticks(960)));
        rig.replace();
        assert_eq!(rig.audio.status().playing, playing);
        // One beat at 120 BPM is 22,050 samples on the new device.
        assert_eq!(
            rig.audio.status().position_samples,
            if playing { 22_050 + 256 } else { 22_050 }
        );
        if !playing {
            rig.stays_stopped();
        }
    }
}

#[test]
fn replacement_honors_newer_play_after_completed_stop() {
    let mut rig = Rig::rolling();
    rig.submit(TransportCmd::Stop);
    rig.backend.render(400).unwrap();
    assert!(!rig.audio.status().playing);
    rig.submit(TransportCmd::Play);
    rig.replace();
    assert!(rig.audio.status().playing);
}

#[test]
fn replacement_newer_play_supersedes_unconsumed_stop() {
    let mut rig = Rig::rolling();
    rig.submit(TransportCmd::Stop);
    rig.submit(TransportCmd::Play);
    rig.replace();
    assert!(rig.audio.status().playing);
}

#[test]
fn replacement_advances_from_rolling_cursor_not_last_seek() {
    let mut rig = Rig::rolling_from(Ticks(960));
    rig.replace();
    assert!(rig.audio.status().playing);
    // 960 + 32 ticks, then the first callback at the new rate.
    assert_eq!(rig.audio.status().position_samples, 22_050 + 735 + 256);
    rig.submit(TransportCmd::Stop);
    rig.backend.render(400).unwrap();
    rig.stays_stopped();
    assert_eq!(rig.audio.status().position_samples, 22_050);
}

#[test]
fn replacement_twice_before_callback_keeps_stop_anchor() {
    let mut rig = Rig::rolling_from(Ticks(960));
    rig.switch_before_callback(44_100);
    rig.switch_before_callback(48_000);
    rig.backend.render(256).unwrap();
    assert!(rig.audio.status().playing);
    assert_eq!(rig.audio.status().position_samples, 24_800 + 256);
    rig.submit(TransportCmd::Stop);
    rig.backend.render(400).unwrap();
    rig.stays_stopped();
    assert_eq!(rig.audio.status().position_samples, 24_000);
}

#[test]
fn replacement_twice_honors_intervening_stop_or_seek() {
    for cmd in [TransportCmd::Stop, TransportCmd::Seek(Ticks(480))] {
        let mut rig = Rig::rolling_from(Ticks(960));
        rig.switch_before_callback(44_100);
        rig.submit(cmd);
        rig.switch_before_callback(48_000);
        rig.backend.render(256).unwrap();
        if cmd == TransportCmd::Stop {
            rig.stays_stopped();
            assert_eq!(rig.audio.status().position_samples, 24_000);
        } else {
            assert!(rig.audio.status().playing);
            assert_eq!(rig.audio.status().position_samples, 12_000 + 256);
            rig.submit(TransportCmd::Stop);
            rig.backend.render(400).unwrap();
            rig.stays_stopped();
            assert_eq!(rig.audio.status().position_samples, 12_000);
        }
    }
}

#[test]
fn replacement_preserves_prepared_seek_play_before_and_after_handoff() {
    for handed_off in [false, true] {
        let mut rig = Rig::preparing(handed_off);
        rig.replace();
        assert!(rig.audio.status().playing, "handed_off={handed_off}");
        assert_eq!(
            rig.audio.status().position_samples,
            22_050 + 256,
            "handed_off={handed_off}"
        );
        // Settling the receipt must not submit the original pair again.
        rig.audio.poll(&rig.doc).unwrap();
        rig.audio.flush(&rig.doc, &rig.host).unwrap();
        rig.backend.render(256).unwrap();
        assert_eq!(rig.audio.status().position_samples, 22_050 + 512);
    }
}

#[test]
fn replacement_stop_supersedes_prepared_seek_play_before_and_after_handoff() {
    for handed_off in [false, true] {
        let mut rig = Rig::preparing(handed_off);
        rig.submit(TransportCmd::Stop);
        rig.replace();
        rig.stays_stopped();
        assert_eq!(
            rig.audio.status().position_samples,
            0,
            "handed_off={handed_off}"
        );
    }
}

#[test]
fn replacement_stop_during_prepared_auto_resume_returns_to_original_start() {
    for handed_off in [false, true] {
        for switch_again in [false, true] {
            let mut rig = Rig::preparing(true);
            // Commit the user's original Play at tick 960 and advance to 992.
            for _ in 0..2 {
                rig.backend.render(400).unwrap();
            }
            rig.audio.poll(&rig.doc).unwrap();
            assert!(rig.audio.status().playing);
            assert_eq!(rig.audio.status().position_samples, 24_800);

            // The modulated replacement plan prepares its own resume pair.
            // Cancel it before the new driver has rendered even one frame.
            rig.switch_before_callback(44_100);
            assert!(rig.audio.exact.pending());
            assert!(rig.audio.handle.prepared_capacity());
            if handed_off {
                rig.wait_for_preparation();
                assert!(!rig.audio.handle.prepared_capacity());
            }
            rig.submit(TransportCmd::Stop);
            if switch_again {
                rig.switch_before_callback(48_000);
            }
            rig.backend.render(256).unwrap();
            rig.stays_stopped();
            assert_eq!(
                rig.audio.status().position_samples,
                if switch_again { 24_000 } else { 22_050 },
                "handed_off={handed_off}, switch_again={switch_again}"
            );
        }
    }
}

#[test]
fn replacement_after_loss_does_not_replay_pre_loss_play() {
    let mut rig = Rig::rolling();
    rig.backend.remove_device("test");
    rig.audio.poll(&rig.doc).unwrap();
    rig.audio.flush(&rig.doc, &rig.host).unwrap();
    assert!(matches!(rig.audio.io.state(), IoState::Lost { .. }));
    let deadline = Instant::now() + Duration::from_secs(2);
    while rig.audio.status().playing {
        assert!(Instant::now() < deadline, "null driver did not stop");
        std::thread::sleep(Duration::from_millis(10));
    }
    rig.backend.add_device(FakeDevice::new("test", "Test"));
    rig.backend.set_default(Some("test"));
    rig.audio.io.reconnect().unwrap();
    assert!(matches!(rig.audio.io.state(), IoState::Running { .. }));
    rig.audio.poll(&rig.doc).unwrap();
    rig.audio.flush(&rig.doc, &rig.host).unwrap();
    rig.backend.render(256).unwrap();
    assert!(!rig.audio.status().playing);
    rig.replace();
    rig.stays_stopped();
}
