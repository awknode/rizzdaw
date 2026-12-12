//! Arrangement clicks borrow a pane. Keep its entire draft (including local
//! history) off to one side until the user returns or edits the borrowed copy.
use super::{MidiStudio, Sampler, Session, Studio, Tab, drums::Drums, pattern};
use rizz_core::{Clip, ConstantTempoMap, TimeMap};
use rizz_ui::model::UiModel;
use serde_json::{Value, json};
use std::{mem, path::PathBuf};

#[cfg(test)]
mod tests;

struct View<T> {
    label: String,
    draft: T,
}

impl<T> View<T> {
    fn show(slot: &mut Option<Box<Self>>, label: &str, stash: impl FnOnce() -> T) {
        if let Some(view) = slot {
            label.clone_into(&mut view.label);
        } else {
            *slot = Some(Box::new(Self {
                label: label.into(),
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

#[derive(Default)]
pub(super) struct Follow {
    midi: Option<Box<View<Roll>>>,
    drums: Option<Box<View<Drums>>>,
    sampler: Option<Box<View<Sampler>>>,
    installing: bool,
}

impl Follow {
    pub(super) fn poll(&mut self, bpm: f64) {
        if let Some(view) = &mut self.midi {
            view.draft.midi.poll(bpm);
            view.draft.midi.take_triggers();
        }
    }
}

fn audio_range(session: &Session, clip: &Clip) -> Result<(PathBuf, usize, usize), String> {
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
    Ok((path.clone(), start, length))
}

impl Studio {
    // A decode can finish either during Studio::poll or inside Sampler::ui.
    // Acknowledge only the initial install, never a later user edit.
    pub(super) fn sync_follow(&mut self) {
        if self.follow.installing && !self.sampler.clip_pending() {
            self.follow.installing = false;
            if self.revisions.1 != self.sampler.revision() {
                self.revisions.1 = self.revisions.1.wrapping_add(1);
            }
        }
        // On a real edit the working copy becomes the project draft. A later
        // click will stash it, rather than replacing the user's unsaved work.
        if self.revisions.0 != self.midi.revision() || self.revisions.2 != self.sampled {
            self.follow.midi = None;
        }
        if self.revisions.1 != self.sampler.revision() {
            self.follow.sampler = None;
        }
        if self.rack_revision != self.drums.revision {
            self.follow.drums = None;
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
                .map_or((&self.midi, self.sampled), |v| {
                    (&v.draft.midi, v.draft.sampled)
                });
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

    fn return_to_draft(&mut self) {
        self.stop();
        match self.tab {
            Some(Tab::Midi) => {
                if let Some(view) = self.follow.midi.take() {
                    self.midi = view.draft.midi;
                    self.source = view.draft.source;
                    self.sampled = view.draft.sampled;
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

    pub(super) fn follow_label(&self) -> Option<&str> {
        match self.tab {
            Some(Tab::Midi) => self.follow.midi.as_ref().map(|v| &v.label),
            Some(Tab::Sampler) => self.follow.sampler.as_ref().map(|v| &v.label),
            Some(Tab::Drums) => self.follow.drums.as_ref().map(|v| &v.label),
            _ => None,
        }
        .map(String::as_str)
    }

    pub(super) fn follow_bar(&mut self, ui: &mut egui::Ui) {
        if ui
            .add_enabled(!self.exclusive(), egui::Button::new("Return to draft"))
            .on_hover_text("Restore the draft and its undo history before editing this clip")
            .clicked()
        {
            self.return_to_draft();
        } else if let Some(label) = self.follow_label() {
            ui.add(egui::Label::new(egui::RichText::new(label).strong()).truncate())
                .on_hover_text(label);
        }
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
        let label = format!(
            "{} · {} · Tick {}",
            track.name(),
            if clip.name().is_empty() || clip.name() == track.name() {
                "Clip"
            } else {
                clip.name()
            },
            clip.start().get(),
        );
        if let Err(reason) = self.show_clip(session, clip, &label) {
            // Retire a previous borrowed editor (including any in-flight
            // decode) rather than displaying it beneath a new selection.
            self.return_to_draft();
            self.status = format!("{label} · Not loaded: {reason}");
            session.notices.push(self.status.clone());
        }
    }

    fn show_clip(
        &mut self,
        session: &Session,
        clip: &std::sync::Arc<Clip>,
        label: &str,
    ) -> Result<(), String> {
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
                && !view.draft.sampled
                && let Some(source) = &view.draft.source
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
            let old = Roll {
                midi: mem::replace(&mut self.midi, midi),
                sampled: mem::take(&mut self.sampled),
                source: self.source.replace(pattern::Source(clip.clone())),
            };
            View::show(&mut self.follow.midi, label, || old);
            self.revisions.0 = self.midi.revision();
            self.revisions.2 = false;
        } else if let Some(recipe) = fields.get("org.rizzdaw.rack") {
            if self.drums.protected.is_some() {
                return Err("Project drum draft protected".into());
            }
            // Never carry the previous pane's slice audio into a new recipe.
            let mut drums = Drums::default();
            drums.restore(recipe);
            if let Some(reason) = drums.protected {
                return Err(format!("Invalid drum recipe · {reason}"));
            }
            self.switch(Some(Tab::Drums));
            let old = mem::replace(&mut self.drums, drums);
            View::show(&mut self.follow.drums, label, || old);
            self.rack_revision = self.drums.revision;
        } else {
            let (path, start, length) = audio_range(session, clip)?;
            self.switch(Some(Tab::Sampler));
            // Reuse the decoder queue when clicking through a run of clips.
            View::show(&mut self.follow.sampler, label, || {
                mem::take(&mut self.sampler)
            });
            self.sampler.load_clip(path, start, length);
            self.revisions.1 = self.sampler.revision();
            self.follow.installing = self.sampler.clip_pending();
        }
        self.status.clear();
        Ok(())
    }
}
