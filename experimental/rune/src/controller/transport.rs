//! Persistent transport edits. The submitted plan carries both the map and
//! loop; a separate runtime loop override would race plan replacement.

use anyhow::{Result, ensure};
use rizz_core::{ConstantTempoMap, Samples, TempoBpm, Ticks, TimeMap, edit::EditCommand};

use super::DocumentController;

// Apply seek's sample-domain limit to both new ranges and existing ranges
// being retimed. Otherwise a slower tempo could saturate both endpoints.
fn check_loop_end(map: &ConstantTempoMap, end: Ticks) -> Result<()> {
    ensure!(
        map.ticks_to_samples(end) < Samples(i64::MAX / 2),
        "loop end out of range"
    );
    Ok(())
}

impl DocumentController {
    /// Change the project tempo (20–999 BPM). Frozen prints require thawing
    /// first; native instrument patterns are recompiled at the new tempo.
    pub fn set_tempo(&mut self, bpm: f64) -> Result<()> {
        for track in self.project().tracks() {
            rizz_engine::freeze::ensure_editable(track).map_err(anyhow::Error::msg)?;
        }
        if self.project().tempo().get() == bpm {
            return self.audio.ensure_ready();
        }
        // A retained Forge print binds the exact tempo into its render key.
        // Even a disabled typed slot must pass that check on save. Letting
        // it fall back to stale PCM here would leave an unsavable snapshot.
        for track in self.project().tracks() {
            ensure!(
                track.native_instrument().is_none() || super::forge::live_midi(track),
                "Forge print on {} requires a new print at the target tempo. Change tempo before assigning the print or use live MIDI.",
                track.name()
            );
        }
        // Comp cuts store native sample offsets against tick positions.
        self.ensure_no_comps()?;
        if let Some((_, end)) = self.project().loop_range() {
            let map = ConstantTempoMap::new(TempoBpm::new(bpm)?, self.audio.map.sample_rate())?;
            check_loop_end(&map, end)?;
        }
        self.apply_drum_tempo(bpm)
    }

