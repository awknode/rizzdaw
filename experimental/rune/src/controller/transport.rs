//! Persistent transport edits. The submitted plan carries both the map and
//! loop; a separate runtime loop override would race plan replacement.

use anyhow::{Context, Result, ensure};
use rizz_core::{Clip, ConstantTempoMap, Samples, TempoBpm, Ticks, TimeMap, edit::EditCommand};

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

// Mirror schedule_clip: both endpoints round independently. A legacy
// overlong placement only played up to EOF, not its full tick duration.
#[derive(PartialEq, Eq)]
struct Played {
    frames: i64,
    fade_in: i64,
    fade_out: i64,
}

impl Played {
    fn measure(map: &ConstantTempoMap, clip: &Clip, available: i64) -> Self {
        let at = |tick| map.ticks_to_samples(tick).get();
        let start = at(clip.start());
        let end = at(clip.end());
        let frames = (end - start).min(available.max(0));
        Self {
            frames,
            fade_in: (at(clip.start() + clip.fade_in()) - start).min(frames),
            fade_out: (end - at(clip.end() - clip.fade_out())).min(frames),
        }
    }

    fn place(&self, map: &ConstantTempoMap, clip: &Clip) -> Result<Clip> {
        let start = map.ticks_to_samples(clip.start()).get();
        ensure!(
            self.frames > 0 && start < i64::MAX / 2 - self.frames,
            "Fixed audio outside playable range · move or trim the clip first"
        );
        let end = start + self.frames;
        let tick = |frame| map.samples_to_ticks(Samples(frame));
        let length = tick(end) - clip.start();
        let fade_in = tick(start + self.fade_in) - clip.start();
        let fade_out = tick(end) - tick(end - self.fade_out);
        ensure!(
            length > Ticks::ZERO,
            "Fixed audio shorter than a tick · choose a faster tempo"
        );
        clip.clone()
            .with_fades(Ticks::ZERO, Ticks::ZERO, clip.fade_shape())?
            .with_length(length)?
            .with_fades(fade_in, fade_out, clip.fade_shape())
            .map_err(|_| anyhow::anyhow!("Fixed audio fades no longer fit · shorten fades first"))
    }
}

impl DocumentController {
    /// Keep the beat anchor, source offset, played samples and fade envelopes.
    /// Require exact representation both on disk and in the resident plan.
    pub(super) fn fixed_audio_at_tempo(&self, clip: &Clip, tempo: TempoBpm) -> Result<Clip> {
        let media = self
            .project()
            .media()
            .get(&clip.media())
            .context("Missing fixed audio · relink the source first")?;
        let rate = media.native_rate();
        let offset = clip.source_offset().get();
        let available = i64::try_from(media.length_frames())? - offset;
        let old = ConstantTempoMap::new(self.project().tempo(), rate)?;
        let new = ConstantTempoMap::new(tempo, rate)?;
        let played = Played::measure(&old, clip, available);
        let next = played.place(&new, clip)?;
        // Check the *unclamped* proposal, including core's duration-only
        // validation. Rounding down loses a tail; rounding up leaks a trim.
        let proposed = Played::measure(&new, &next, i64::MAX);
        ensure!(
            proposed.frames >= played.frames,
            "Fixed audio would be shortened · choose another BPM or trim first"
        );
        ensure!(
            proposed.frames <= available && new.ticks_to_samples(next.length()).get() <= available,
            "Fixed audio would extend past the source · choose another BPM or trim first"
        );
        ensure!(
            proposed.frames == played.frames,
            "Fixed audio would expose extra samples · choose another BPM or trim first"
        );
        ensure!(
            proposed == played,
            "Fixed audio fades don't fit exactly · choose another BPM or clear fades first"
        );

        let engine = self.render_rate();
        let pcm = self
            .audio
            .cache
            .get(clip.media(), engine)
            .context("Missing fixed audio · relink the source first")?;
        let src =
            (i128::from(offset) * i128::from(engine) + i128::from(rate / 2)) / i128::from(rate);
        let remaining = i64::try_from(pcm.frames())? - i64::try_from(src)?;
        let target = ConstantTempoMap::new(tempo, engine)?;
        ensure!(
            target.ticks_to_samples(next.end()) < Samples(i64::MAX / 2)
                && Played::measure(&self.audio.map, clip, remaining)
                    == Played::measure(&target, &next, i64::MAX),
            "Fixed audio won't fit exactly at {engine} Hz · choose another BPM or trim first"
        );
        Ok(next)
    }

