//! Editable synth and drum clips. The recipe travels with the clip, not the backing
//! media (which may be shared by many duplicates and undo snapshots).
use super::{MidiStudio, Studio, Tab, cursor, print};
use crate::{Session, midi::Tone, session::track_tone::assigned};
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, Document, MediaRef, Passthrough, TempoBpm, Ticks, TimeMap,
    TrackId,
};
use rizz_engine::freeze::ensure_editable;
use rizz_engine::rack::Rack;
use rizz_ui::model::{DocumentController, UiModel, linked};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};

pub(crate) const KEY: &str = "org.rizzdaw.pattern";
const STALE: &str = "MIDI clip changed or removed. Load the selected clip again.";
const STALE_DRUM: &str = "Open the drum clip from Arrange and keep it selected to update it.";
const RACK: &str = "org.rizzdaw.rack";

fn fields(clip: &Clip) -> Result<Value, String> {
    let text = clip.passthrough().as_json().ok_or("Not a MIDI clip")?;
    serde_json::from_str(text).map_err(|e| e.to_string())
}

pub(crate) fn restore(midi: &mut MidiStudio, data: &Value) -> Result<(), String> {
    let recipe = &data[KEY];
    if recipe["version"].as_u64() != Some(1)
        || recipe["instrument"] != "synth"
        || recipe.as_object().is_none_or(|o| o.len() != 3)
    {
        return Err("Not a supported synth MIDI clip".into());
    }
    midi.restore(&recipe["midi"])
}

/// Keep the exact source revision opened in the roll. Timeline-only changes
/// (move, trim, gain, etc.) are rebased at commit, never copied from here.
#[derive(Clone)]
pub(crate) struct Source(pub Arc<Clip>);

pub(super) struct Replacement {
    clip: Arc<Clip>,
    revision: u64,
}

pub(crate) type Outcome = Result<Source, String>;
pub(crate) type Pending = std::sync::mpsc::Receiver<Outcome>;

pub(super) struct Submission {
    reply: Pending,
    beat: Option<Rack>,
}

impl Submission {
    pub(super) fn midi(reply: Pending) -> Self {
        Self { reply, beat: None }
    }
}

pub(super) fn selected(session: &Session) -> Option<&Arc<Clip>> {
    let selection = session.selection();
    let [id] = selection.clips.as_slice() else {
        return None;
    };
    session.document().tracks().iter().find_map(|t| t.clip(*id))
}

impl Studio {
    pub fn open_selected_midi(&mut self, session: &Session) {
        if self.exclusive() || self.epoch != Some(session.studio_epoch()) {
            return;
        }
        self.switch(Some(Tab::Midi));
        if let Err(e) = self.load_midi(session) {
            self.status = e;
        }
    }

    pub(super) fn can_load(&self, session: &Session) -> bool {
        selected(session)
            .and_then(|c| c.passthrough().as_json())
            .is_some_and(|s| s.contains(KEY))
    }

    pub(super) fn can_update(&self, session: &Session) -> bool {
        self.source.as_ref().is_some_and(|src| {
            session.selection().clips == [src.0.id()] && src.current(session.document()).is_ok()
        })
    }

    fn check_roll(&self, session: &Session) -> Result<(), String> {
        if self.tab != Some(Tab::Midi)
            || self.epoch != Some(session.studio_epoch())
            || session.read_only()
            || self.protected.is_some()
            || self.exclusive()
        {
            return Err("MIDI clip editing unavailable".into());
        }
        Ok(())
    }

    pub(super) fn load_midi(&mut self, session: &Session) -> Result<(), String> {
        self.check_roll(session)?;
        let clip = selected(session).ok_or("Select one MIDI clip in Arrange")?;
        let data = fields(clip)?;
        let mut candidate = MidiStudio::default();
        restore(&mut candidate, &data)?;
        let draft = self.midi.save();
        if draft != data[KEY]["midi"] {
            if draft["notes"].as_array().is_some_and(|n| !n.is_empty()) {
                self.replace_draft = Some(Replacement {
                    clip: clip.clone(),
                    revision: self.midi.revision(),
                });
                return Ok(());
            }
            restore(&mut self.midi, &data)?;
        }
        // Binding an identical roll must not reset its local Undo/Redo history.
        self.bind_midi(clip);
        Ok(())
    }

    pub(super) fn confirm_load(&mut self, session: &Session) -> Result<(), String> {
        let pending = self.replace_draft.take().ok_or(STALE)?;
        self.check_roll(session)?;
        if self.midi.revision() != pending.revision
            || !selected(session).is_some_and(|clip| Arc::ptr_eq(clip, &pending.clip))
        {
            return Err("Draft or selection changed. Load the selected MIDI clip again.".into());
        }
        restore(&mut self.midi, &fields(&pending.clip)?)?;
        self.bind_midi(&pending.clip);
        Ok(())
    }

