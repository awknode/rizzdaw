//! Project-scoped creation tools. Nothing in this module runs on the audio thread.
mod arm;
mod automation;
mod drums;
pub(crate) use drums::import as read_kit;
mod follow;
mod live;
mod live_clap;
mod panel;
pub(crate) mod pattern;
mod print;
pub(crate) use print::write as write_print;
mod song_head;
mod takes;
#[cfg(test)]
mod tests;
mod track_tone;

use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Instant;

use crate::{
    Session,
    capture::{Audition, Recorder},
    midi::MidiStudio,
    sampler::Sampler,
};
use rizz_core::{ConstantTempoMap, Samples, TimeMap};
use rizz_ui::model::{ModelAction, UiModel};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Tab {
    Midi,
    Sampler,
    Drums,
    Record,
}

#[derive(Clone, Copy)]
struct Compare {
    revision: (u64, u64, bool),
    bpm: f64,
    index: usize,
    seed: u32,
}

#[derive(Default)]
pub(crate) struct Studio {
    variations: Option<Compare>,
    tab: Option<Tab>,
    editor_focus: bool,
    epoch: Option<u64>,
    protected: Option<String>,
    follow: follow::Follow,
    midi: MidiStudio,
    source: Option<pattern::Source>,
    replace_draft: Option<pattern::Replacement>,
    replace_sample: Option<(PathBuf, u64, bool)>,
    pending_pattern: Option<pattern::Submission>,
    live: Option<live::Pass>,
    instrument_monitor: Option<(rizz_core::PluginInstanceId, [u8; 128])>,
    track_tone: Option<track_tone::Browser>,
    sampler: Sampler,
    drums: drums::Drums,
    rack_revision: u64,
    sampled: bool,
    revisions: (u64, u64, bool),
    preview: Audition,
    keys: Audition,
    comparison: bool,
    pending_audio: Option<LocalAudio>,
    repeating: bool,
    timeline: Option<Preview>,
    recorder: Recorder,
    meter_selection: Option<rizz_ui::model::Selection>,
    take: takes::Destination,
    backing: bool,
    last_take: Option<PathBuf>,
    printing: Option<JoinHandle<print::Output>>,
    discovery: Option<automation::Worker>,
    automation: Option<automation::Editor>,
    importing: Option<PathBuf>,
    status: String,
}

/// The null-output panel deliberately has no hardware Record button. Drive a
/// scoped Studio against the harness Session, using the arrangement's target.
#[cfg(feature = "journey-capture")]
pub struct JourneyCapture(Studio);

#[cfg(feature = "journey-capture")]
impl JourneyCapture {
    pub fn start(
        session: &mut Session,
        target: Option<rizz_ui::model::take::TakeTarget>,
        input: crate::capture::JourneyInput,
        count_bars: u8,
        passes: u16,
    ) -> Self {
        assert!(session.audio.null && !session.busy() && !session.read_only());
        let mut studio = Studio::default();
        studio.poll(session);
        studio.arm_take(session, target);
        let punch = target.is_none().then(|| session.doc().loop_range.unwrap());
        studio
            .recorder
            .configure_journey(input, punch, passes, count_bars);
        let ready = studio.take_view(session).expect("ready to record");
        studio.recorder.start_journey(
            session.paths.local.join("Takes"),
            session.doc().tempo_bpm,
            ready.target.at,
        );
        assert!(studio.recorder.active());
        studio.latch_take(session, ready.target);
        Self(studio)
    }

    pub fn poll_finished(&mut self, session: &mut Session) -> bool {
        self.0.poll(session);
        !self.0.busy()
    }
}

enum LocalAudio {
    Pattern,
    Keys(Vec<[f32; 2]>, u32),
    Monitor,
    Live,
}

struct Preview {
    map: ConstantTempoMap,
    // With the null driver, show a muted preview clock without opening hardware.
    silent: Option<(Instant, usize, bool)>,
}

pub(crate) fn cursor(session: &Session) -> i64 {
    let engine = session.engine();
    ConstantTempoMap::new(session.document().tempo(), engine.sample_rate).map_or(0, |map| {
        map.samples_to_ticks(Samples(engine.position_samples))
            .get()
            .max(0)
    })
}

