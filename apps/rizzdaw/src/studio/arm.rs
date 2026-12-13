//! The existing one-shot destination is the single source of arm state.
use super::{Session, Studio, Tab, cursor};
use rizz_core::TrackId;
use rizz_ui::model::{UiModel, take::TakeTarget};

impl Studio {
    pub(super) fn can_overdub(session: &Session, id: TrackId) -> bool {
        session
            .document()
            .track(id)
            .is_some_and(|track| !rizz_engine::freeze::is_frozen(track))
    }

    pub(crate) fn toggle_arm(&mut self, session: &mut Session, track: TrackId) {
        if self.exclusive()
            || self.epoch != Some(session.studio_epoch())
            || self.protected.is_some()
            || session.read_only()
        {
            return;
        }
        if self.record_panel_open() && self.take_target(session).track == Some(track) {
            self.switch(None);
        } else {
            let at = cursor(session);
            self.arm_take(
                session,
                Some(TakeTarget {
                    track: Some(track),
                    at,
                }),
            );
        }
    }

    pub(crate) fn input_peaks(&self) -> Option<[f32; 2]> {
        self.recorder.input_peaks()
    }

    // Check after arrangement intents, too: editing selection, replacing the
    // project or covering Studio must not leave a hidden microphone open.
    pub(crate) fn guard_meter(&mut self, session: &Session, visible: bool) {
        if self.recorder.metering()
            && (!visible
                || self.tab != Some(Tab::Record)
                || self.exclusive()
                || self.protected.is_some()
                || session.read_only()
                || self.epoch != Some(session.studio_epoch())
                || session.audio.null
                || self.meter_selection != Some(session.selection())
                || self
                    .take_target(session)
                    .track
                    .is_some_and(|id| !Self::can_overdub(session, id)))
        {
            self.recorder.stop_meter();
        }
        if !self.recorder.metering() {
            self.meter_selection = None;
        }
    }
}
