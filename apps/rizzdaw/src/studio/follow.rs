//! Arrangement clicks borrow a pane. Keep its entire draft (including local
//! history) off to one side until the user returns or edits the borrowed copy.
use super::{MidiStudio, Sampler, Session, Studio, Tab, drums::Drums, pattern};
use rizz_core::{
    Clip, ConstantTempoMap, MediaRef, TimeMap,
    time::{PPQ, TICKS_PER_BAR},
};
use rizz_engine::rack::Rack;
use rizz_ui::model::UiModel;
use serde_json::{Value, json};
use std::{fmt::Write, mem, path::PathBuf, sync::Arc};

#[cfg(test)]
mod tests;

struct View<T, S> {
    source: S,
    draft: T,
}

impl<T, S> View<T, S> {
    fn show(slot: &mut Option<Box<Self>>, source: S, stash: impl FnOnce() -> T) {
        if let Some(view) = slot {
            view.source = source;
        } else {
            *slot = Some(Box::new(Self {
                source,
                draft: stash(),
            }));
        }
    }
}

struct Roll {
    midi: MidiStudio,
    source: Option<pattern::Source>,
    sampled: bool,
}

struct Beat {
    source: pattern::Source,
    stored: Rack,
}

struct Sample {
    source: pattern::Source,
    path: PathBuf,
    media: Arc<MediaRef>,
    frames: usize,
    changed: bool,
}

impl Sample {
    fn matches(&self, session: &Session, clip: &Clip) -> bool {
        let original = &self.source.0;
        original.id() == clip.id()
            && rizz_ui::model::linked::same_source(original, clip)
            && original.source_offset() == clip.source_offset()
            && original.length() == clip.length()
            && session
                .document()
                .media()
                .get(&clip.media())
                .is_some_and(|m| {
                    m.content_hash() == self.media.content_hash()
                        && m.native_rate() == self.media.native_rate()
                })
            && audio_range(session, clip)
                .is_ok_and(|(path, _, frames)| path == &self.path && frames == self.frames)
    }
}

// Compare content, not just revision: Undo can bring the roll back to the
// stored pattern. Never reparse a clip on unchanged frames or on every drag.
struct Comparison {
    clip: Arc<Clip>,
    stored: Value,
    revision: Option<u64>,
    changed: bool,
}

#[derive(Default)]
pub(super) struct Follow {
    midi: Option<Box<Roll>>,
    comparison: Option<Comparison>,
    drums: Option<Box<View<Drums, Beat>>>,
    sampler: Option<Box<View<Sampler, Sample>>>,
    // Source of the one project draft, whether visible or parked. Like the
    // editor itself, these bindings are discarded on a Studio epoch change.
    beat: Option<Beat>,
    sample: Option<Sample>,
    installing: bool,
}

impl Follow {
    fn active_beat(&self) -> Option<&Beat> {
        self.drums
            .as_ref()
            .map(|v| &v.source)
            .or(self.beat.as_ref())
    }

    pub(super) fn beat_source(&self) -> Option<&pattern::Source> {
        self.active_beat().map(|beat| &beat.source)
    }

    pub(super) fn updated_beat(&mut self, source: pattern::Source, stored: Rack) {
        // A borrowed grid can be re-rendered without replacing the parked draft.
        let beat = Beat { source, stored };
        if let Some(view) = &mut self.drums {
            view.source = beat;
        } else {
            self.beat = Some(beat);
        }
    }

    pub(super) fn poll(&mut self, bpm: f64) {
        if let Some(view) = &mut self.midi {
            view.midi.poll(bpm);
            view.midi.take_triggers();
        }
    }

    pub(super) fn roll_changed(&mut self, source: &pattern::Source, roll: &MidiStudio) -> bool {
        if self
            .comparison
            .as_ref()
            .is_none_or(|c| !Arc::ptr_eq(&c.clip, &source.0))
        {
            let mut data: Value = source
                .0
                .passthrough()
                .as_json()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            self.comparison = Some(Comparison {
                clip: source.0.clone(),
                stored: data[pattern::KEY]["midi"].take(),
                revision: None,
                changed: false,
            });
        }
        let Some(c) = &mut self.comparison else {
            return false;
        };
        if c.revision != Some(roll.revision()) {
            c.revision = Some(roll.revision());
            c.changed = roll.save() != c.stored;
        }
        c.changed
    }
}

