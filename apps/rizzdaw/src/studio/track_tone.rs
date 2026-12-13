//! Project edits and audition stay separate from the working piano roll.
use super::{Session, Studio, cursor, pattern};
use crate::{midi::Tone, session::track_tone::assigned};
use egui::{Button, ComboBox, Context, Modal, Ui};
use rizz_core::TrackId;
use rizz_ui::{
    model::UiModel,
    theme::{WARNING, signal},
};
mod design;

pub(super) struct Browser {
    track: Option<TrackId>,
    choice: Tone,
    pub(super) notice: String,
    page: usize,
}

enum Action {
    Audition,
    Set(Option<Tone>),
    Add,
    Draft,
}

impl Browser {
    fn ui(&mut self, ui: &mut Ui, session: &Session, draft: Tone) -> Option<Action> {
        ui.horizontal(|ui| {
            ui.heading("Inspire");
            ui.label(signal::field("Track tone  /  Piano roll"));
        });
        let tracks = &session.doc().tracks;
        let previous = self.track;
        let caption = self
            .track
            .and_then(|id| session.doc().track_index(id))
            .map_or_else(
                || "Piano roll only".to_owned(),
                |i| format!("{} · {}", i + 1, tracks[i].name),
            );
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(signal::field("Destination"));
            ComboBox::from_id_salt("tone_destination")
                .width(220.)
                .truncate()
                .selected_text(&caption)
                .show_ui(ui, |ui| {
                    for (i, track) in tracks.iter().enumerate() {
                        ui.selectable_value(
                            &mut self.track,
                            Some(track.id),
                            format!("{} · {}", i + 1, track.name),
                        );
                    }
                })
                .response
                .labelled_by(label.id)
                .on_hover_text(caption);
        });
        let voice = self
            .track
            .ok_or_else(|| "Design a sound for your first MIDI clip".to_owned())
            .and_then(|id| assigned(session.document(), id));
        if previous != self.track {
            self.choice = voice.as_ref().ok().copied().flatten().unwrap_or(draft);
            self.notice.clear();
        }
        let current = match &voice {
            Ok(Some(tone)) => format!("Shared voice · {tone:?}"),
            Ok(None) => "Per-clip voices".into(),
            Err(e) => e.clone(),
        };
        ui.strong(current);
        ui.separator();
        let mut action = design::editor(
            ui,
            &mut self.choice,
            &mut self.page,
            session.doc().tempo_bpm,
        )
        .then_some(Action::Audition);
        if !self.notice.is_empty() {
            ui.colored_label(WARNING, &self.notice);
        }
        ui.label(
            "Apply links every synth clip on this track. Use in piano roll edits only the draft.",
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button("Use in piano roll").clicked() {
                action = Some(Action::Draft);
            }
            if ui
                .add_enabled(voice.is_ok(), Button::new("Apply track tone"))
                .clicked()
            {
                action = Some(Action::Set(Some(self.choice)));
            }
            if ui
                .add_enabled(matches!(voice, Ok(Some(_))), Button::new("Unlink clips"))
                .on_hover_text("Keep each clip's current tone and edit voices independently again.")
                .clicked()
            {
                action = Some(Action::Set(None));
            }
        });
        ui.separator();
        if let Ok(assigned) = voice {
            let tone = assigned.unwrap_or(draft);
            ui.label(format!(
                "Add draft · {tone:?} · {}",
                crate::capture::position(cursor(session))
            ));
            if ui.button("Add MIDI to this track").clicked() {
                action = Some(Action::Add);
            }
        }
        if ui.button("Close").clicked() {
            ui.close();
        }
        action
    }
}

impl Studio {
    pub(super) fn tone_button(&mut self, ui: &mut Ui, session: &Session) {
        let target = session
            .selection()
            .track
            .or_else(|| session.doc().tracks.first().map(|t| t.id));
        let voice = target.and_then(|id| assigned(session.document(), id).ok().flatten());
        let caption = voice.map_or_else(
            || "Track tone…".to_owned(),
            |tone| format!("Track: {tone:?}…"),
        );
        if ui.add_enabled(!self.exclusive(), Button::new(caption))
            .on_hover_text("Audition native presets, share a tone or add the draft to an existing track. Shared tones override the draft voice in Arrange.")
            .on_disabled_hover_text("Finish editing first")
            .clicked() {
            self.stop();
            self.track_tone = Some(Browser { track:target, choice: voice.unwrap_or(self.midi.tone()), notice: String::new(),page:0 });
        }
    }

    pub(super) fn tone_browser(&mut self, ctx: &Context, session: &mut Session) {
        let Some(mut browser) = self.track_tone.take() else {
            return;
        };
        let modal = Modal::new(egui::Id::unique("native_track_tone")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.).clamp(260., 720.));
            if ctx.content_rect().height() >= 550. && browser.choice.patch().is_none() {
                return browser.ui(ui, session, self.midi.tone());
            }
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 64.).max(160.))
                .show(ui, |ui| browser.ui(ui, session, self.midi.tone()))
                .inner
        });
        if modal.should_close() {
            self.keys.stop();
            return;
        }
        match modal.inner {
            Some(Action::Draft) => {
                self.midi.set_tone(browser.choice);
                self.keys.stop();
                return;
            }
            Some(Action::Audition) => {
                let rate = session.engine().sample_rate;
                browser.notice = if session.audio.null {
                    "Null audio · audition muted".into()
                } else {
                    self.keys
                        .play(
                            crate::midi::synth::audition(
                                browser.choice,
                                60,
                                105,
                                rate,
                                session.doc().tempo_bpm,
                            ),
                            rate,
                            false,
                        )
                        .err()
                        .unwrap_or_default()
                };
            }
            Some(Action::Set(voice)) => {
                let Some(destination) = browser.track else {
                    return;
                };
                // Only rebase a still-current source; never revive a stale edit.
                let bound = self.source.as_ref().and_then(|src| {
                    let (track, clip) = src.current(session.document()).ok()?;
                    (track == destination).then_some(clip.id())
                });
                match session.set_track_tone(destination, voice) {
                    Ok(()) => {
                        if let Some(clip) =
                            bound.and_then(|id| session.document().track(destination)?.clip(id))
                        {
                            self.source = Some(pattern::Source(clip.clone()));
                        }
                        browser.notice = voice.map_or_else(
                            || "Clips unlinked".into(),
                            |v| format!("Applied {v:?} · project Undo to revert"),
                        );
                    }
                    Err(e) => browser.notice = e,
                }
            }
            Some(Action::Add) => match browser
                .track
                .ok_or_else(|| "Missing destination".to_string())
                .and_then(|id| self.add_midi_to_track(session, id))
            {
                Ok(()) => return,
                Err(e) => browser.notice = e,
            },
            None => {}
        }
        self.track_tone = Some(browser);
    }
}
