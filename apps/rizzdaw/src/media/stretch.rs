//! Render just the audible source range, before clip gain/fades. The engine
//! sees an ordinary imported WAV and never has to stretch in real time.
use super::*;
use rizz_core::TempoBpm;
use rizz_media::DecodedBuffer;
use rizz_media::stretch::{Estimate, Transform, estimate, process};
use std::{fs, io::BufWriter};

mod native;
mod workers;
pub(crate) use native::Native;
pub(crate) use workers::Workers;

#[cfg(test)]
mod tests;

const STALE: &str = "Clip, source or tempo changed. Select the audio clip and render again.";

struct Ticket {
    generation: u64,
    // Keep the exact scan, not a fresh lookup by ID or hash. A live reader
    // can invalidate it after the worker's final filesystem check.
    source: Option<rizz_media::stream::Source>,
}

#[derive(Clone)]
pub(crate) struct Edit {
    track: TrackId,
    original: Arc<Clip>,
    media: Arc<MediaRef>,
    // Only the queued publication owns this ticket. Dropping the batch,
    // invalidating the binding or pressing Stop cancels the worker too.
    ticket: Option<Arc<Ticket>>,
    pub(super) publish: Option<std::sync::mpsc::SyncSender<()>>,
    tempo: TempoBpm,
    length: Ticks,
    transform: Transform,
}

impl Media {
    fn pending_stretch(&mut self) -> Option<&mut Edit> {
        self.loading
            .iter_mut()
            .find_map(|batch| match &mut batch.drop {
                Some(DropAt::Stretch(edit)) => Some(edit),
                _ => None,
            })
    }

    pub(crate) fn printing_stretch(&self) -> bool {
        self.loading.iter().any(
            |batch| matches!(&batch.drop, Some(DropAt::Stretch(edit)) if edit.ticket.is_some()),
        )
    }

    pub(crate) fn stop_stretch(&mut self) {
        if let Some(edit) = self.pending_stretch() {
            edit.cancel();
        }
    }

    pub(crate) fn refresh_stretch(&mut self, doc: &Document, generation: u64) {
        if let Some(edit) = self.pending_stretch()
            && (!edit.current(generation) || !edit.matches(doc))
        {
            edit.cancel();
        }
    }

    pub(crate) fn print_stretch(
        &mut self,
        mut edit: Edit,
        source: Native,
        generation: u64,
        folder: PathBuf,
        audio: &Audio,
    ) -> Result<(), String> {
        let t = &edit.transform;
        if edit.original.length() == edit.length
            && t.pitch_cents() == 0
            && !t.reverse
            && t.markers.iter().all(|m| m.source == m.destination)
        {
            return Err("Choose a different duration, pitch, direction or warp position.".into());
        }
        source.verify(&edit.media)?;
        let snapshot = edit.clone();
        let ticket = Arc::new(Ticket {
            generation,
            source: match &source {
                Native::Resident(_) => None,
                Native::Paged(binding) => Some(binding.clone()),
            },
        });
        let worker = Arc::downgrade(&ticket);
        edit.ticket = Some(ticket);
        self.render_import(DropAt::Stretch(edit), audio, move || {
            // Prepare the destination on the worker even on early cancellation.
            fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            snapshot
                .render(&source, folder, &|| worker.strong_count() != 0)
                .map_err(|error| format!("Audio clip unchanged · {error}"))
        })
    }
}

impl Edit {
    fn cancel(&mut self) {
        // The ticket stops processing; disconnecting the decision channel
        // releases a finished worker even when polling this batch is deferred.
        self.ticket = None;
        self.publish = None;
    }

    fn current(&self, generation: u64) -> bool {
        self.ticket.as_ref().is_some_and(|ticket| {
            ticket.generation == generation
                && ticket.source.as_ref().is_none_or(|s| !s.is_invalidated())
        })
    }

