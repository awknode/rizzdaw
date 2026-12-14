//! Single, manual audio takes. The shipping worker owns the device, callback,
//! queue, create-new WAV writer, loss checks, final drain and worker join.
use super::{ClipId, Controller, TrackId};
use anyhow::{Context, Result, ensure};
use rizz_core::{ProjectId, document::Blake3Hex};
use std::path::{Path, PathBuf};
use std::sync::Arc;

// The shared worker's own unit tests depend on the desktop composition root.
// Rune library tests inject a deterministic input instead of opening hardware.
#[cfg(not(test))]
mod native;

/// Stable CPAL id and display name. Enumeration never starts a stream.
pub struct InputDevice {
    pub id: String,
    pub name: String,
}

/// May block inside the host driver. Call on a background thread.
pub fn input_devices() -> Result<Vec<InputDevice>, String> {
    #[cfg(not(test))]
    {
        native::devices()
    }
    #[cfg(test)]
    Err("Hardware capture disabled in unit tests".into())
}

#[derive(Clone)]
pub struct Settings {
    /// None follows the system default. Never fall back from a named device.
    pub device: Option<String>,
    /// Zero-based first channel. Stereo uses this and the next channel.
    pub channel: u16,
    pub stereo: bool,
    pub count_bars: u8,
    pub through_take: bool,
    pub volume: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            device: None,
            channel: 0,
            stereo: false,
            count_bars: 0,
            through_take: false,
            volume: 50,
        }
    }
}

type Delivery = Result<(PathBuf, i64), String>;
type Progress = (i64, i64, &'static str, Arc<[f32]>);

trait Input {
    fn stop(&mut self);
    fn poll(&mut self) -> Option<Delivery>;
    fn progress(&self, bpm: f64) -> Option<Progress>;
    fn beats_left(&self) -> u8 {
        0
    }
    fn click_error(&self) -> Option<&str> {
        None
    }
}

#[derive(Clone, Copy)]
struct Target {
    project: ProjectId,
    track: TrackId,
}

impl Target {
    fn check(self, ctl: &Controller) -> Result<()> {
        ensure!(ctl.project().meta().id == self.project, "Project changed");
        let track = ctl
            .project()
            .track(self.track)
            .context("Armed track missing")?;
        rizz_engine::freeze::ensure_editable(track).map_err(anyhow::Error::msg)
    }
}

fn fingerprint(path: &Path) -> Result<Blake3Hex> {
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_file() && meta.len() > 0, "Missing or empty take");
    ensure!(
        meta.len() <= 64 << 20,
        "WAV exceeds the 64 MiB import limit. Split a copy into smaller files before importing."
    );
    Ok(rizz_media::to_hex(&rizz_media::hash_file(path)?))
}

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Armed(Target),
    Running {
        target: Target,
        input: Box<dyn Input>,
        tick: i64,
        bpm: f64,
        stopping: bool,
        cancel: bool,
    },
    Ready {
        target: Target,
        tick: i64,
        path: PathBuf,
        hash: Blake3Hex,
    },
    Unimportable {
        target: Target,
        tick: i64,
        path: PathBuf,
        reason: String,
    },
}

#[derive(Default)]
pub struct Capture(Stage);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Armed,
    Recording,
    Opening,
    Finalizing,
    Ready,
    Unimportable,
}

impl Capture {
    pub fn phase(&self) -> Phase {
        match &self.0 {
            Stage::Idle => Phase::Idle,
            Stage::Armed(_) => Phase::Armed,
            Stage::Running { stopping: true, .. } => Phase::Finalizing,
            Stage::Running { input, bpm, .. } => match input.progress(*bpm) {
                Some((_, _, "Recording", _)) => Phase::Recording,
                Some((_, _, "Finalizing", _)) => Phase::Finalizing,
                _ => Phase::Opening,
            },
            Stage::Ready { .. } => Phase::Ready,
            Stage::Unimportable { .. } => Phase::Unimportable,
        }
    }

    pub fn track(&self) -> Option<TrackId> {
        match &self.0 {
            Stage::Idle => None,
            Stage::Armed(target)
            | Stage::Running { target, .. }
            | Stage::Ready { target, .. }
            | Stage::Unimportable { target, .. } => Some(target.track),
        }
    }

    pub fn tick(&self) -> Option<i64> {
        match &self.0 {
            Stage::Running { tick, .. }
            | Stage::Ready { tick, .. }
            | Stage::Unimportable { tick, .. } => Some(*tick),
            _ => None,
        }
    }