fn title(track: &str, clip: &Clip) -> String {
    let name = if clip.name().is_empty() {
        "Clip"
    } else {
        clip.name()
    };
    let tick = clip.start().get();
    let bar = tick / TICKS_PER_BAR + 1;
    let beat = tick % TICKS_PER_BAR / PPQ + 1;
    let mut label = if track.is_empty() || track == name {
        format!("{name} · Bar {bar} · Beat {beat}")
    } else {
        format!("{name} · {track} · Bar {bar} · Beat {beat}")
    };
    let part = tick % PPQ;
    if part != 0 {
        // Reduce the exact beat fraction, including triplets and unsnapped trims.
        let (mut gcd, mut rest) = (PPQ, part);
        while rest != 0 {
            (gcd, rest) = (rest, gcd % rest);
        }
        let _ = write!(label, " + {}/{}", part / gcd, PPQ / gcd);
    }
    label
}

pub(super) fn selected_title(session: &Session) -> String {
    let selection = session.selection();
    let [id] = selection.clips.as_slice() else {
        return if selection.clips.is_empty() {
            "No clip".into()
        } else {
            format!("{} clips", selection.clips.len())
        };
    };
    session
        .document()
        .tracks()
        .iter()
        .find_map(|t| t.clip(*id).map(|c| title(t.name(), c)))
        .unwrap_or_else(|| "No clip".into())
}

pub(super) struct Feedback {
    pub state: &'static str,
    pub title: String,
    pub hint: &'static str,
    pub attention: bool,
}

fn audio_range<'a>(
    session: &'a Session,
    clip: &Clip,
) -> Result<(&'a PathBuf, usize, usize), String> {
    let id = clip.media();
    let doc = session.document();
    let media = doc.media().get(&id).ok_or("Missing audio reference")?;
    let path = session
        .media
        .loaded_paths
        .get(&id)
        .filter(|_| {
            !session.media.missing.contains(&id)
                && session
                    .audio
                    .cache
                    .contains(id, session.engine().sample_rate)
        })
        .ok_or("Audio unavailable · Locate the missing file or wait for decoding")?;
    let map = ConstantTempoMap::new(doc.tempo(), media.native_rate()).map_err(|e| e.to_string())?;
    let frames = map.ticks_to_samples(clip.end()).get() - map.ticks_to_samples(clip.start()).get();
    let start = usize::try_from(clip.source_offset().get()).map_err(|_| "Invalid source offset")?;
    let length = usize::try_from(frames).map_err(|_| "Invalid clip length")?;
    if length == 0 || start as u64 >= media.length_frames() {
        return Err("Clip is outside the audio source".into());
    }
    Ok((path, start, length))
}

impl Studio {
    /// Copy the range from the current document, never from selection or
    /// untrusted drag data. The sampler worker verifies the bytes again.
    pub(super) fn add_sampler_clip(
        &mut self,
        session: &Session,
        id: rizz_core::ClipId,
    ) -> Result<(), String> {
        let doc = session.document();
        let clip = doc
            .tracks()
            .iter()
            .find_map(|t| t.clip(id))
            .ok_or("Clip no longer available")?;
        let (path, start, length) = audio_range(session, clip)?;
        let media = &doc.media()[&clip.media()];
        self.sampler.add_layer(
            path.clone(),
            Some(crate::sampler::ClipSource {
                range: start..start.saturating_add(length),
                hash: media.content_hash().as_str().to_owned(),
                rate: media.native_rate(),
            }),
        )
    }

