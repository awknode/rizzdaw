//! One selected lane becomes one fresh, independently editable clip. No
//! document changes until the worker has rendered and decoded its new media.
use super::*;
use crate::{midi::MidiStudio, studio::write_print};
use rizz_core::Track;
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile,
    pan_gains,
};
use serde_json::{Value, json};
use std::collections::HashSet;

impl Media {
    pub(crate) fn consolidate(
        &mut self,
        editor: &DocumentController,
        folder: PathBuf,
        audio: &Audio,
    ) -> Result<(), String> {
        if editor.undo_stack().in_gesture() || self.importing() {
            return Err("Finish editing or importing before consolidating".into());
        }
        let plan = Arc::new(Plan::prepare(editor)?);
        let rate = audio.rate();
        let cache = audio.cache.clone();
        self.render_import(DropAt::Consolidate(plan.clone()), audio, move || {
            plan.render(folder, cache, rate)
        })
    }
}

pub(super) struct Plan {
    doc: Arc<Document>,
    track: TrackId,
    selection: Selection,
    clips: Vec<Arc<Clip>>,
    start: Ticks,
    end: Ticks,
    midi: Option<Value>,
}

impl Plan {
    fn prepare(editor: &DocumentController) -> Result<Self, String> {
        let doc = editor.document();
        let selection = editor.selection();
        let ids: HashSet<_> = selection.clips.iter().copied().collect();
        if ids.len() < 2 {
            return Err("Select two or more clips on one track".into());
        }
        let track = doc
            .tracks()
            .iter()
            .find(|t| t.clips().iter().any(|c| ids.contains(&c.id())))
            .ok_or("Selection changed. Reselect clips.")?;
        rizz_engine::freeze::ensure_editable(track)?;
        // Document order, including ties, is also the engine's layer order.
        let clips: Vec<_> = track
            .clips()
            .iter()
            .filter(|c| ids.contains(&c.id()))
            .cloned()
            .collect();
        if clips.len() != selection.clips.len() {
            return Err("Consolidate clips on one track at a time".into());
        }
        if clips.iter().any(|c| editor.is_linked(c.id())) {
            return Err("Unlink selected clips before consolidating them.".into());
        }
        let start = clips[0].start();
        let end = clips
            .iter()
            .map(|c| c.end())
            .max()
            .ok_or("No clips selected")?;
        if track
            .clips()
            .iter()
            .any(|c| !ids.contains(&c.id()) && c.start() < end && c.end() > start)
        {
            return Err(
                "An unselected clip lies inside this range. Include it or move it first.".into(),
            );
        }
        let midi = if clips.iter().any(|c| c.passthrough().as_json().is_some()) {
            Some(join_notes(doc, &clips, start, end)?.save())
        } else {
            None
        };
        Ok(Self {
            doc: doc.clone(),
            track: track.id(),
            selection,
            clips,
            start,
            end,
            midi,
        })
    }

    fn render(
        &self,
        folder: PathBuf,
        cache: Arc<MediaCache>,
        rate: u32,
    ) -> Result<PathBuf, String> {
        let frames = if let Some(data) = &self.midi {
            let mut roll = MidiStudio::default();
            roll.restore(data)?;
            roll.render(self.doc.tempo().get(), rate)?
        } else {
            self.render_audio(cache, rate)?
        };
        let folder = std::path::absolute(folder).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let path = folder.join(format!("Consolidated {}.wav", uuid::Uuid::new_v4()));
        write_print(&path, &frames, rate)?;
        Ok(path)
    }

    fn render_audio(&self, cache: Arc<MediaCache>, rate: u32) -> Result<Vec<[f32; 2]>, String> {
        let map = ConstantTempoMap::new(self.doc.tempo(), rate).map_err(|e| e.to_string())?;
        let first = map.ticks_to_samples(self.start).get();
        let length = map.ticks_to_samples(self.end).get() - first;
        if !(1..=12_000_000).contains(&length) {
            return Err("Choose an audio range of 1 to 12 million frames".into());
        }
        // Isolate the clip stage: bake source offsets, fades, clip gains and
        // latest-wins overlaps, never track/master processing or automation.
        let track = Track::new(self.track, "Dry", Rgb::new(0, 0, 0)).with_clips(self.clips.clone());
        let mut dry = Document::new(self.doc.meta().clone())
            .with_tempo(self.doc.tempo())
            .with_track(Arc::new(track));
        for clip in &self.clips {
            if !cache.contains(clip.media(), rate) {
                return Err("Audio unavailable. Locate missing files or wait for decoding.".into());
            }
            let media = self
                .doc
                .media()
                .get(&clip.media())
                .ok_or("Missing audio reference")?;
            dry = dry.with_media(media.clone());
        }
        let plan = compile(
            &dry,
            &MediaCacheProvider::new(cache),
            &DspProcessorFactory::new(),
            &NoPlugins,
            EngineConfig::new(rate, 512),
        )
        .map_err(|e| e.to_string())?;
        let mut renderer = OfflineRenderer::new(Arc::new(plan), 512).map_err(|e| e.to_string())?;
        renderer.start_at(first);
        // Undo the centered track's pan law before returning to the real lane.
        let (gl, gr) = pan_gains(0.);
        let mut frames = Vec::with_capacity(length as usize);
        let (mut left, mut right) = ([0.; 512], [0.; 512]);
        while frames.len() < length as usize {
            let n = (length as usize - frames.len()).min(left.len());
            renderer.render_into(&mut left[..n], &mut right[..n]);
            frames.extend((0..n).map(|i| [left[i] / gl, right[i] / gr]));
        }
        Ok(frames)
    }

