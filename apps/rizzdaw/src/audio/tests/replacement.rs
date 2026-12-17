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
        let (backend, mut audio) = fake_audio();
        let host = PluginHostService::new_with_clap(rizz_plugin::ScanCache::new());
        let doc = crate::project::untitled();
        audio.poll(&doc).unwrap();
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
        let mut rig = Self::new();
        rig.submit(TransportCmd::Play);
        // At 120 BPM this advances exactly 32 ticks, past the start fade.
        for _ in 0..2 {
            rig.backend.render(400).unwrap();
        }
        assert!(rig.audio.status().playing);
        assert_eq!(rig.audio.status().position_samples, 800);
        rig
    }

    fn replace(&mut self) {
        self.audio
            .io
            .open(AudioSettings {
                sample_rate: Some(44_100),
                ..Default::default()
            })
            .unwrap();
        assert!(self.audio.poll(&self.doc).unwrap());
        self.audio.flush(&self.doc, &self.host).unwrap();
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
fn replacement_honors_stop_before_callback() {
    let mut rig = Rig::rolling();
    rig.submit(TransportCmd::Stop);
    assert!(rig.audio.status().playing);
    rig.replace();
    rig.stays_stopped();
}

#[test]
fn replacement_does_not_revive_an_incomplete_stop_fade() {
    let mut rig = Rig::rolling();
    rig.submit(TransportCmd::Stop);
    rig.backend.render(64).unwrap(); // Stop consumed, still inside the 5 ms fade.
    assert!(rig.audio.status().playing);
    assert_eq!(rig.audio.status().position_samples, 864);
    rig.replace();
    rig.stays_stopped();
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
    let mut rig = Rig::new();
    rig.submit(TransportCmd::Seek(Ticks(960)));
    rig.submit(TransportCmd::Play);
    for _ in 0..2 {
        rig.backend.render(400).unwrap();
    }
    assert_eq!(rig.audio.status().position_samples, 24_800);
    rig.replace();
    assert!(rig.audio.status().playing);
    // 960 + 32 ticks, then the first callback at the new rate.
    assert_eq!(rig.audio.status().position_samples, 22_050 + 735 + 256);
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