    /// Replace the half-open tick range. Pass the existing range to disable
    /// without clearing it, or `(None, false)` to clear it.
    pub fn set_loop(&mut self, range: Option<(i64, i64)>, enabled: bool) -> Result<()> {
        let range = range.map(|(start, end)| (Ticks(start), Ticks(end)));
        if let Some((_, end)) = range {
            check_loop_end(&self.audio.map, end)?;
        }
        // A file can load with an enabled but missing range (core warning).
        // Let core reject that request even when it matches the document.
        if (!enabled || range.is_some())
            && self.project().loop_range() == range
            && self.project().loop_enabled() == enabled
        {
            return self.audio.ensure_ready();
        }
        self.edit(EditCommand::SetLoop { range, enabled })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rizz_audio_io::fake::{FakeBackend, FakeDevice};
    use rizz_core::{Document, ProjectId, ProjectMeta};

    use super::*;
    use crate::controller::Audio;

    // Manually drive block boundaries, including the interval between a
    // successful submission and its installation. No sleeps or device I/O.
    fn controller() -> Result<(DocumentController, FakeBackend)> {
        let doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Transport",
            "2026-01-01T00:00:00Z",
            "0.1.0",
        ));
        let backend = FakeBackend::new();
        backend.add_device(FakeDevice::new("test", "Test"));
        backend.set_default(Some("test"));
        let source = std::env::temp_dir().join("transport.rizz");
        let mut warnings = Vec::new();
        let audio = Audio::with_backend(
            &doc,
            &source,
            false,
            &mut warnings,
            Box::new(backend.clone()),
        )?;
        let ctl = DocumentController {
            auto_crossfade: false,
            import_remaining: 256 << 20,
            audio,
            history: crate::controller::History::new(Arc::new(doc)),
            source,
            extensions: Default::default(),
            warnings,
            browser_import: None,
            forge_job: None,
        };
        Ok((ctl, backend))
    }

    #[test]
    fn tempo_seek_and_history_follow_the_installed_map() -> Result<()> {
        let (mut ctl, backend) = controller()?;
        ctl.seek(960)?;
        backend.render(256).unwrap();
        assert_eq!(ctl.telemetry().status.position_samples, 24_000);
        ctl.set_tempo(60.0)?;
        assert_eq!(ctl.telemetry().position_ticks, 960); // still at 120 BPM
        assert_eq!(ctl.audio.map.ticks_to_samples(Ticks(960)), Samples(48_000));
        backend.render(256).unwrap();
        assert_eq!(ctl.telemetry().status.position_samples, 48_000);
        assert_eq!(ctl.telemetry().position_ticks, 960);

        assert!(ctl.undo()?);
        ctl.seek(1920)?;
        backend.render(256).unwrap();
        assert_eq!(ctl.telemetry().status.position_samples, 48_000);
        assert_eq!(ctl.telemetry().position_ticks, 1920);
        assert_eq!(ctl.audio.map.ticks_to_samples(Ticks(960)), Samples(24_000));
        ctl.set_tempo(120.0)?;
        assert!(!ctl.undo_stack().is_dirty());
        assert!(ctl.redo()?);
        backend.render(256).unwrap();
        assert_eq!(ctl.telemetry().status.position_samples, 96_000);
        assert_eq!(ctl.telemetry().position_ticks, 1920);
        assert_eq!(ctl.audio.map.ticks_to_samples(Ticks(960)), Samples(48_000));
        Ok(())
    }

    #[test]
    fn replacing_disabling_and_restoring_loop_changes_playback() -> Result<()> {
        let (mut ctl, backend) = controller()?;
        ctl.set_loop(Some((0, 960)), true)?;
        ctl.set_loop(Some((480, 960)), true)?;
        ctl.seek(950)?;
        ctl.play()?;
        backend.render(500).unwrap(); // 250 frames before the wrap and 250 after
        assert_eq!(ctl.telemetry().position_ticks, 490);
        assert!(ctl.undo()?);
        ctl.seek(950)?;
        backend.render(500).unwrap();
        assert_eq!(ctl.telemetry().position_ticks, 10);
        ctl.set_loop(Some((0, 960)), true)?;
        assert!(ctl.redo()?);
        ctl.set_tempo(60.0)?;
        ctl.seek(950)?;
        backend.render(750).unwrap();
        assert_eq!(ctl.telemetry().position_ticks, 485);

        ctl.set_loop(Some((480, 960)), false)?;
        assert_eq!(ctl.project().loop_range(), Some((Ticks(480), Ticks(960))));
        ctl.seek(950)?;
        backend.render(750).unwrap();
        assert_eq!(ctl.telemetry().position_ticks, 965);
        ctl.set_loop(None, false)?;
        assert_eq!(ctl.project().loop_range(), None);
        Ok(())
    }

    #[test]
    fn slowing_down_cannot_saturate_a_previously_valid_loop() -> Result<()> {
        let (mut ctl, _backend) = controller()?;
        let end = 100_000_000_000_000_000;
        ctl.set_loop(Some((end - 960, end)), true)?;
        assert!(ctl.set_tempo(20.0).is_err());
        assert!(ctl.undo()?);
        ctl.set_tempo(20.0)?;
        assert!(ctl.seek(end).is_err());
        assert!(ctl.set_loop(Some((0, end)), true).is_err());
        Ok(())
    }

    #[test]
    fn invalid_requests_and_rejected_submissions_leave_history_and_map_intact() -> Result<()> {
        let (mut ctl, _backend) = controller()?;
        for bpm in [f64::NAN, 19.0, 1000.0] {
            assert!(ctl.set_tempo(bpm).is_err());
        }
        for range in [
            None,
            Some((-1, 1)),
            Some((0, 0)),
            Some((2, 1)),
            Some((0, i64::MAX)),
        ] {
            assert!(ctl.set_loop(range, true).is_err());
        }
        assert!(!ctl.undo_stack().can_undo());

        // Leave the initial plan queued, then fill the remaining slots.
        for n in 1..rizz_engine::EngineConfig::new(48_000, 4096).plan_queue_capacity {
            ctl.set_tempo(120.0 + n as f64)?;
        }
        let before = ctl.project().clone();
        assert!(ctl.set_tempo(60.0).is_err());
        assert!(ctl.set_loop(Some((0, 960)), true).is_err());
        assert!(ctl.undo().is_err());
        assert!(Arc::ptr_eq(ctl.project(), &before));
        assert_eq!(ctl.audio.map.tempo(), before.tempo());
        assert!(!ctl.undo_stack().can_redo());
        Ok(())
    }
}