    /// Change the project tempo (20–999 BPM). Frozen prints require thawing
    /// first; native instrument patterns are recompiled at the new tempo.
    /// Fixed audio keeps its absolute duration, not its beat length.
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
        self.apply_clip_tempo(bpm)
    }

    fn stored_pass(&self) -> Result<(i64, i64, bool)> {
        self.ensure_midi_batch_ready()?;
        let doc = self.project();
        let (a, b) = doc
            .loop_range()
            .context("No stored loop · press L to set one")?;
        let (start, end) = (a.get(), b.get());
        ensure!(start >= 0 && end > start, "Invalid stored loop");
        Ok((start, end, doc.loop_enabled()))
    }

    /// Move by one complete musical pass. Reuse the adjoining tick boundary
    /// rather than adding a rounded sample duration on a fractional clock.
    pub fn shift_loop_pass(&mut self, forward: bool) -> Result<()> {
        let (start, end, enabled) = self.stored_pass()?;
        let span = end - start;
        let next = if forward {
            (end, end.checked_add(span).context("Loop end out of range")?)
        } else {
            ensure!(span <= start, "Previous pass starts before the song");
            (start - span, start)
        };
        self.set_loop(Some(next), enabled)
    }

    /// Scale from the first tick. Refuse a fractional midpoint so another
    /// doubling always recovers exactly the previous exclusive endpoint.
    pub fn scale_loop_pass(&mut self, double: bool) -> Result<()> {
        self.resize_pass(double, false)
    }

    /// Keep the exclusive release fixed while changing the lead into it.
    pub fn scale_loop_from_end(&mut self, double: bool) -> Result<()> {
        self.resize_pass(double, true)
    }

    fn resize_pass(&mut self, double: bool, from_end: bool) -> Result<()> {
        let (start, end, enabled) = self.stored_pass()?;
        let span = end - start;
        let next = if double {
            if from_end {
                ensure!(start >= span, "Doubled loop starts before the song");
                (start - span, end)
            } else {
                (
                    start,
                    end.checked_add(span).context("Loop end out of range")?,
                )
            }
        } else {
            ensure!(
                span % 2 == 0,
                "Cannot halve an odd loop of {span} ticks exactly"
            );
            let midpoint = start + span / 2;
            if from_end {
                (midpoint, end)
            } else {
                (start, midpoint)
            }
        };
        self.set_loop(Some(next), enabled)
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
    fn notes_loop_end_anchor_wraps_at_the_same_release_and_stops_at_origin() -> Result<()> {
        let (mut ctl, backend) = controller()?;
        assert!(ctl.scale_loop_from_end(false).is_err());
        ctl.set_loop(Some((337, 674)), true)?;
        let original = ctl.project().clone();
        ctl.scale_loop_from_end(true)?;
        assert_eq!(ctl.project().loop_range(), Some((Ticks(0), Ticks(674))));
        assert!(ctl.project().loop_enabled());
        let expanded = ctl.project().clone();
        let depth = ctl.undo_stack().undo_len();
        assert!(ctl.scale_loop_from_end(true).is_err());
        assert!(Arc::ptr_eq(&expanded, ctl.project()));
        assert_eq!(ctl.undo_stack().undo_len(), depth);
        ctl.seek(664)?;
        ctl.play()?;
        backend.render(500).unwrap();
        assert_eq!(ctl.telemetry().position_ticks, 10);
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&original, ctl.project()));
        assert!(ctl.scale_loop_from_end(false).is_err());
        assert!(ctl.redo()?);
        assert!(Arc::ptr_eq(&expanded, ctl.project()));
        Ok(())
    }

    #[test]
    fn notes_loop_shift_preserves_the_installed_clock_and_refuses_invalid_edges() -> Result<()> {
        let (mut ctl, backend) = controller()?;
        assert!(ctl.shift_loop_pass(true).is_err());
        ctl.set_loop(Some((0, 674)), true)?;
        let before = ctl.project().clone();
        let depth = ctl.undo_stack().undo_len();
        assert!(ctl.shift_loop_pass(false).is_err());
        assert!(Arc::ptr_eq(&before, ctl.project()));
        ctl.shift_loop_pass(true)?;
        assert_eq!(ctl.undo_stack().undo_len(), depth + 1);
        assert_eq!(ctl.project().loop_range(), Some((Ticks(674), Ticks(1348))));
        ctl.seek(1338)?;
        ctl.play()?;
        backend.render(500).unwrap();
        assert_eq!(ctl.telemetry().position_ticks, 684);
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        // At 25 frames/tick only the first pass fits the seek limit.
        ctl.set_loop(Some((0, 100_000_000_000_000_000)), false)?;
        let huge = ctl.project().clone();
        assert!(ctl.shift_loop_pass(true).is_err());
        assert!(ctl.scale_loop_pass(true).is_err());
        assert!(Arc::ptr_eq(&huge, ctl.project()));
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