    fn bind_midi(&mut self, clip: &Arc<Clip>) {
        self.stop();
        self.sampled = false;
        self.source = Some(Source(clip.clone()));
        self.status = format!(
            "Loaded {} · Edit the full pattern, then Update MIDI clip",
            clip.name()
        );
    }

    pub(super) fn submit_midi(
        &mut self,
        session: &mut Session,
        update: bool,
    ) -> Result<(), String> {
        self.queue_midi(session, update, None)
    }

    pub(crate) fn add_midi_to_track(
        &mut self,
        session: &mut Session,
        track: TrackId,
    ) -> Result<(), String> {
        self.queue_midi(session, false, Some(track))
    }

    fn queue_midi(
        &mut self,
        session: &mut Session,
        update: bool,
        target: Option<TrackId>,
    ) -> Result<(), String> {
        self.check_roll(session)?;
        if self.sampled {
            return Err("Select Synth to add or update a MIDI clip".into());
        }
        let (source, rate) = if update {
            if !self.can_update(session) {
                return Err(STALE.into());
            }
            let src = self.source.as_ref().ok_or(STALE)?;
            // Retain the original native rate so trimmed offsets keep their units.
            let media = session
                .document()
                .media()
                .get(&src.0.media())
                .ok_or(STALE)?;
            (Some(src.clone()), media.native_rate())
        } else {
            (None, session.engine().sample_rate)
        };
        let destination = if let Some(src) = &source {
            Some(src.current(session.document())?.0)
        } else {
            target
        };
        let voice = destination
            .map(|id| {
                ensure_editable(session.document().track(id).ok_or(STALE)?)?;
                assigned(session.document(), id)
            })
            .transpose()?
            .flatten();
        let mut midi = self.midi.save();
        if let Some(tone) = voice {
            midi["tone"] = json!(tone);
        }
        let edit = Edit {
            browser: None,
            source,
            target,
            voice,
            rate,
            recipe: Recipe::Midi {
                midi,
                length: Ticks(self.midi.length_ticks().into()),
                at: Ticks(cursor(session)),
            },
            tempo: session.document().tempo(),
        };
        self.pending_pattern = Some(Submission::midi(session.import_pattern(edit)?));
        self.status = "Rendering MIDI clip…".into();
        Ok(())
    }

    pub(super) fn drum_target(&self, session: &Session) -> Result<(&Source, u32), &'static str> {
        if self.tab != Some(Tab::Drums)
            || self.epoch != Some(session.studio_epoch())
            || session.read_only()
            || self.protected.is_some()
            || self.drums.protected.is_some()
            || self.exclusive()
            || session.media.importing()
        {
            return Err("Drum clip editing unavailable");
        }
        let source = self.follow.beat_source().ok_or(STALE_DRUM)?;
        if session.selection().clips != [source.0.id()]
            || source.current(session.document()).is_err()
        {
            return Err(STALE_DRUM);
        }
        let media = session
            .document()
            .media()
            .get(&source.0.media())
            .ok_or(STALE_DRUM)?;
        Ok((source, media.native_rate()))
    }

    pub(super) fn update_drums(&mut self, session: &mut Session) -> Result<(), String> {
        let (source, rate) = self.drum_target(session)?;
        let rack = self.drums.rack.clone();
        let edit = Edit {
            browser: None,
            source: Some(source.clone()),
            target: None,
            voice: None,
            rate,
            recipe: Recipe::Beat {
                rack: rack.clone(),
                sample: self.drums.update_sample(rate)?,
            },
            tempo: session.document().tempo(),
        };
        self.pending_pattern = Some(Submission {
            reply: session.import_pattern(edit)?,
            beat: Some(rack),
        });
        self.status = "Rendering drum clip…".into();
        Ok(())
    }

    pub(super) fn poll_pattern(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let Some(job) = &mut self.pending_pattern else {
            return;
        };
        let kind = if job.beat.is_some() { "Drum" } else { "MIDI" };
        self.status = match job.reply.try_recv() {
            Ok(Ok(_)) if self.live.is_some() => {
                self.live = None;
                "MIDI recorded · Click the new clip to edit it · Draft kept".into()
            }
            Ok(Ok(source)) => {
                if let Some(rack) = job.beat.take() {
                    self.follow.updated_beat(source, rack);
                } else {
                    self.source = Some(source);
                }
                format!("{kind} clip ready · Update to apply further edits")
            }
            Ok(Err(e)) => format!("{kind} clip unchanged · {e}"),
            Err(TryRecvError::Disconnected) => format!("{kind} clip import interrupted"),
            Err(TryRecvError::Empty) => return,
        };
        self.pending_pattern = None;
    }
}