fn selected_source(session: &Session) -> Option<PathBuf> {
    let selection = session.selection();
    let [id] = selection.clips.as_slice() else {
        return None;
    };
    let (track, clip) = session.doc().find_clip(*id)?;
    let media = session.doc().tracks[track].clips[clip].media_id;
    session.media.loaded_paths.get(&media).cloned().or_else(|| {
        session
            .document()
            .media()
            .get(&media)
            .map(|m| PathBuf::from(m.path_absolute()))
    })
}

impl Studio {
    pub fn visible(&self) -> bool {
        self.tab.is_some()
    }

    pub fn sample_unavailable(&self) -> bool {
        self.protected.is_some() || self.sampler.loading()
    }

    pub fn active_tab(&self) -> Option<Tab> {
        self.tab
    }

    pub fn record_panel_open(&self) -> bool {
        self.tab == Some(Tab::Record)
    }

    pub fn dialog_open(&self) -> bool {
        self.replace_draft.is_some()
            || self.replace_sample.is_some()
            || self.automation.is_some()
            || self.track_tone.is_some()
    }

    pub fn exclusive(&self) -> bool {
        self.busy() || self.live.is_some() || self.midi.recording() || self.dialog_open()
    }

    pub fn set_editor_focus(&mut self, focused: bool) {
        if !focused && self.variations.take().is_some() {
            self.stop();
        }
        self.editor_focus = focused;
        self.midi
            .set_editor_focus(focused && self.tab == Some(Tab::Midi) && !self.dialog_open());
    }

    fn busy(&self) -> bool {
        self.recorder.active()
            || matches!(self.take, takes::Destination::Capturing(..))
            || self.printing.is_some()
            || self.importing.is_some()
            || self.pending_pattern.is_some()
    }

    fn restore(&mut self, data: &Value) -> Result<(), String> {
        if data["version"].as_u64() != Some(1) {
            return Err("Unsupported Studio version".into());
        }
        self.sampled = match data["instrument"].as_str() {
            Some("synth") => false,
            Some("sampler") => true,
            _ => return Err("Unknown Studio instrument".into()),
        };
        self.midi.restore(&data["midi"])?;
        if let Some(rack) = data.get("rack") {
            self.drums.restore(rack);
        }
        self.sampler.restore(&data["sampler"])
    }

    fn revision(&self) -> (u64, u64, bool) {
        (self.midi.revision(), self.sampler.revision(), self.sampled)
    }

    fn sync(&mut self, session: &mut Session) {
        self.sync_follow();
        if self.epoch != Some(session.studio_epoch())
            || (self.revisions == self.revision() && self.rack_revision == self.drums.revision)
            || self.protected.is_some()
            || session.read_only()
        {
            return;
        }
        let data = self.draft(session);
        // A verified background source can become ready without a recipe change.
        if Some(&data) != session.studio_data()
            && let Err(e) = session.set_studio_data(data)
        {
            self.status = format!("Draft not saved: {e}");
            return;
        }
        self.revisions = self.revision();
        self.rack_revision = self.drums.revision;
    }

    fn draft(&self, session: &Session) -> Value {
        let mut data = session
            .studio_data()
            .cloned()
            .unwrap_or_else(|| json!({"version":1}));
        self.draft_editors(&mut data, session.studio_data().is_none());
        if self.rack_revision != self.drums.revision && self.drums.protected.is_none() {
            data["rack"] = json!(self.drums.rack);
        }
        data
    }

    fn update_patch(&self, session: &mut Session, patch: Option<Value>) -> Result<(), String> {
        if self.epoch != Some(session.studio_epoch())
            || self.protected.is_some()
            || session.read_only()
        {
            return Err("Project unavailable for patch changes".into());
        }
        let saved = print::Patch::saved(session.studio_data())?;
        let mut data = self.draft(session);
        match (saved, patch) {
            (None, Some(value)) => data[print::PATCH] = value,
            (Some(_), None) if !self.busy() && !self.midi.recording() => {
                data.as_object_mut()
                    .ok_or("Invalid Studio data")?
                    .remove(print::PATCH);
            }
            _ => return Err("Instrument patch slot changed or busy".into()),
        }
        session.set_studio_data(data)
    }

    pub(crate) fn stop_for_comparison(&mut self) {
        self.stop();
        self.comparison = true;
    }

