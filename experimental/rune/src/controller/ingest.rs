//! Place a verified resident audio file and publish one undoable command.
use super::*;
use rizz_core::{Clip, ConstantTempoMap};
use rizz_media::{ImportOptions, import::VerifiedSnapshot};

impl DocumentController {
    pub fn import_audio(&mut self, path: &Path, track: TrackId, tick: i64) -> Result<ClipId> {
        let target = self
            .project()
            .track(track)
            .context("Select a track first")?;
        rizz_engine::freeze::ensure_editable(target).map_err(anyhow::Error::msg)?;
        let path = path.canonicalize()?;
        let size = path.metadata()?.len();
        ensure!(
            path.is_file() && size <= self.import_remaining.min(64 << 20),
            "Import exceeds resident budget or 64 MiB per file"
        );
        let rate = self.audio.map.sample_rate();
        // Probe with the standard decoder; only the verified snapshot enters the cache.
        let probe = rizz_media::import_blocking(&path, &ImportOptions::default())?;
        let mut media = probe.media_ref()?;
        drop(probe);
        if let Some(dir) = self.source.parent()
            && let Ok(relative) = path.strip_prefix(dir)
            && let Some(name) = relative.to_str()
        {
            media = media.with_path_relative(Some(name.replace('\\', "/")));
        }
        let native = ConstantTempoMap::new(self.project().tempo(), media.native_rate())?;
        let duration = native.samples_to_ticks(Samples(i64::try_from(media.length_frames())?));
        let id = media.id();
        let clip = Clip::new(ClipId::new(), id, Ticks(tick), duration)?
            .with_name(path.file_stem().unwrap_or_default().to_string_lossy());
        let clip_id = clip.id();
        let staged = apply(
            self.project(),
            &EditCommand::AddMedia {
                media: media.clone(),
            },
        )?;
        let next = apply(&staged, &EditCommand::AddClip { track, clip })?;
        let limit = project::snapshot_limit(&next, rate)?;
        let frames = media.length_frames();
        let engine_frames = if rate == media.native_rate() {
            0
        } else {
            frames
                .checked_mul(rate.into())
                .context("Conversion too large")?
                .div_ceil(media.native_rate().into())
        };
        let cost = frames
            .checked_add(engine_frames)
            .and_then(|n| n.checked_mul(4 * u64::from(media.channels())))
            .context("Import too large")?;
        let remaining = self
            .import_remaining
            .checked_sub(cost)
            .context("Resident import budget exhausted")?;
        ensure!(
            remaining >= size && (engine_frames == 0 || remaining >= cost),
            "Insufficient conversion workspace"
        );
        let snapshot = VerifiedSnapshot::capture(&path, &media, limit.min(remaining))?;
        let options = ImportOptions {
            engine_rate: Some(rate),
            cache: Some(self.audio.cache.clone()),
            ..Default::default()
        };
        if let Err(e) = snapshot
            .import(options)
            .map_err(anyhow::Error::from)
            .and_then(|_| self.audio.rebuild(&next))
        {
            self.audio.cache.evict(id);
            return Err(e);
        }
        self.import_remaining = remaining;
        self.history.push("Import audio", next);
        Ok(clip_id)
    }
}