impl Source {
    pub(super) fn current<'a>(&self, doc: &'a Document) -> Result<(TrackId, &'a Clip), String> {
        let (track, clip) = doc
            .tracks()
            .iter()
            .find_map(|t| t.clip(self.0.id()).map(|c| (t, c.as_ref())))
            .filter(|(_, c)| linked::same_source(c, &self.0))
            .ok_or(STALE)?;
        ensure_editable(track)?;
        Ok((track.id(), clip))
    }
}

#[derive(Clone)]
pub(crate) struct Edit {
    // Only browser imports have a revocable session-local publication permit.
    browser: Option<(u64, std::sync::Weak<()>)>,
    source: Option<Source>,
    recipe: Recipe,
    target: Option<TrackId>,
    voice: Option<Tone>,
    tempo: TempoBpm,
    rate: u32,
}

#[derive(Clone)]
enum Recipe {
    Midi {
        midi: Value,
        length: Ticks,
        at: Ticks,
    },
    Beat {
        rack: Rack,
        sample: Option<Arc<[[f32; 2]]>>,
    },
}

impl Edit {
    pub(crate) fn recorded(session: &Session, at: Ticks, midi: Value, length: u32) -> Self {
        Self {
            browser: None,
            source: None,
            target: None,
            voice: None,
            recipe: Recipe::Midi {
                at,
                midi,
                length: Ticks(length.into()),
            },
            tempo: session.document().tempo(),
            rate: session.engine().sample_rate,
        }
    }

    pub(crate) fn browser(
        session: &Session,
        at: Ticks,
        roll: &MidiStudio,
        target: Option<TrackId>,
        permit: &Arc<()>,
    ) -> Result<Self, String> {
        let generation = session
            .edit_generation()
            .ok_or("Finish the current edit first")?;
        let mut edit = Self::recorded(session, at, roll.save(), roll.length_ticks());
        edit.browser = Some((generation, Arc::downgrade(permit)));
        if let Some(id) = target {
            use rizz_engine::mix::{MusicRack, v2};
            let track = session
                .document()
                .track(id)
                .ok_or("MIDI destination was removed")?;
            ensure_editable(track)?;
            let metadata: Value =
                serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
                    .map_err(|_| "Unreadable MIDI destination metadata")?;
            if crate::media::freeze::forge::present(track)
                || metadata
                    .get(rizz_engine::forge_node::lanes::RACK_KEY)
                    .is_some()
                || MusicRack::read(track)?.is_some()
                || v2::Patch::read(track)?.role != v2::Role::Track
            {
                return Err(
                    "Choose a regular MIDI destination without a rack or Forge instrument".into(),
                );
            }
            let end = at
                .get()
                .checked_add(i64::from(roll.length_ticks()))
                .ok_or("Invalid MIDI position")?;
            if at.get() < 0
                || track
                    .clips()
                    .iter()
                    .any(|c| c.start().get() < end && c.end() > at)
            {
                return Err("Choose an unoccupied MIDI range".into());
            }
            edit.target = Some(id);
            edit.voice = assigned(session.document(), id)?;
            if let Some(tone) = edit.voice
                && let Recipe::Midi { midi, .. } = &mut edit.recipe
            {
                midi["tone"] = json!(tone);
            }
        }
        Ok(edit)
    }

