//! One-shot destinations. Nothing enters the arrangement until WAV delivery.
use super::{Session, Studio, Tab, cursor};
use rizz_core::Ticks;
use rizz_ui::model::{
    TransportCmd, UiModel,
    take::{TakeTarget, TakeView},
};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) enum Destination {
    /// No ghost after completion. Another Record still defaults to the cursor.
    #[default]
    Idle,
    Ready(Option<TakeTarget>),
    Capturing(TakeTarget, f64),
    Importing(TakeTarget),
}

fn valid(session: &Session, target: TakeTarget) -> bool {
    target
        .track
        .is_none_or(|id| session.document().track(id).is_some())
}

impl Studio {
    /// Open the controls, never the device. Only an explicit location is fixed.
    pub fn arm_take(&mut self, session: &mut Session, target: Option<TakeTarget>) {
        if self.exclusive()
            || self.epoch != Some(session.studio_epoch())
            || self.protected.is_some()
            || session.read_only()
        {
            return;
        }
        if let Some(target) = target
            && !valid(session, target)
        {
            self.reset_take();
            session
                .notices
                .push("Overdub track removed · Choose another track".into());
            return;
        }
        self.switch(Some(Tab::Record));
        if let Some(mut target) = target {
            target.at = target.at.max(0);
            self.take = Destination::Ready(Some(target));
            if !session.engine().playing {
                session
                    .audio
                    .transport(TransportCmd::Seek(Ticks(target.at)));
            }
        }
    }

    pub(super) fn reset_take(&mut self) {
        if !self.busy() {
            self.take = if self.record_panel_open() {
                Destination::Ready(None)
            } else {
                Destination::Idle
            };
        }
    }

    pub(super) fn take_target(&self, session: &Session) -> TakeTarget {
        match self.take {
            Destination::Ready(Some(target))
            | Destination::Capturing(target, _)
            | Destination::Importing(target) => target,
            _ => TakeTarget {
                track: None,
                at: cursor(session),
            },
        }
    }

    /// Use precisely the tick handed to the writer, not a second cursor read.
    pub(super) fn latch_take(&mut self, session: &Session, target: TakeTarget) {
        if matches!(self.take, Destination::Ready(_) | Destination::Idle)
            && self.record_panel_open()
        {
            self.take = Destination::Capturing(target, session.doc().tempo_bpm);
        }
    }

    pub(super) fn poll_take(&mut self, session: &mut Session) {
        match self.take {
            Destination::Ready(Some(target)) if !valid(session, target) => {
                self.reset_take();
                session
                    .notices
                    .push("Overdub track removed · Recording reset to new track".into());
            }
            Destination::Capturing(target, _)
                if self.recorder.recording()
                    && self.backing
                    && !self.started_backing
                    && !session.engine().playing =>
            {
                // The playhead may have moved since arming, including during count-in.
                session
                    .audio
                    .transport(TransportCmd::Seek(Ticks(target.at)));
                session.audio.transport(TransportCmd::Play);
                self.started_backing = true;
            }
            _ => {}
        }
    }

    pub fn take_view(&self, session: &Session) -> Option<TakeView> {
        if !self.record_panel_open()
            || self.epoch != Some(session.studio_epoch())
            || self.protected.is_some()
            || session.read_only()
        {
            return None;
        }
        let mut target = self.take_target(session);
        if !valid(session, target) {
            return None;
        }
        let (delta, length, phase, peaks) = match self.take {
            Destination::Idle => return None,
            Destination::Ready(_) => (0, 0, "Ready", Default::default()),
            Destination::Capturing(_, bpm) => self
                .recorder
                .progress(bpm)
                .unwrap_or_else(|| (0, 0, "Opening", Default::default())),
            Destination::Importing(_) => (0, 0, "Importing", Default::default()),
        };
        target.at = target.at.saturating_add(delta).max(0);
        Some(TakeView {
            target,
            length,
            phase,
            peaks,
        })
    }
}
