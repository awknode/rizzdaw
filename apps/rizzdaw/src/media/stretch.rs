//! Render just the audible source range, before clip gain/fades. The engine
//! sees an ordinary imported WAV and never has to stretch in real time.
use super::*;
use rizz_core::TempoBpm;
use rizz_media::DecodedBuffer;
use rizz_media::stretch::{Transform, process};
use rizz_ui::views::arrange::Stretch;
use std::{fs, io::BufWriter};

#[cfg(test)]
mod tests;

const STALE: &str = "Clip or tempo changed. Select the audio clip and render again.";

#[derive(Clone)]
pub(crate) struct Edit {
    track: TrackId,
    original: Arc<Clip>,
    tempo: TempoBpm,
    length: Ticks,
    transform: Transform,
}

impl Media {
    pub(crate) fn stretch(
        &mut self,
        request: Stretch,
        doc: &Document,
        folder: PathBuf,
        audio: &Audio,
    ) -> Result<(), String> {
        let edit = Edit::new(
            doc,
            request.clip,
            f64::from(request.percent) / 100.,
            Transform {
                semitones: request.semitones,
                ..Default::default()
            },
        )?;
        self.print_stretch(edit, folder, audio)
    }

    pub(crate) fn print_stretch(
        &mut self,
        edit: Edit,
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
        let source = audio
            .cache
            .native(edit.original.media())
            .ok_or("Wait for audio to load or locate the missing file.")?;
        let snapshot = edit.clone();
        self.render_import(DropAt::Stretch(edit), audio, move || {
            snapshot
                .render(&source, folder)
                .map_err(|error| format!("Audio clip unchanged · {error}"))
        })
    }
}

impl Edit {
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
            original,
            tempo: doc.tempo(),
            length,
            transform,
        })
    }

    pub(crate) fn range(&self, source: &DecodedBuffer) -> Result<(usize, usize, usize), String> {
        let map =
            ConstantTempoMap::new(self.tempo, source.sample_rate()).map_err(|e| e.to_string())?;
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
        if offset >= source.frames() {
            return Err("The clip starts past the end of its media. Trim the clip first.".into());
        }
        Ok((offset, input, output))
    }

    pub(crate) fn audio(&self, source: &DecodedBuffer) -> Result<Vec<Vec<f32>>, String> {
        let (offset, input, output) = self.range(source)?;
        process(source, offset, input, output, &self.transform)
    }

    fn render(&self, source: &DecodedBuffer, folder: PathBuf) -> Result<PathBuf, String> {
        let channels = self.audio(source)?;
        let folder = std::path::absolute(folder).map_err(|e| e.to_string())?;
        fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let path = folder.join(format!("Stretch {}.wav", uuid::Uuid::new_v4()));
        let file = fs::File::create_new(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut partial = Unpublished(Some(path.clone()));
        write(file, source.sample_rate(), &channels)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        partial.0 = None;
        Ok(path)
    }

    pub(super) fn commit(
        &self,
        editor: &mut DocumentController,
        media: &MediaRef,
    ) -> Result<(), String> {
        let doc = editor.document();
        let old = &self.original;
        let lane = doc.track(self.track).ok_or(STALE)?;
        rizz_engine::freeze::ensure_editable(lane)?;
        if doc.tempo() != self.tempo || lane.clip(old.id()) != Some(old) {
            return Err(STALE.into());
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