    pub(crate) fn new(
        doc: &Document,
        clip: ClipId,
        ratio: f64,
        transform: Transform,
    ) -> Result<Self, String> {
        transform.validate()?;
        if !(0.5..=2.).contains(&ratio) {
            return Err("Choose 50–200% duration.".into());
        }
        let (track, original) = doc
            .tracks()
            .iter()
            .find_map(|t| t.clip(clip).map(|c| (t, c.clone())))
            .ok_or(STALE)?;
        rizz_engine::freeze::ensure_editable(track)?;
        if let Some(json) = original.passthrough().as_json() {
            let data: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
            if data.get("org.rizzdaw.pattern").is_some() || data.get("org.rizzdaw.rack").is_some() {
                return Err("Choose an audio clip, not an editable pattern.".into());
            }
            if data.get(rizz_ui::model::linked::KEY).is_some() {
                return Err("Unlink the clip before stretching its trimmed range.".into());
            }
            if !data.is_object()
                || data.get("org.rizzdaw.comp.v1").is_some()
                || data.get("org.rizzdaw.crossfade.v1").is_some()
            {
                return Err("Choose a plain audio clip without comp or crossfade data.".into());
            }
        }
        let length = Ticks((original.length().get() as f64 * ratio).round() as i64);
        original
            .start()
            .get()
            .checked_add(length.get().max(original.length().get()))
            .ok_or("Clip is too long")?;
        Ok(Self {
            track: track.id(),
            media: doc.media().get(&original.media()).ok_or(STALE)?.clone(),
            ticket: None,
            publish: None,
            original,
            tempo: doc.tempo(),
            length,
            transform,
        })
    }

    pub(crate) fn rate(&self) -> u32 {
        self.media.native_rate()
    }

    pub(crate) fn media_id(&self) -> MediaId {
        self.original.media()
    }

    fn matches(&self, doc: &Document) -> bool {
        doc.tempo() == self.tempo
            && doc.media().get(&self.media_id()) == Some(&self.media)
            && doc
                .track(self.track)
                .and_then(|lane| lane.clip(self.original.id()))
                == Some(&self.original)
    }

    fn range(&self) -> Result<(usize, usize, usize), String> {
        let map = ConstantTempoMap::new(self.tempo, self.rate()).map_err(|e| e.to_string())?;
        let start = self.original.start();
        let frames = |length| {
            let n = map.ticks_to_samples(start + length).get() - map.ticks_to_samples(start).get();
            // Bound temporary planar buffers even for hostile project lengths.
            if !(16..=16_000_000).contains(&n) {
                return Err("Render a clip between 16 and 16 million native frames.".to_owned());
            }
            Ok(n as usize)
        };
        let offset = usize::try_from(self.original.source_offset().get()).map_err(|_| STALE)?;
        let input = frames(self.original.length())?;
        let output = frames(self.length)?;
        if offset as u64 >= self.media.length_frames() {
            return Err("The clip starts past the end of its media. Trim the clip first.".into());
        }
        Ok((offset, input, output))
    }

    pub(crate) fn estimate(
        &self,
        source: &Native,
        active: &dyn Fn() -> bool,
    ) -> Result<Estimate, String> {
        source.verify(&self.media)?;
        let (offset, input, _) = self.range()?;
        let frames = input.min((self.rate() as usize).saturating_mul(30));
        source.with_trim(offset, frames, active, |buffer, start| {
            Ok(estimate(buffer, start, frames))
        })
    }

    fn transform<T>(
        &self,
        source: &Native,
        active: &dyn Fn() -> bool,
        finish: impl FnOnce(Vec<Vec<f32>>) -> Result<T, String>,
    ) -> Result<T, String> {
        source.verify(&self.media)?;
        let (offset, input, output) = self.range()?;
        source.with_trim(offset, input, active, |buffer, start| {
            let channels = process(buffer, start, input, output, &self.transform)?;
            native::check(active)?;
            finish(channels)
        })
    }