    pub(super) fn slice_to_drums(&mut self, rate: u32) -> Result<(), String> {
        if self.follow.drums.is_some() {
            return Err("Return Drums to its project draft first".into());
        }
        let (rack, frames) = self.sampler.drum_bank(rate)?;
        self.drums.replace_slices(rack, frames, rate)?;
        self.follow.beat = None;
        self.switch(Some(Tab::Drums));
        Ok(())
    }

    // A decode can finish either during Studio::poll or inside Sampler::ui.
    // Acknowledge only the initial install, never a later user edit.
    pub(super) fn sync_follow(&mut self) {
        if self.follow.installing && !self.sampler.clip_pending() {
            self.follow.installing = false;
            if self.revisions.1 != self.sampler.revision()
                && let Some(view) = &mut self.follow.sampler
                && self.sampler.source_path() == Some(&view.source.path)
            {
                self.revisions.1 = self.revisions.1.wrapping_add(1);
                view.source.changed = self.sampler.save()["source"]["File"]["hash"]
                    != view.source.media.content_hash().as_str();
            }
        }
        // On a real edit the working copy becomes the project draft. A later
        // click will stash it, rather than replacing the user's unsaved work.
        if self.revisions.0 != self.midi.revision() || self.revisions.2 != self.sampled {
            self.follow.midi = None;
        }
        if self.revisions.1 != self.sampler.revision() {
            if let Some(view) = self.follow.sampler.take() {
                self.follow.sample = Some(view.source);
            }
            // Demo, Open sample and external handoffs can replace the patch
            // independently of the arrangement selection.
            if let Some(sample) = &self.follow.sample
                && (self.sampler.source_path() != Some(&sample.path)
                    || self.sampler.save()["source"]["File"]["hash"]
                        != sample.media.content_hash().as_str())
            {
                self.follow.sample = None;
            }
        }
        if self.rack_revision != self.drums.revision
            && let Some(view) = self.follow.drums.take()
        {
            self.follow.beat = Some(view.source);
        }
    }

    /// Even a first save triggered by *another* pane or a CLAP patch must
    /// serialize the project editors, never their transient replacements.
    pub(super) fn draft_editors(&self, data: &mut Value, first: bool) {
        if first || self.revisions.0 != self.midi.revision() || self.revisions.2 != self.sampled {
            let (roll, sampled) = self
                .follow
                .midi
                .as_ref()
                .map_or((&self.midi, self.sampled), |v| (&v.midi, v.sampled));
            data["midi"] = roll.save();
            data["instrument"] = json!(if sampled { "sampler" } else { "synth" });
        }
        if first || self.revisions.1 != self.sampler.revision() {
            let sampler = self
                .follow
                .sampler
                .as_ref()
                .map_or(&self.sampler, |v| &v.draft);
            data["sampler"] = sampler.save();
        }
    }

    pub(super) fn return_to_draft(&mut self) {
        self.stop();
        match self.tab {
            Some(Tab::Midi) => {
                if let Some(view) = self.follow.midi.take() {
                    // Revisions are local to each roll, not globally unique.
                    self.follow.comparison = None;
                    self.midi = view.midi;
                    self.source = view.source;
                    self.sampled = view.sampled;
                    self.revisions.0 = self.midi.revision();
                    self.revisions.2 = self.sampled;
                }
            }
            Some(Tab::Sampler) => {
                if let Some(view) = self.follow.sampler.take() {
                    self.sampler = view.draft;
                    self.follow.installing = false;
                    self.revisions.1 = self.sampler.revision();
                }
            }
            Some(Tab::Drums) => {
                if let Some(view) = self.follow.drums.take() {
                    self.drums = view.draft;
                    self.rack_revision = self.drums.revision;
                }
            }
            _ => {}
        }
        self.status.clear();
    }

    pub(super) fn borrowed(&self) -> bool {
        match self.tab {
            Some(Tab::Midi) => self.follow.midi.is_some(),
            Some(Tab::Sampler) => self.follow.sampler.is_some(),
            Some(Tab::Drums) => self.follow.drums.is_some(),
            _ => false,
        }
    }

