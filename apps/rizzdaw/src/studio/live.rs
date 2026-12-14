//! One linear, synth-only take. The roll and its source binding stay intact.
use super::{Session, Studio, Tab, cursor, pattern};
use egui::{Button, Ui};
use rizz_core::{TempoBpm, Ticks};
use rizz_ui::model::{TransportCmd, UiModel};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

pub(super) enum Pass {
    Recording {
        at: Ticks,
        tempo: TempoBpm,
        start: Instant,
        rolling: bool,
    },
    // Keep an independent snapshot through the async render/import. On failure
    // the user can retry at the latched location without re-performing.
    Delivery(pattern::Edit),
}

impl Studio {
    fn live_blocker(&self, session: &Session) -> Option<&'static str> {
        if self.tab != Some(Tab::Midi)
            || self.sampled
            || self.epoch != Some(session.studio_epoch())
            || self.protected.is_some()
            || session.read_only()
            || self.exclusive()
            || session.busy()
            || self.discovery.is_some()
        {
            Some("Finish pending edits and choose Synth first")
        } else if session.engine().playing || session.doc().loop_enabled {
            Some("Stop the song and turn off Loop for a linear take")
        } else if !self.midi.live_ready() {
            Some("Select a MIDI input or enable Keys A–K in the piano roll")
        } else {
            None
        }
    }

    pub(super) fn start_live(&mut self, session: &mut Session) -> Result<(), String> {
        if let Some(reason) = self.live_blocker(session) {
            return Err(reason.into());
        }
        if self.comparison {
            self.pending_audio = Some(super::LocalAudio::Live);
            return Ok(());
        }
        let at = Ticks(cursor(session));
        let tempo = session.document().tempo();
        if !session.audio.null {
            self.monitor_keys(session)?;
        }
        self.preview.stop();
        self.timeline = None;
        self.keys.stop();
        self.midi.take_triggers();
        self.midi.begin_linear(tempo.get())?;
        self.live = Some(Pass::Recording {
            at,
            tempo,
            start: Instant::now(),
            rolling: false,
        });
        session.audio.transport(TransportCmd::Seek(at));
        session.audio.transport(TransportCmd::Play);
        self.status.clear();
        Ok(())
    }

    pub(super) fn poll_live(&mut self, session: &mut Session) {
        let Some(Pass::Recording {
            rolling,
            start,
            tempo,
            ..
        }) = &mut self.live
        else {
            return;
        };
        let engine = session.engine();
        if engine.playing {
            *rolling = true;
        }
        if session.document().tempo() != *tempo
            || session.doc().loop_enabled
            || engine.fault_reset
            || (!engine.playing && (*rolling || start.elapsed() >= Duration::from_secs(2)))
        {
            self.finish_live(
                session,
                Some("Transport interrupted · Check playback and try again"),
            );
        } else if self.midi.linear_done() {
            self.finish_live(session, None);
        }
    }

    fn finish_live(&mut self, session: &mut Session, cancel: Option<&str>) {
        let Some(Pass::Recording { at, tempo, .. }) = self.live else {
            return;
        };
        self.live = None;
        session.audio.transport(TransportCmd::Stop);
        let result = self.midi.end_linear();
        if let Some(reason) = cancel {
            self.status = reason.into();
        } else if self.epoch != Some(session.studio_epoch())
            || session.document().tempo() != tempo
            || session.read_only()
        {
            self.status = "Project changed · MIDI take not added".into();
        } else {
            match result {
                Ok((data, len)) => {
                    self.live = Some(Pass::Delivery(pattern::Edit::recorded(
                        session, at, data, len,
                    )));
                    self.deliver_live(session);
                }
                Err(reason) => self.status = format!("{reason} · MIDI take not added"),
            }
        }
    }

    fn deliver_live(&mut self, session: &mut Session) {
        let Some(Pass::Delivery(edit)) = &self.live else {
            return;
        };
        if self.pending_pattern.is_some() || self.epoch != Some(session.studio_epoch()) {
            return;
        }
        match session.import_pattern(edit.clone()) {
            Ok(job) => {
                self.pending_pattern = Some(pattern::Submission::midi(job));
                self.status = "Rendering recorded MIDI…".into();
            }
            Err(e) => self.status = format!("MIDI take not added · {e}"),
        }
    }

    pub(super) fn live_controls(&mut self, ui: &mut Ui, session: &mut Session) {
        ui.horizontal_wrapped(|ui| {
            match self.live {
                Some(Pass::Recording { at, .. }) => {
                    if ui.button("Stop & add MIDI").clicked() {
                        self.finish_live(session, None);
                        return;
                    }
                    if ui.button("Cancel MIDI take").clicked() {
                        self.finish_live(session, Some("MIDI take cancelled"));
                        return;
                    }
                    ui.strong(format!("Recording from {}", crate::capture::position(at.get())));
                    self.midi.live_keys(ui);
                    ui.label(if session.audio.null { "Null audio · silent" } else { "Monitoring · default output" });
                }
                Some(Pass::Delivery(_)) => {
                    if self.pending_pattern.is_none() {
                        ui.label("Take kept in memory");
                        if ui.button("Retry MIDI import").clicked() { self.deliver_live(session); }
                        if ui.button("Discard MIDI take").clicked() { self.live = None; }
                    }
                }
                None => {
                    let blocker = self.live_blocker(session);
                    if ui.add_enabled(blocker.is_none(), Button::new("Record MIDI"))
                        .on_hover_text("Play the arrangement and record a new editable synth clip from the cursor. Auto-stop at 16 bars. Keeps your draft.")
                        .on_disabled_hover_text(blocker.unwrap_or_default()).clicked()
                        && let Err(e) = self.start_live(session) {
                        self.status = format!("MIDI recording unavailable · {e}");
                    }
                    ui.add_enabled_ui(!self.exclusive() && self.discovery.is_none(), |ui| {
                        ui.menu_button("Live CLAP…", |ui| self.live_menu(ui, session));
                    });
                    self.freeze_control(ui,session);
                    let on = self.midi.monitoring();
                    if ui.add_enabled(!self.exclusive() && !session.audio.null, Button::new("Monitor keys").selected(on))
                        .on_hover_text("Play the selected live instrument or the built-in synth. Record MIDI enables monitoring automatically.")
                        .on_disabled_hover_text("Requires audio output and an idle piano roll").clicked() {
                        if on { self.midi.close_monitor(); }
                        else if let Err(e) = self.monitor_keys(session) { self.status = format!("Monitor unavailable · {e}"); }
                    }
                    ui.small(if self.instrument_monitor.is_some() { "Live CLAP · Notes and sustain · New clip at cursor" } else { "New clip at cursor · Sustain recorded · Bend ±2 / mod wheel live only" });
                }
            }
        });
    }
}