    pub(super) fn commit(
        &self,
        editor: &mut DocumentController,
        media: &MediaRef,
    ) -> Result<(), String> {
        if editor.selection() != self.selection || !Arc::ptr_eq(editor.document(), &self.doc) {
            return Err("Project or selection changed. Consolidation canceled.".into());
        }
        let id = ClipId::new();
        let mut clip = Clip::new(id, media.id(), self.start, self.end - self.start)
            .map_err(|e| e.to_string())?
            .with_color(self.clips[0].color())
            .with_name("Consolidated audio");
        if let Some(midi) = &self.midi {
            clip = pattern::attach(clip, json!({}), midi)
                .with_name("Consolidated MIDI")
                .with_gain_db(self.clips[0].gain_db())
                .map_err(|e| e.to_string())?;
        }
        let mut next = editor.clone();
        next.apply(ModelAction::BeginGesture("Consolidate clips".into()))?;
        next.apply(ModelAction::Edit(EditCommand::AddMedia {
            media: media.clone(),
        }))?;
        next.apply(ModelAction::Edit(EditCommand::DeleteClips {
            clips: self.selection.clips.clone(),
        }))?;
        next.apply(ModelAction::Edit(EditCommand::AddClip {
            track: self.track,
            clip,
        }))?;
        next.apply(ModelAction::EndGesture)?;
        next.apply(ModelAction::Select(Selection::single(id, self.track)))?;
        *editor = next;
        Ok(())
    }
}

fn join_notes(
    doc: &Document,
    clips: &[Arc<Clip>],
    start: Ticks,
    end: Ticks,
) -> Result<MidiStudio, String> {
    if clips.windows(2).any(|pair| pair[0].end() > pair[1].start()) {
        return Err("Choose non-overlapping MIDI clips".into());
    }
    if clips.iter().any(|clip| {
        clip.gain_db() != clips[0].gain_db()
            || clip.fade_in() != Ticks::ZERO
            || clip.fade_out() != Ticks::ZERO
    }) {
        return Err("MIDI clips need matching gains and no fades".into());
    }
    let offset = |clip: &Clip| {
        let media = doc.media().get(&clip.media())?;
        let map = ConstantTempoMap::new(doc.tempo(), media.native_rate()).ok()?;
        Some(map.samples_to_ticks(clip.source_offset()).get())
    };
    // Reunite contiguous slices of one source before clipping notes. Otherwise
    // splitting through a held note would add an attack when joining it again.
    let runs = clips.chunk_by(|a, b| {
        a.end() == b.start()
            && a.media() == b.media()
            && a.passthrough() == b.passthrough()
            && offset(a)
                .zip(offset(b))
                .is_some_and(|(x, y)| y - x == a.length().get())
    });
    let windows = runs.map(|run| {
        let clip = &run[0];
        let unsupported = "Select only plain audio or only compatible synth MIDI clips";
        let data: Value = serde_json::from_str(clip.passthrough().as_json().ok_or(unsupported)?)
            .map_err(|_| unsupported)?;
        if data.get(pattern::KEY).is_none()
            || data.as_object().is_none_or(|fields| fields.len() != 1)
        {
            return Err(unsupported.into());
        }
        let mut roll = MidiStudio::default();
        pattern::restore(&mut roll, &data)?;
        Ok((
            roll,
            (clip.start() - start).get(),
            offset(clip).ok_or("Missing MIDI backing reference")?,
            (run[run.len() - 1].end() - clip.start()).get(),
        ))
    });
    MidiStudio::join((end - start).get(), windows)
}