    pub(super) fn clean_follow_matches(&self, session: &Session, clip: &Clip) -> bool {
        match self.tab {
            Some(Tab::Drums) => self.follow.active_beat().is_some_and(|beat| {
                beat.source.0.id() == clip.id()
                    && beat.source.current(session.document()).is_ok()
                    && beat.stored == self.drums.rack
                    && self.rack_revision == self.drums.revision
            }),
            Some(Tab::Sampler) => self.follow.sampler.as_ref().is_some_and(|v| {
                !self.follow.installing
                    && !v.source.changed
                    && self.revisions.1 == self.sampler.revision()
                    && self.sampler.source_path() == Some(v.source.path.as_path())
                    && v.source.matches(session, clip)
            }),
            _ => false,
        }
    }

    pub(super) fn feedback(&mut self, session: &Session) -> Option<Feedback> {
        let roll_edited = if self.tab == Some(Tab::Midi) {
            self.sampled || self.follow.roll_changed(self.source.as_ref()?, &self.midi)
        } else {
            false
        };
        let sample = self
            .follow
            .sampler
            .as_ref()
            .map(|v| &v.source)
            .or(self.follow.sample.as_ref());
        let (source, stored, edited) = match self.tab? {
            Tab::Midi => {
                let source = self.source.as_ref()?;
                (source, "Stored MIDI", roll_edited)
            }
            Tab::Drums => {
                let beat = self.follow.active_beat()?;
                (&beat.source, "Stored beat", beat.stored != self.drums.rack)
            }
            Tab::Sampler => (&sample?.source, "Clip range", !self.borrowed()),
            Tab::Record => return None,
        };
        let current = source.current(session.document()).ok().filter(|(_, clip)| {
            self.tab != Some(Tab::Sampler)
                || sample.is_some_and(|s| !s.changed && s.matches(session, clip))
        });
        let selected = session.selection().clips == [source.0.id()];
        let mut label = match current {
            Some((track, clip)) => title(session.document().track(track)?.name(), clip),
            None => title("Previous source", &source.0),
        };
        if !selected || current.is_none() {
            label = format!("{label}  /  Selected: {}", selected_title(session));
        }
        let mut feedback = Feedback {
            state: if edited { "Edited draft" } else { stored },
            title: label,
            attention: edited,
            hint: match self.tab? {
                Tab::Midi if !self.sampled && !selected => {
                    "Select the loaded clip to update it, or add a new MIDI clip."
                }
                Tab::Midi if !self.sampled => {
                    "Update MIDI clip applies the full pattern in place. Add MIDI clip creates a new track."
                }
                Tab::Drums if !selected => {
                    "Select the loaded drum clip to update it, or print a new track."
                }
                Tab::Drums => {
                    "Update drum clip applies the full beat in place and keeps trims. Print audio creates a new track."
                }
                _ => {
                    "Print audio creates a new track at the cursor and leaves the selected clip unchanged."
                }
            },
        };
        if current.is_none() {
            feedback.state = "Source changed";
            feedback.attention = true;
            feedback.hint = "This editor shows a previous version. Open the clip again to see its current contents.";
        } else if self.tab == Some(Tab::Sampler) && self.sampler.source_path().is_none() {
            feedback.state = if self.sampler.clip_pending() {
                "Loading clip…"
            } else {
                "Clip offline"
            };
            feedback.attention = true;
        } else if !selected {
            feedback.state = if edited {
                "Draft · not selected"
            } else {
                "Not selected"
            };
            feedback.attention = true;
        }
        Some(feedback)
    }

    /// Host calls this for a completed single primary click, after selection.
    pub fn follow_clip(&mut self, session: &mut Session) {
        if self.exclusive()
            || self.epoch != Some(session.studio_epoch())
            || self.protected.is_some()
            || session.read_only()
            || session.media.importing()
        {
            return;
        }
        let selection = session.selection();
        let [id] = selection.clips.as_slice() else {
            return;
        };
        let id = *id;
        self.sync(session);
        let Some((track, clip)) = session
            .document()
            .tracks()
            .iter()
            .find_map(|track| track.clip(id).map(|clip| (track, clip)))
        else {
            return;
        };
        if rizz_engine::freeze::is_frozen(track) {
            self.switch(Some(Tab::Midi));
            self.status = format!(
                "{} · Frozen track · Unfreeze to edit stored MIDI",
                track.name()
            );
            return;
        }
        if let Err(reason) = self.show_clip(session, clip) {
            let label = title(track.name(), clip);
            // Retire a previous borrowed editor (including any in-flight
            // decode) rather than displaying it beneath a new selection.
            self.return_to_draft();
            self.status = format!("{label} · Not loaded: {reason}");
            session.notices.push(self.status.clone());
        }
    }