    pub fn progress(&self) -> Option<(f64, Arc<[f32]>)> {
        let Stage::Running { input, bpm, .. } = &self.0 else {
            return None;
        };
        let (_, ticks, _, peaks) = input.progress(*bpm)?;
        Some((
            ticks as f64 * 60. / (*bpm * rizz_core::time::PPQ as f64),
            peaks,
        ))
    }

    pub fn path(&self) -> Option<&Path> {
        match &self.0 {
            Stage::Ready { path, .. } | Stage::Unimportable { path, .. } => Some(path),
            _ => None,
        }
    }

    pub fn import_error(&self) -> Option<&str> {
        match &self.0 {
            Stage::Unimportable { reason, .. } => Some(reason),
            _ => None,
        }
    }

    pub fn beats_left(&self) -> u8 {
        match &self.0 {
            Stage::Running {
                input,
                stopping: false,
                ..
            } => input.beats_left(),
            _ => 0,
        }
    }

    pub fn click_error(&self) -> Option<&str> {
        match &self.0 {
            Stage::Running { input, .. } => input.click_error(),
            _ => None,
        }
    }

    pub fn arm(&mut self, ctl: &mut Controller, track: TrackId) -> Result<()> {
        ensure!(
            matches!(self.0, Stage::Idle),
            "Cancel the previous take first"
        );
        let frame = ctl.telemetry();
        ensure!(
            !frame.null_audio && !frame.device_lost && !frame.status.fault_reset,
            "Recording requires a live audio device"
        );
        let target = Target {
            project: ctl.project().meta().id,
            track,
        };
        target.check(ctl)?;
        self.0 = Stage::Armed(target);
        Ok(())
    }

    pub fn start(&mut self, ctl: &mut Controller, stereo: bool) -> Result<()> {
        self.start_configured(
            ctl,
            Settings {
                stereo,
                ..Settings::default()
            },
        )
    }

    pub fn start_configured(&mut self, ctl: &mut Controller, settings: Settings) -> Result<()> {
        // Bound before the shared worker adds the route width to a u16.
        ensure!(settings.channel < 64, "Choose a first channel from 1 to 64");
        ensure!(settings.count_bars <= 2, "Choose up to two count-in bars");
        ensure!(settings.volume <= 100, "Click level exceeds 100%");
        self.start_with(ctl, move |folder, bpm, tick| {
            #[cfg(not(test))]
            {
                native::open(folder, bpm, tick, settings)
            }
            #[cfg(test)]
            {
                let _ = (folder, bpm, tick, settings);
                anyhow::bail!("Hardware capture disabled in unit tests")
            }
        })
    }

    fn start_with(
        &mut self,
        ctl: &mut Controller,
        open: impl FnOnce(PathBuf, f64, i64) -> Result<Box<dyn Input>>,
    ) -> Result<()> {
        let Stage::Armed(target) = self.0 else {
            anyhow::bail!("Arm a track first")
        };
        target.check(ctl)?;
        let frame = ctl.telemetry();
        ensure!(
            !frame.null_audio && !frame.device_lost && !frame.status.fault_reset,
            "Recording requires a live audio device"
        );
        ensure!(!frame.status.playing, "Stop playback before recording");
        let tick = frame.position_ticks.max(0);
        let bpm = ctl.project().tempo().get();
        let folder = ctl
            .source()
            .parent()
            .context("No project folder")?
            .canonicalize()?;
        ensure!(folder.to_str().is_some(), "Recording folder must be UTF-8");
        self.0 = Stage::Running {
            target,
            input: open(folder, bpm, tick)?,
            tick,
            bpm,
            stopping: false,
            cancel: false,
        };
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Stage::Running {
            input, stopping, ..
        } = &mut self.0
            && !*stopping
        {
            *stopping = true;
            input.stop();
        }
    }

    /// Even on cancel, wait for the writer and preserve any WAV it has saved.
    /// Removing a file by name here could delete a replacement or imported WAV.
    pub fn cancel(&mut self) {
        self.stop();
        if let Stage::Running { cancel, .. } = &mut self.0 {
            *cancel = true;
        } else {
            self.0 = Stage::Idle;
        }
    }

    pub fn running(&self) -> bool {
        matches!(self.0, Stage::Running { .. })
    }

