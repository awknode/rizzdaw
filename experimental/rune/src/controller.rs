//! Framework-independent project and audio controller.

mod audio;
mod project;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use rizz_core::document::MAX_CLIP_GAIN_DB;
use rizz_core::edit::{EditCommand, TrackMix, apply};
use rizz_core::engine_api::TransportCmd;
use rizz_core::undo::UndoStack;
use rizz_core::{ClipId, Db, Document, MediaId, Samples, Ticks, TimeMap, TrackId};
use rizz_media::DecodedBuffer;
use rizz_persist::Extensions;

use audio::Audio;
pub use audio::Telemetry;

/// Non-RT owner. Keep the document private so the graph cannot fall behind edits.
pub struct DocumentController {
    audio: Audio,
    history: UndoStack,
    source: PathBuf,
    extensions: Extensions,
    warnings: Vec<String>,
}

pub type Controller = DocumentController;

impl DocumentController {
    /// Blocking load. `null_audio` uses the real engine on a timed null driver.
    pub fn open(path: impl AsRef<Path>, null_audio: bool) -> Result<Self> {
        let source = std::path::absolute(path)?;
        let loaded = project::load(&source)?;
        let mut warnings = loaded.warnings.iter().map(|w| format!("{w:?}")).collect();
        let audio = Audio::start(&loaded.document, &source, null_audio, &mut warnings)?;
        Ok(Self {
            audio,
            history: UndoStack::new(loaded.document),
            source,
            extensions: loaded.extensions,
            warnings,
        })
    }

    pub fn project(&self) -> &Arc<Document> {
        self.history.current()
    }

    pub fn source(&self) -> &Path {
        &self.source
    }

    pub fn extensions(&self) -> &Extensions {
        &self.extensions
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn native_audio(&self, media: MediaId) -> Option<Arc<DecodedBuffer>> {
        self.audio.cache.native(media)
    }

    pub fn undo_stack(&self) -> &UndoStack {
        &self.history
    }

    pub fn play(&mut self) -> Result<()> {
        self.audio.send(TransportCmd::Play)
    }

    pub fn stop(&mut self) -> Result<()> {
        self.audio.send(TransportCmd::Stop)
    }

    pub fn seek(&mut self, ticks: i64) -> Result<()> {
        let pos = Ticks(ticks);
        let samples = self.audio.map.ticks_to_samples(pos);
        ensure!(
            ticks >= 0 && samples < Samples(i64::MAX / 2),
            "seek out of range"
        );
        self.audio.send(TransportCmd::Seek(pos))
    }

    pub fn telemetry(&mut self) -> Telemetry {
        self.audio.telemetry()
    }

    pub fn begin_gesture(&mut self, label: impl Into<String>) {
        self.history.begin_gesture(label);
    }

    pub fn end_gesture(&mut self) {
        self.history.end_gesture();
    }

    pub fn set_volume(&mut self, track: TrackId, db: f32) -> Result<()> {
        let volume = Db::new(db).context("invalid track volume")?;
        if self
            .project()
            .track(track)
            .is_some_and(|t| t.volume_db() == volume)
        {
            return self.audio.ensure_ready();
        }
        self.edit(EditCommand::SetTrackMix {
            track,
            mix: TrackMix::Volume(volume),
        })
    }

    pub fn set_pan(&mut self, track: TrackId, pan: f32) -> Result<()> {
        if self.project().track(track).is_some_and(|t| t.pan() == pan) {
            return self.audio.ensure_ready();
        }
        self.edit(EditCommand::SetTrackMix {
            track,
            mix: TrackMix::Pan(pan),
        })
    }

    pub fn set_clip_gain(&mut self, clip: ClipId, db: f32) -> Result<()> {
        // CR-011: validate requests even if the existing level would be unchanged.
        let (track, current) = self
            .project()
            .tracks()
            .iter()
            .find_map(|t| t.clip(clip).map(|c| (t, c)))
            .context("clip not found")?;
        rizz_engine::freeze::ensure_editable(track).map_err(anyhow::Error::msg)?;
        let gain_db = Db::new(db).context("invalid clip gain")?;
        ensure!(
            gain_db == Db::NEG_INF || (-120.0..=MAX_CLIP_GAIN_DB).contains(&db),
            "clip gain must be -120 to +{MAX_CLIP_GAIN_DB} dB or -inf"
        );
        if current.gain_db() == gain_db {
            return self.audio.ensure_ready();
        }
        self.edit(EditCommand::SetClipGain { clip, gain_db })
    }

    fn edit(&mut self, command: EditCommand) -> Result<()> {
        let next = apply(self.project(), &command)?;
        if !self.audio.fast_mix(&command)? {
            self.audio.rebuild(&next)?;
        }
        self.history.push(command.label(), next);
        Ok(())
    }

    pub fn undo(&mut self) -> Result<bool> {
        self.restore(UndoStack::undo)
    }

    pub fn redo(&mut self) -> Result<bool> {
        self.restore(UndoStack::redo)
    }

    fn restore(&mut self, step: fn(&mut UndoStack) -> Option<Arc<Document>>) -> Result<bool> {
        // Only commit history once the engine has accepted the replacement.
        let mut staged = self.history.clone();
        let Some(next) = step(&mut staged) else {
            // An empty undo/redo still ends an open gesture.
            self.history = staged;
            return Ok(false);
        };
        self.audio.rebuild(&next)?;
        self.history = staged;
        Ok(true)
    }

    /// Publish a fresh sibling; leave source path and dirty state alone.
    pub fn save_copy(&self) -> Result<PathBuf> {
        let name = format!("Rune Copy {}.rizz", rizz_core::ProjectId::new());
        self.save_copy_to(self.source.with_file_name(name))
    }

    pub fn save_copy_to(&self, path: impl AsRef<Path>) -> Result<PathBuf> {
        project::publish(
            &self.source,
            path.as_ref(),
            self.project(),
            &self.extensions,
        )
    }
}