    // A docked editor stays open during A/B. On the next local playback
    // request let the app close Link audio before opening any Studio stream.
    pub(crate) fn resume_audition(&mut self, session: &mut Session, cancel: impl FnOnce()) {
        let Some(request) = self.pending_audio.take() else {
            return;
        };
        cancel();
        self.comparison = false;
        let result = match request {
            LocalAudio::Pattern => self.preview(session),
            LocalAudio::Keys(frames, rate) => self.play_keys(frames, rate, session.audio.null),
            LocalAudio::Monitor => self.monitor_keys(session),
            LocalAudio::Live => self.start_live(session),
        };
        if let Err(error) = result {
            self.status = error;
        }
    }

    fn play_keys(&mut self, frames: Vec<[f32; 2]>, rate: u32, silent: bool) -> Result<(), String> {
        if self.comparison {
            self.pending_audio = Some(LocalAudio::Keys(frames, rate));
        } else if !silent {
            self.keys.play(frames, rate, false)?;
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.pending_audio = None;
        self.midi.close_monitor();
        self.timeline = None;
        self.preview.stop();
        self.keys.stop();
        self.sampler.take_triggers();
        self.midi.take_triggers();
    }

    pub fn switch(&mut self, tab: Option<Tab>) {
        if self.exclusive() {
            return;
        }
        self.stop();
        self.variations = None;
        self.tab = tab;
        self.reset_take();
        self.set_editor_focus(tab.is_some());
    }

    /// Browser, arrangement and take handoffs share the same replacement guard.
    pub fn open_sample(&mut self, path: PathBuf, session: &Session) {
        self.open_sample_from(path, session, false);
    }

    pub(crate) fn take_browser_loads(&mut self) -> [Option<PathBuf>; 2] {
        [
            self.sampler.accepted_browser.take(),
            self.drums.accepted_browser.take(),
        ]
    }

    pub(crate) fn open_sample_from(&mut self, path: PathBuf, session: &Session, browser: bool) {
        if self.exclusive() || self.epoch != Some(session.studio_epoch()) {
            return;
        }
        self.switch(Some(Tab::Sampler));
        if session.read_only() || self.protected.is_some() {
            return;
        }
        // Even a saved or offline patch can have slices and timing worth keeping.
        if self.sampler.revision() != 0 {
            self.replace_sample = Some((path, self.sampler.revision(), browser));
        } else {
            self.sampler.load_from(path, browser);
        }
    }

    fn confirm_sample(&mut self, session: &Session) {
        let Some((path, revision, browser)) = self.replace_sample.take() else {
            return;
        };
        if self.tab != Some(Tab::Sampler)
            || self.epoch != Some(session.studio_epoch())
            || self.sampler.revision() != revision
            || session.read_only()
            || self.protected.is_some()
            || self.exclusive()
        {
            self.status = "Sampler or project changed · Load the sample again".into();
            return;
        }
        self.stop();
        self.sampler.load_from(path, browser);
    }

    fn render(&self, bpm: f64, rate: u32) -> Result<Vec<[f32; 2]>, String> {
        match self.tab {
            Some(Tab::Midi) if self.sampled => {
                self.sampler
                    .render_notes(&self.midi.notes(), self.midi.length_ticks(), bpm, rate)
            }
            Some(Tab::Midi) => self.midi.render(bpm, rate),
            Some(Tab::Sampler) => self.sampler.render(bpm, rate),
            Some(Tab::Drums) => self.drums.render(bpm, rate),
            _ => Err("Choose a pattern to render".into()),
        }
    }

    fn preview(&mut self, session: &Session) -> Result<(), String> {
        self.stop();
        let variation = if let Some(v) = self.variations {
            if !self.variation_current(v, session) {
                self.variations = None;
                return Err("Variation expired".into());
            }
            Some(self.midi.variation_preview(v.revision.0, v.index, v.seed)?)
        } else {
            None
        };
        if self.comparison {
            self.pending_audio = Some(LocalAudio::Pattern);
            return Ok(());
        }
        let rate = session.engine().sample_rate;
        let bpm = session.doc().tempo_bpm;
        let frames = if self.tab == Some(Tab::Midi)
            && let Some(roll) = variation.or(self.midi.groove_preview()?)
        {
            if self.sampled {
                self.sampler
                    .render_notes(&roll.notes(), roll.length_ticks(), bpm, rate)?
            } else {
                roll.render(bpm, rate)?
            }
        } else {
            self.render(bpm, rate)?
        };
        if frames.is_empty() {
            return Err("Nothing to preview".into());
        }
        let map =
            ConstantTempoMap::new(session.document().tempo(), rate).map_err(|e| e.to_string())?;
        let silent = if session.audio.null {
            Some((Instant::now(), frames.len(), self.repeating))
        } else {
            self.preview.play(frames, rate, self.repeating)?;
            None
        };
        self.timeline = Some(Preview { map, silent });
        Ok(())
    }

    fn head(&self) -> Option<u32> {
        let p = self.timeline.as_ref()?;
        let frame = if let Some((start, len, repeat)) = p.silent {
            let frame = (start.elapsed().as_secs_f64() * p.map.sample_rate() as f64) as usize;
            if !repeat && frame >= len {
                return None;
            }
            (frame % len) as i64
        } else {
            self.preview.position()? as i64
        };
        Some(p.map.samples_to_ticks(Samples(frame)).get() as u32)
    }

    fn triggers(&mut self, session: &Session) {
        let midi = self.midi.take_triggers();
        let pads = self.sampler.take_triggers();
        if session.audio.null || self.protected.is_some() || session.read_only() {
            return;
        }
        let (hits, sampled) = match self.tab {
            Some(Tab::Midi) => (midi, self.sampled),
            Some(Tab::Sampler) => (pads, true),
            _ => return,
        };
        if hits.is_empty() {
            return;
        }
        let rate = session.engine().sample_rate;
        // Mix simultaneous keys before opening a single one-shot stream.
        let mut frames = Vec::new();
        for (key, velocity) in hits.into_iter().take(8) {
            let voice = if sampled {
                self.sampler.audition(key, velocity, rate)
            } else {
                self.midi.audition(key, velocity, rate)
            };
            frames.resize(frames.len().max(voice.len()), [0.; 2]);
            for (dst, src) in frames.iter_mut().zip(voice) {
                dst[0] += src[0];
                dst[1] += src[1];
            }
        }
        if !frames.is_empty()
            && let Err(e) = self.play_keys(frames, rate, session.audio.null)
        {
            self.status = e;
        }
    }

    fn print(&mut self, session: &Session) -> Result<(), String> {
        if session.read_only() || self.protected.is_some() || self.busy() || self.midi.recording() {
            return Err("Printing unavailable".into());
        }
        let rate = session.engine().sample_rate;
        let frames = self.render(session.doc().tempo_bpm, rate)?;
        let name = match self.tab {
            Some(Tab::Sampler) => "Slice",
            Some(Tab::Drums) => "Drums",
            _ => "Pattern",
        };
        // Capture the recipe with the PCM, never from a later draft when
        // the background writer returns. A shared WAV isn't a clip identity.
        let source = if self.tab == Some(Tab::Drums) {
            print::Source::Beat(frames, self.drums.rack.clone())
        } else {
            print::Source::Frames(frames)
        };
        self.printing = Some(print::spawn(
            session.paths.local.join("Prints"),
            name,
            source,
            rate,
            cursor(session),
        )?);
        self.status = "Writing WAV…".into();
        Ok(())
    }

    fn clap_available(&self, session: &Session) -> bool {
        self.tab == Some(Tab::Midi)
            && self.epoch == Some(session.studio_epoch())
            && !session.read_only()
            && self.protected.is_none()
            && !self.busy()
            && !self.midi.recording()
            && !session.host().scan_running()
    }

    fn print_clap(
        &mut self,
        session: &Session,
        key: &rizz_plugin::FileKey,
        id: &str,
        mode: print::Mode,
    ) -> Result<(), String> {
        if !self.clap_available(session) || self.discovery.is_some() {
            return Err("Instrument printing unavailable".into());
        }
        let rate = session.engine().sample_rate;
        let job = crate::instrument::Job {
            key: key.clone(),
            id: id.to_owned(),
            notes: self.midi.notes(),
            ticks: self.midi.length_ticks(),
            bpm: session.doc().tempo_bpm,
            rate,
        };
        if job.notes.is_empty() {
            return Err("Add notes to the piano roll first".into());
        }
        self.printing = Some(print::spawn(
            session.paths.local.join("Prints"),
            "Instrument",
            print::Source::Instrument(job, mode),
            rate,
            cursor(session),
        )?);
        self.status = "Printing instrument…".into();
        Ok(())
    }

    fn finished(
        &mut self,
        session: &mut Session,
        out: Result<impl Into<print::Printed>, String>,
        take: bool,
    ) {
        // Only a writer started by Record owns a latched destination. Review
        // can also deliver a file, but Use always imports to a new track.
        let from_writer = take && matches!(self.take, takes::Destination::Capturing(..));
        if take {
            self.recorder.select_input_for(None);
        }
        let track = if take
            && let takes::Destination::Capturing(target, _) = std::mem::take(&mut self.take)
        {
            target.track
        } else {
            None
        };
        let print::Printed(path, at_ticks, patch, beat) = match out {
            Ok(ok) => ok.into(),
            Err(e) => {
                self.status = e;
                return;
            }
        };
        if self.epoch != Some(session.studio_epoch()) {
            session.notices.push(format!(
                "Project changed. Audio retained at {}",
                path.display()
            ));
            return;
        }
        if take {
            self.last_take = Some(path.clone());
            if track.is_some_and(|id| !Self::can_overdub(session, id)) {
                self.status = format!(
                    "Overdub track removed or frozen · File kept at {}",
                    path.display()
                );
                session.notices.push(self.status.clone());
                return;
            }
        }
        if let Some(patch) = patch {
            let notice = match self.update_patch(session, Some(patch)) {
                Ok(()) => "Instrument patch remembered · Save the project to keep it".into(),
                Err(e) => format!("Patch not remembered: {e}"),
            };
            session.notices.push(notice);
        }
        let import = if let Some(rack) = beat {
            session.import_beat(path.clone(), at_ticks, rack)
        } else if from_writer {
            let passes = self.recorder.completed_passes(&path);
            session.import_passes(passes, track, at_ticks)
        } else if take {
            session.import_take(path.clone(), track, at_ticks)
        } else {
            session
                .apply(ModelAction::ImportFiles {
                    paths: vec![path.clone()],
                    track,
                    at_ticks,
                })
                .map(|_| ())
        };
        match import {
            Ok(_) => {
                if take {
                    self.take = takes::Destination::Importing(rizz_ui::model::take::TakeTarget {
                        track,
                        at: at_ticks,
                    });
                }
                self.status = "Importing audio…".into();
                self.importing = Some(rizz_persist::paths::canonical_path(&path).unwrap_or(path));
            }
            Err(e) => self.status = format!("Import failed: {e} · File kept at {}", path.display()),
        }
    }

    pub fn poll(&mut self, session: &mut Session) {
        self.recorder.poll();
        let changed = self.epoch != Some(session.studio_epoch());
        if changed {
            // External project replacement (e.g. recovery) must never transfer
            // a pending capture, preview or draft to the new editor.
            self.stop();
            if self.recorder.active() {
                self.recorder.stop();
            }
        }
        if !changed {
            self.poll_take(session);
        }
        if let Some(result) = self.recorder.take_finished() {
            self.finished(session, result, true);
        }
        if self.printing.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(job) = self.printing.take()
        {
            let result = job
                .join()
                .unwrap_or_else(|_| Err("Print worker failed".into()));
            self.finished(session, result, false);
        }
        if !session.media.importing()
            && let Some(path) = self.importing.take()
        {
            let added = if let takes::Destination::Importing(target) = self.take {
                self.take = takes::Destination::Idle;
                if target.track.is_some() {
                    "Added overdub"
                } else {
                    "Added new track"
                }
            } else {
                "Added new track"
            };
            self.status = if session
                .document()
                .media()
                .values()
                .any(|m| std::path::Path::new(m.path_absolute()) == path)
            {
                format!("{added} · {}", path.display())
            } else {
                format!("Import failed · File kept at {}", path.display())
            };
        }
        if changed {
            if self.recorder.active() || self.printing.is_some() {
                return;
            }
            if self.epoch.is_some() {
                *self = Self::default();
            }
            self.epoch = Some(session.studio_epoch());
            if let Some(data) = session.studio_data()
                && let Err(e) = self.restore(data)
            {
                self.protected = Some(e);
            }
            self.revisions = self.revision();
        }
        self.preview.poll();
        self.poll_pattern();
        self.keys.poll();
        if self.head().is_none() {
            self.timeline = None;
        }
        self.midi.poll(session.doc().tempo_bpm);
        if self
            .variations
            .is_some_and(|v| !self.variation_current(v, session))
        {
            self.stop();
            self.variations = None;
        }
        self.monitor_instrument(session);
        self.poll_live(session);
        self.follow.poll(session.doc().tempo_bpm);
        self.poll_parameters(session);
        self.sampler.poll();
        self.drums.poll();
        self.sync(session);
    }
}
