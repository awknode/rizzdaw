//! Project edits and audition stay separate from the working piano roll.
use super::{Session, Studio, cursor, pattern};
use crate::{midi::Tone, session::track_tone::assigned};
use egui::{Button, ComboBox, Context, Modal, Ui};
use rizz_core::TrackId;
use rizz_ui::{
    model::UiModel,
    theme::{WARNING, signal},
};

pub(super) struct Browser {
    track: TrackId,
    choice: Tone,
    notice: String,
}

enum Action {
    Audition,
    Set(Option<Tone>),
    Add,
}

impl Browser {
    fn ui(&mut self, ui: &mut Ui, session: &Session, draft: Tone) -> Option<Action> {
        ui.set_width((ui.ctx().content_rect().width() - 48.).clamp(260., 420.));
        ui.heading("Track tone");
        let tracks = &session.doc().tracks;
        let previous = self.track;
        let caption = session.doc().track_index(self.track).map_or_else(
            || "Missing destination".to_owned(),
            |i| format!("{} · {}", i + 1, tracks[i].name),
        );
        let label = ui.label(signal::field("Destination"));
        ComboBox::from_id_salt("tone_destination")
            .width(ui.available_width())
            .truncate()
            .selected_text(&caption)
            .show_ui(ui, |ui| {
                for (i, track) in tracks.iter().enumerate() {
                    ui.selectable_value(
                        &mut self.track,
                        track.id,
                        format!("{} · {}", i + 1, track.name),
                    );
                }
            })
            .response
            .labelled_by(label.id)
            .on_hover_text(caption);
        let voice = assigned(session.document(), self.track);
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
        ui.label(signal::field("Select a preset to audition"));
        let mut action = None;
        for (tone, description) in [
            (Tone::Silk, "Soft · smooth fundamental"),
            (Tone::Prism, "Bright · rich harmonics"),
            (Tone::Hollow, "Reedy · odd harmonics"),
        ] {
            ui.horizontal(|ui| {
                if ui
                    .add_sized(
                        [88., 26.],
                        Button::selectable(self.choice == tone, format!("{tone:?}")),
                    )
                    .clicked()
                {
                    self.choice = tone;
                    action = Some(Action::Audition);
                }
                ui.label(description);
            });
        }
        if !self.notice.is_empty() {
            ui.colored_label(WARNING, &self.notice);
        }
        ui.label("Apply to all existing and new synth MIDI clips. Audio and the piano roll draft stay unchanged.");
        ui.horizontal_wrapped(|ui| {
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
        if ui.add_enabled(!self.exclusive() && target.is_some(), Button::new(caption))
            .on_hover_text("Audition native presets, share a tone or add the draft to an existing track. Shared tones override the draft voice in Arrange.")
            .on_disabled_hover_text("Finish editing or add a track first")
            .clicked() && let Some(track) = target {
            self.stop();
            self.track_tone = Some(Browser { track, choice: voice.unwrap_or(self.midi.tone()), notice: String::new() });
        }
    }

    pub(super) fn tone_browser(&mut self, ctx: &Context, session: &mut Session) {
        let Some(mut browser) = self.track_tone.take() else {
            return;
        };
        let modal = Modal::new(egui::Id::unique("native_track_tone"))
            .show(ctx, |ui| browser.ui(ui, session, self.midi.tone()));
        if modal.should_close() {
            self.keys.stop();
            return;
        }
        match modal.inner {
            Some(Action::Audition) => {
                let rate = session.engine().sample_rate;
                browser.notice = if session.audio.null {
                    "Null audio · audition muted".into()
                } else {
                    self.keys
                        .play(browser.choice.audition(60, 105, rate), rate, false)
                        .err()
                        .unwrap_or_default()
                };
            }
            Some(Action::Set(voice)) => {
                // Only rebase a still-current source; never revive a stale edit.
                let bound = self.source.as_ref().and_then(|src| {
                    let (track, clip) = src.current(session.document()).ok()?;
                    (track == browser.track).then_some(clip.id())
                });
                match session.set_track_tone(browser.track, voice) {
                    Ok(()) => {
                        if let Some(clip) =
                            bound.and_then(|id| session.document().track(browser.track)?.clip(id))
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
            Some(Action::Add) => match self.add_midi_to_track(session, browser.track) {
                Ok(()) => return,
                Err(e) => browser.notice = e,
            },
            None => {}
        }
        self.track_tone = Some(browser);
    }
}