    pub fn label(&self) -> &'static str {
        if matches!(self.recipe, Recipe::Beat { .. }) {
            "Update drum clip"
        } else if self.source.is_some() {
            "Update MIDI clip"
        } else {
            "Add MIDI clip"
        }
    }

    /// Worker only. Always allocate a new path, including on update.
    pub fn render(&self, folder: PathBuf) -> Result<PathBuf, String> {
        let (name, frames) = match &self.recipe {
            Recipe::Midi { midi, .. } => {
                let mut roll = MidiStudio::default();
                roll.restore(midi)?;
                ("MIDI", roll.render(self.tempo.get(), self.rate)?)
            }
            Recipe::Beat { rack, sample } => (
                "Drums",
                rack.render(self.tempo.get(), self.rate, sample.as_deref())?,
            ),
        };
        let folder = std::path::absolute(folder).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let path = folder.join(format!("{name} {}.wav", uuid::Uuid::new_v4()));
        print::write(&path, &frames, self.rate).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    }

    /// Called against the *latest* snapshot after decode. No timeline edit
    /// has been published yet, even when an update fails validation.
    pub fn update(
        &self,
        editor: &mut DocumentController,
        media: &MediaRef,
    ) -> Result<Option<(TrackId, ClipId)>, String> {
        if let Some((generation, permit)) = &self.browser
            && (permit.upgrade().is_none() || editor.edit_generation() != Some(*generation))
        {
            return Err("MIDI import cancelled or project changed. Try again.".into());
        }
        let doc = editor.document();
        if self.tempo != doc.tempo() {
            return Err("Tempo changed while rendering. Try again.".into());
        }
        let Some(source) = &self.source else {
            return Ok(None);
        };
        let (track, old) = source.current(doc).map_err(|e| match self.recipe {
            Recipe::Beat { .. } => STALE_DRUM.to_owned(),
            _ => e,
        })?;
        let id = old.id();
        let data = fields(old)?;
        let (key, recipe, lengths) = match &self.recipe {
            Recipe::Midi { midi, length, .. } => {
                self.check_voice(doc, track)?;
                let mut original = MidiStudio::default();
                restore(&mut original, &data)?;
                (
                    KEY,
                    synth(midi),
                    (Ticks(original.length_ticks().into()), *length),
                )
            }
            Recipe::Beat { rack, .. } => {
                if editor.selection().clips != [id]
                    || !data[RACK].is_object()
                    || data.get(KEY).is_some()
                {
                    return Err(STALE_DRUM.into());
                }
                let previous: Rack =
                    serde_json::from_value(data[RACK].clone()).map_err(|_| STALE_DRUM)?;
                previous.validate()?;
                let full = |r: &Rack| Ticks(i64::from(r.bars()) * rizz_core::time::TICKS_PER_BAR);
                (RACK, json!(rack), (full(&previous), full(rack)))
            }
        };
        editor.replace_linked_source(self.label(), id, media, Some((key, recipe)), lengths)?;
        // This editor is private until all affected tracks and trims pass.
        // The fresh media ID identifies exactly the instances just rewritten.
        let doc = editor.document();
        let map = ConstantTempoMap::new(self.tempo, self.rate).map_err(|e| e.to_string())?;
        for lane in doc.tracks() {
            let mut affected = lane
                .clips()
                .iter()
                .filter(|c| c.media() == media.id())
                .peekable();
            if affected.peek().is_none() {
                continue;
            }
            ensure_editable(lane)?;
            match &self.recipe {
                Recipe::Midi { midi, .. } => {
                    if let Some(tone) = assigned(doc, lane.id())?
                        && midi["tone"] != json!(tone)
                    {
                        return Err("Linked track uses a different tone. Unlink first.".into());
                    }
                }
                Recipe::Beat { .. } => {
                    for clip in affected {
                        if fields(clip)?.get(KEY).is_some() {
                            return Err(STALE_DRUM.into());
                        }
                        let frames = map.ticks_to_samples(clip.length()).get() as u64;
                        let offset = clip.source_offset().get() as u64;
                        if offset >= media.length_frames()
                            || offset + frames > media.length_frames() + 1
                        {
                            return Err("Clip range exceeds the new beat. Trim the clip or print a new track.".into());
                        }
                    }
                }
            }
        }
        Ok(Some((track, id)))
    }

    fn check_voice(&self, doc: &Document, track: TrackId) -> Result<(), String> {
        ensure_editable(doc.track(track).ok_or("MIDI destination was removed")?)?;
        if assigned(doc, track)? != self.voice {
            return Err("Track tone changed while rendering. Try again.".into());
        }
        Ok(())
    }

    pub fn new_clip(
        &self,
        doc: &Document,
        media: &MediaRef,
    ) -> Result<(Option<TrackId>, Clip), String> {
        let Recipe::Midi { at, length, midi } = &self.recipe else {
            return Err(STALE_DRUM.into());
        };
        if let Some(track) = self.target {
            self.check_voice(doc, track)?;
        }
        let clip = Clip::new(ClipId::new(), media.id(), *at, *length)
            .map_err(|e| e.to_string())?
            .with_name("MIDI · Synth");
        Ok((self.target, attach(clip, json!({}), midi)))
    }
}

fn synth(midi: &Value) -> Value {
    json!({"version":1,"midi":midi,"instrument":"synth"})
}

pub(crate) fn attach(clip: Clip, mut data: Value, midi: &Value) -> Clip {
    data[KEY] = synth(midi);
    data.sort_all_objects();
    clip.with_passthrough(Passthrough::from_json(data.to_string()))
}