    fn show_clip(&mut self, session: &Session, clip: &Arc<Clip>) -> Result<(), String> {
        let fields: Value = clip
            .passthrough()
            .as_json()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|_| "Invalid clip metadata")?
            .unwrap_or_default();
        if fields.get(pattern::KEY).is_some() {
            // Reopening the bound clip should keep unapplied edits and undo.
            // A stale source (e.g. after Undo) must reload from the document.
            if self.can_update(session) && !self.sampled {
                self.switch(Some(Tab::Midi));
                return Ok(());
            }
            // A → B → A: B was only viewed, so the working copy of A is
            // parked behind B. Bring it back with its local undo history.
            if let Some(view) = &self.follow.midi
                && !view.sampled
                && let Some(source) = &view.source
                && source.0.id() == clip.id()
                && source.current(session.document()).is_ok()
            {
                self.switch(Some(Tab::Midi));
                self.return_to_draft();
                return Ok(());
            }
            let mut midi = MidiStudio::default();
            pattern::restore(&mut midi, &fields)?;
            self.switch(Some(Tab::Midi));
            self.follow.comparison = None;
            let old = Roll {
                midi: mem::replace(&mut self.midi, midi),
                sampled: mem::take(&mut self.sampled),
                source: self.source.replace(pattern::Source(clip.clone())),
            };
            self.follow.midi.get_or_insert_with(|| Box::new(old));
            self.revisions.0 = self.midi.revision();
            self.revisions.2 = false;
        } else if let Some(recipe) = fields.get("org.rizzdaw.rack") {
            if self.drums.protected.is_some() {
                return Err("Project drum draft protected".into());
            }
            // A rack describes the entire pattern, even when Arrange plays
            // only a trimmed section of it. Keep the draft on timeline edits.
            if let Some(beat) = &self.follow.beat
                && beat.source.0.id() == clip.id()
                && beat.source.current(session.document()).is_ok()
            {
                self.switch(Some(Tab::Drums));
                self.return_to_draft();
                return Ok(());
            }
            // Never carry the previous pane's slice audio into a new recipe.
            let mut drums = Drums::default();
            drums.restore(recipe);
            if let Some(reason) = drums.protected {
                return Err(format!("Invalid drum recipe · {reason}"));
            }
            self.switch(Some(Tab::Drums));
            let old = mem::replace(&mut self.drums, drums);
            let source = Beat {
                source: pattern::Source(clip.clone()),
                stored: self.drums.rack.clone(),
            };
            View::show(&mut self.follow.drums, source, || old);
            self.rack_revision = self.drums.revision;
        } else {
            let (path, start, length) = audio_range(session, clip)?;
            self.switch(Some(Tab::Sampler));
            if self
                .follow
                .sample
                .as_ref()
                .is_some_and(|sample| sample.matches(session, clip))
            {
                self.return_to_draft();
                return Ok(());
            }
            let source = Sample {
                source: pattern::Source(clip.clone()),
                path: path.clone(),
                media: session.document().media()[&clip.media()].clone(),
                frames: length,
                changed: false,
            };
            // Reuse the decoder queue when clicking through a run of clips.
            View::show(&mut self.follow.sampler, source, || {
                mem::take(&mut self.sampler)
            });
            self.sampler.load_clip(path.clone(), start, length);
            self.revisions.1 = self.sampler.revision();
            self.follow.installing = self.sampler.clip_pending();
        }
        self.status.clear();
        Ok(())
    }
}