    pub fn poll(&mut self) -> Result<()> {
        let Stage::Running {
            input,
            target,
            cancel,
            ..
        } = &mut self.0
        else {
            return Ok(());
        };
        let Some(delivery) = input.poll() else {
            return Ok(());
        };
        let (target, cancel) = (*target, *cancel);
        self.0 = Stage::Idle;
        if cancel {
            return match delivery {
                Err(e) if e != "Recording cancelled" => Err(anyhow::Error::msg(e)),
                _ => Ok(()),
            };
        }
        let (path, tick) = delivery.map_err(anyhow::Error::msg)?;
        let hash = match fingerprint(&path) {
            Ok(hash) => hash,
            Err(error) => {
                // The writer succeeded. Keep the exact path available for Reveal
                // until dismissal, but never allow an unverified take to commit.
                self.0 = Stage::Unimportable {
                    target,
                    tick,
                    path,
                    reason: format!("{error:#}"),
                };
                return Err(error);
            }
        };
        self.0 = Stage::Ready {
            target,
            tick,
            path,
            hash,
        };
        Ok(())
    }

    pub fn commit(&mut self, ctl: &mut Controller) -> Result<ClipId> {
        let Stage::Ready {
            target,
            tick,
            path,
            hash,
        } = &self.0
        else {
            anyhow::bail!("No finished take")
        };
        target.check(ctl)?;
        ensure!(fingerprint(path)? == *hash, "Take changed since recording");
        // Ingest checks placement, budgets and verified snapshot geometry, then
        // publishes the graph and history together. Leave Ready intact on error.
        let clip = ctl.import_audio(path, target.track, *tick)?;
        self.0 = Stage::Idle;
        Ok(clip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_audio_io::fake::{FakeBackend, FakeDevice};
    use rizz_core::Ticks;
    use std::fs;

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct FakeInput {
        stopped: bool,
        result: Option<Delivery>,
    }

    impl Input for FakeInput {
        fn stop(&mut self) {
            self.stopped = true;
        }
        fn poll(&mut self) -> Option<Delivery> {
            if self.stopped {
                self.result.take()
            } else {
                None
            }
        }
        fn progress(&self, _: f64) -> Option<Progress> {
            Some((0, 192, "Recording", Arc::from([0.25])))
        }
    }

    fn setup() -> Result<(Folder, Controller, FakeBackend)> {
        let folder = Folder(std::env::temp_dir().join(format!("rec-{}", ProjectId::new())));
        fs::create_dir(&folder.0)?;
        let source = Controller::create(&folder.0.join("song.rizz"))?;
        let mut ctl = Controller::open(&source, true)?;
        let track = ctl.project().tracks()[0].id();
        let mut take = Capture::default();
        assert!(take.arm(&mut ctl, track).is_err());
        assert!(take.phase() == Phase::Idle);
        let backend = FakeBackend::new();
        backend.add_device(FakeDevice::new("test", "Test"));
        backend.set_default(Some("test"));
        ctl.audio = super::super::Audio::with_backend(
            ctl.project(),
            &source,
            false,
            &mut vec![],
            Box::new(backend.clone()),
        )?;
        backend.render(256).unwrap();
        Ok((folder, ctl, backend))
    }

    fn fake_take(ctl: &mut Controller) -> Result<Capture> {
        let track = ctl.project().tracks()[0].id();
        let mut take = Capture::default();
        take.arm(ctl, track)?;
        take.start_with(ctl, |folder, _, tick| {
            let path = folder.join("Take-test.wav");
            let mut wav = b"RIFF".to_vec();
            wav.extend(19236u32.to_le_bytes());
            wav.extend(b"WAVEfmt ");
            wav.extend(16u32.to_le_bytes());
            wav.extend([3, 0, 1, 0]);
            wav.extend(48000u32.to_le_bytes());
            wav.extend(192000u32.to_le_bytes());
            wav.extend([4, 0, 32, 0]);
            wav.extend(b"data");
            wav.extend(19200u32.to_le_bytes());
            for _ in 0..4800 {
                wav.extend(0.25f32.to_le_bytes());
            }
            fs::write(&path, wav).unwrap();
            Ok(Box::new(FakeInput {
                stopped: false,
                result: Some(Ok((path, tick))),
            }))
        })?;
        take.poll()?;
        assert!(take.phase() == Phase::Recording);
        assert!(take.commit(ctl).is_err());
        Ok(take)
    }

    #[test]
    fn invalid_settings_cannot_reach_worker_or_consume_arm() -> Result<()> {
        let (_folder, mut ctl, _backend) = setup()?;
        let mut take = Capture::default();
        let track = ctl.project().tracks()[0].id();
        take.arm(&mut ctl, track)?;
        for (channel, count_bars, volume, reason) in [
            (u16::MAX, 0, 50, "channel"),
            (0, 3, 50, "count-in"),
            (0, 2, 101, "level"),
        ] {
            let settings = Settings {
                channel,
                count_bars,
                volume,
                stereo: true,
                ..Settings::default()
            };
            let error = take.start_configured(&mut ctl, settings).unwrap_err();
            assert!(error.to_string().contains(reason));
            assert!(take.phase() == Phase::Armed);
        }
        Ok(())
    }

    #[test]
    fn failed_start_keeps_arm_and_worker_failure_cannot_commit() -> Result<()> {
        let (_folder, mut ctl, _backend) = setup()?;
        let mut take = Capture::default();
        let track = ctl.project().tracks()[0].id();
        take.arm(&mut ctl, track)?;
        let error = take.start_with(&mut ctl, |_, _, _| anyhow::bail!("spawn failed"));
        assert!(error.is_err());
        assert!(take.phase() == Phase::Armed);
        take.start_with(&mut ctl, |_, _, _| {
            Ok(Box::new(FakeInput {
                stopped: true,
                result: Some(Err("Input interrupted".into())),
            }))
        })?;
        assert_eq!(take.poll().unwrap_err().to_string(), "Input interrupted");
        assert!(take.phase() == Phase::Idle);
        assert!(take.commit(&mut ctl).is_err());
        assert!(!ctl.undo_stack().is_dirty());
        Ok(())
    }

    #[test]
    fn stop_then_commit_pins_the_start_and_is_one_edit() -> Result<()> {
        let (_folder, mut ctl, backend) = setup()?;
        ctl.seek(960)?;
        backend.render(256).unwrap();
        let before = ctl.project().clone();
        let mut take = fake_take(&mut ctl)?;
        ctl.seek(0)?;
        backend.render(256).unwrap();
        take.stop();
        assert!(take.phase() == Phase::Finalizing);
        take.poll()?;
        assert!(take.phase() == Phase::Ready);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        let id = take.commit(&mut ctl)?;
        let clip = ctl.project().tracks()[0].clip(id).unwrap();
        assert_eq!((clip.start(), clip.length()), (Ticks(960), Ticks(192)));
        assert_eq!(ctl.native_audio(clip.media()).unwrap().frames(), 4800);
        assert!(take.commit(&mut ctl).is_err());
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        Ok(())
    }

    #[test]
    fn oversized_take_stays_recoverable_until_dismissed() -> Result<()> {
        let (folder, mut ctl, _backend) = setup()?;
        let mut take = fake_take(&mut ctl)?;
        let path = folder.0.canonicalize()?.join("Take-test.wav");
        let size = 64 * 1024 * 1024 + 1;
        fs::OpenOptions::new()
            .write(true)
            .open(&path)?
            .set_len(size)?;
        take.stop();
        assert!(take.poll().is_err());
        take.poll()?;
        assert!(take.phase() == Phase::Unimportable);
        assert!(!take.running());
        assert_eq!(take.path(), Some(path.as_path()));
        assert!(take.import_error().unwrap().contains("64 MiB"));
        assert!(take.commit(&mut ctl).is_err());
        let track = ctl.project().tracks()[0].id();
        assert!(take.arm(&mut ctl, track).is_err());
        assert!(!ctl.undo_stack().is_dirty());
        take.cancel();
        assert!(take.phase() == Phase::Idle);
        assert_eq!(fs::metadata(path)?.len(), size);
        Ok(())
    }

    #[test]
    fn cancel_drains_without_placing_or_deleting() -> Result<()> {
        let (folder, mut ctl, _backend) = setup()?;
        let mut take = fake_take(&mut ctl)?;
        take.cancel();
        assert!(take.running());
        take.poll()?;
        assert!(take.phase() == Phase::Idle);
        assert!(folder.0.join("Take-test.wav").is_file());
        assert!(!ctl.undo_stack().is_dirty());
        Ok(())
    }

    #[test]
    fn replacement_after_stop_is_neither_imported_nor_deleted() -> Result<()> {
        let (_folder, mut ctl, _backend) = setup()?;
        let mut take = fake_take(&mut ctl)?;
        take.stop();
        take.poll()?;
        let path = take.path().unwrap().to_owned();
        let mut replacement = fs::read(&path)?;
        replacement[44] ^= 1;
        fs::write(&path, &replacement)?;
        assert!(take.commit(&mut ctl).is_err());
        assert!(take.phase() == Phase::Ready);
        take.cancel();
        assert_eq!(fs::read(path)?, replacement);
        assert!(!ctl.undo_stack().is_dirty());
        Ok(())
    }
}
