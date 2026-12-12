//! Editable synth clips. The recipe travels with the clip, not the backing
//! media (which may be shared by many duplicates and undo snapshots).
use super::{MidiStudio, Studio, Tab, cursor, print};
use crate::Session;
use rizz_core::{Clip, ClipId, Document, MediaId, Passthrough, Samples, TempoBpm, Ticks, TrackId};
use rizz_ui::model::UiModel;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};

pub(super) const KEY: &str = "org.rizzdaw.pattern";
const STALE: &str = "MIDI clip changed or removed. Load the selected clip again.";

fn fields(clip: &Clip) -> Result<Value, String> {
    let text = clip.passthrough().as_json().ok_or("Not a MIDI clip")?;
    serde_json::from_str(text).map_err(|e| e.to_string())
}

pub(super) fn restore(midi: &mut MidiStudio, data: &Value) -> Result<(), String> {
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
        let edit = Edit {
            source,
            rate,
            midi: self.midi.save(),
            length: Ticks(self.midi.length_ticks().into()),
            at: Ticks(cursor(session)),
            tempo: session.document().tempo(),
        };
        self.pending_midi = Some(session.import_midi(edit)?);
        self.status = "Rendering MIDI clip…".into();
        Ok(())
    }

    pub(super) fn poll_midi(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let Some(job) = &self.pending_midi else {
            return;
        };
        self.status = match job.try_recv() {
            Ok(Ok(source)) => {
                self.source = Some(source);
                "MIDI clip ready · Update to apply further edits".into()
            }
            Ok(Err(e)) => format!("MIDI clip unchanged · {e}"),
            Err(TryRecvError::Disconnected) => "MIDI clip import interrupted".into(),
            Err(TryRecvError::Empty) => return,
        };
        self.pending_midi = None;
    }
}

impl Source {
    pub(super) fn current<'a>(&self, doc: &'a Document) -> Result<(TrackId, &'a Clip), String> {
        doc.tracks()
            .iter()
            .find_map(|t| t.clip(self.0.id()).map(|c| (t.id(), c.as_ref())))
            .filter(|(_, c)| c.media() == self.0.media() && c.passthrough() == self.0.passthrough())
            .ok_or_else(|| STALE.into())
    }
}

#[derive(Clone)]
pub(crate) struct Edit {
    source: Option<Source>,
    midi: Value,
    length: Ticks,
    at: Ticks,
    tempo: TempoBpm,
    rate: u32,
}

impl Edit {
    pub fn label(&self) -> &'static str {
        if self.source.is_some() {
            "Update MIDI clip"
        } else {
            "Add MIDI clip"
        }
    }

    /// Worker only. Always allocate a new path, including on update.
    pub fn render(&self, folder: PathBuf) -> Result<PathBuf, String> {
        let mut roll = MidiStudio::default();
        roll.restore(&self.midi)?;
        let frames = roll.render(self.tempo.get(), self.rate)?;
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let path = folder.join(format!("MIDI {}.wav", uuid::Uuid::new_v4()));
        print::write(&path, &frames, self.rate).map_err(|e| format!("{}: {e}", path.display()))?;
        std::path::absolute(path).map_err(|e| e.to_string())
    }

    /// Called against the *latest* snapshot after decode. No timeline edit
    /// has been published yet, even when an update fails validation.
    pub fn build(&self, doc: &Document, media: MediaId) -> Result<(Option<TrackId>, Clip), String> {
        if self.tempo != doc.tempo() {
            return Err("Tempo changed while rendering. Try again.".into());
        }
        let (track, clip, mut data) = if let Some(source) = &self.source {
            let (track, old) = source.current(doc)?;
            let data = fields(old)?;
            let mut original = MidiStudio::default();
            restore(&mut original, &data)?;
            let full = Ticks(original.length_ticks().into());
            let length = if old.length() == full && old.source_offset() == Samples::ZERO {
                self.length
            } else {
                if full != self.length {
                    return Err(
                        "Keep the same bar count for a trimmed clip or add a new MIDI clip.".into(),
                    );
                }
                old.length()
            };
            let clip = Clip::new(old.id(), media, old.start(), length)
                .and_then(|c| c.with_source_offset(old.source_offset()))
                .and_then(|c| c.with_gain_db(old.gain_db()))
                .and_then(|c| c.with_fades(old.fade_in(), old.fade_out(), old.fade_shape()))
                .map_err(|e| e.to_string())?
                .with_color(old.color())
                .with_name(old.name());
            (Some(track), clip, data)
        } else {
            let clip = Clip::new(ClipId::new(), media, self.at, self.length)
                .map_err(|e| e.to_string())?
                .with_name("MIDI · Synth");
            (None, clip, json!({}))
        };
        data[KEY] = json!({"version":1,"midi":self.midi,"instrument":"synth"});
        data.sort_all_objects();
        Ok((
            track,
            clip.with_passthrough(Passthrough::from_json(data.to_string())),
        ))
    }
}