    pub(crate) fn audio(
        &self,
        source: &Native,
        active: &dyn Fn() -> bool,
    ) -> Result<Vec<Vec<f32>>, String> {
        self.transform(source, active, Ok)
    }

    fn render(
        &self,
        source: &Native,
        folder: PathBuf,
        active: &dyn Fn() -> bool,
    ) -> Result<PathBuf, String> {
        let mut partial = self.transform(source, active, |channels| {
            let folder = std::path::absolute(folder).map_err(|e| e.to_string())?;
            fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            let path = folder.join(format!("Stretch {}.wav", uuid::Uuid::new_v4()));
            let file =
                fs::File::create_new(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let partial = Unpublished(Some(path.clone()));
            write(file, self.rate(), &channels).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(partial)
        })?;
        partial.0.take().ok_or_else(|| STALE.into())
    }

    pub(super) fn commit(
        &self,
        editor: &mut DocumentController,
        media: &MediaRef,
        generation: u64,
    ) -> Result<(), String> {
        let doc = editor.document();
        let old = &self.original;
        let lane = doc.track(self.track).ok_or(STALE)?;
        rizz_engine::freeze::ensure_editable(lane)?;
        if !self.matches(doc) {
            return Err(STALE.into());
        }
        if !self.current(generation) {
            return Err("Stretch cancelled or source reloaded. Clip unchanged.".into());
        }
        let scale = |fade: Ticks| {
            let n = i128::from(old.length().get());
            Ticks(((i128::from(fade.get()) * i128::from(self.length.get()) + n / 2) / n) as i64)
        };
        let fade_in = scale(old.fade_in());
        let fade_out = scale(old.fade_out()).min(self.length - fade_in);
        let clip = Clip::new(old.id(), media.id(), old.start(), self.length)
            .and_then(|c| c.with_gain_db(old.gain_db()))
            .and_then(|c| c.with_fades(fade_in, fade_out, old.fade_shape()))
            .map_err(|e| e.to_string())?
            .with_color(old.color())
            .with_name(old.name())
            .with_passthrough(old.passthrough().clone());
        // AddClip sorts after ties. Reinsert the rest of this tie group too,
        // so updating a covered clip does not bring it to the foreground.
        let mut replacements = vec![clip];
        replacements.extend(
            lane.clips()
                .iter()
                .skip_while(|c| c.id() != old.id())
                .skip(1)
                .take_while(|c| c.start() == old.start())
                .map(|c| (**c).clone()),
        );
        let mut next = editor.clone();
        next.apply(ModelAction::BeginGesture("Stretch & pitch".into()))?;
        next.apply(ModelAction::Edit(EditCommand::DeleteClips {
            clips: replacements.iter().map(Clip::id).collect(),
        }))?;
        next.apply(ModelAction::Edit(EditCommand::AddMedia {
            media: media.clone(),
        }))?;
        for clip in replacements {
            next.apply(ModelAction::Edit(EditCommand::AddClip {
                track: self.track,
                clip,
            }))?;
        }
        next.apply(ModelAction::EndGesture)?;
        next.apply(ModelAction::Select(editor.selection()))?;
        // Building the edit can take time. Recheck the shared atomic latch
        // at the publication boundary without touching disk on the UI thread.
        if !self.current(generation) {
            return Err(STALE.into());
        }
        // No fallible edits after this point. Only this acknowledgement
        // disarms the file guard held by the print worker.
        self.publish
            .as_ref()
            .ok_or(STALE)?
            .try_send(())
            .map_err(|_| "Stretch worker stopped before publication.")?;
        *editor = next;
        Ok(())
    }
}

fn write(file: fs::File, rate: u32, channels: &[Vec<f32>]) -> hound::Result<()> {
    let spec = hound::WavSpec {
        channels: channels.len() as u16,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::new(BufWriter::new(file), spec)?;
    for i in 0..channels[0].len() {
        for channel in channels {
            writer.write_sample(channel[i])?;
        }
    }
    writer.finalize()
}
