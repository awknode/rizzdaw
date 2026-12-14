//! Local-only. A worker prepares both sides; only the still-authorized UI can
//! start the existing shared-clock comparison player.
#[cfg(test)]
mod journey;
mod render;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::{Review, Session, State, Uuid, plan};
use crate::capture::comparison::Player;
use render::{Mix, Snapshot};
use rizz_ui::UiModel;

enum Stage {
    Rendering(JoinHandle<Result<Mix, &'static str>>),
    Ready(Mix),
    Failed(&'static str),
}

pub(super) struct Preview {
    id: Uuid,
    source: Snapshot,
    stop: Arc<AtomicBool>,
    stage: Stage,
    after: bool,
    matched: bool,
    play: bool,
    player: Option<Player>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Preview {
    fn start(
        s: &Session,
        id: Uuid,
        change: super::ClipGain,
        until: Instant,
        slot: &mut Weak<AtomicBool>,
    ) -> Result<Self, &'static str> {
        if slot.upgrade().is_some() {
            return Err("Wait for the previous preview to stop");
        }
        let source = Snapshot::capture(s)?;
        let input = source.clone();
        let stop = Arc::new(AtomicBool::new(false));
        *slot = Arc::downgrade(&stop);
        let cancel = stop.clone();
        let deadline = until.min(Instant::now() + Duration::from_secs(30));
        let job = thread::Builder::new()
            .name("gain-preview".into())
            .spawn(move || {
                let mut stopped = || cancel.load(Ordering::Acquire) || Instant::now() >= deadline;
                let mix = input.render(change, &mut stopped)?;
                if stopped() {
                    return Err("Cancelled or timed out");
                }
                Ok(mix)
            })
            .map_err(|_| "Cannot start preview worker")?;
        Ok(Self {
            id,
            source,
            stop,
            stage: Stage::Rendering(job),
            after: false,
            matched: true,
            play: false,
            player: None,
        })
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        match &self.stage {
            Stage::Rendering(_) => {
                ui.label("Preparing full mix…");
            }
            Stage::Failed(reason) => {
                ui.label(format!("A/B unavailable · {reason}"));
            }
            Stage::Ready(mix) => {
                ui.label(format!(
                    "Full mix · ticks [{}–{})",
                    mix.span.start.get(),
                    mix.span.end.get()
                ));
                ui.selectable_value(&mut self.after, false, "Before");
                ui.selectable_value(&mut self.after, true, "After");
                if mix.matched.is_some() {
                    ui.add_enabled(
                        self.player.is_none(),
                        egui::Checkbox::new(&mut self.matched, "Match loudness"),
                    );
                } else {
                    ui.label("Unmatched · need two LUFS readings");
                }
                let [a, b] = mix.monitor(self.matched).trims;
                ui.label(format!("Monitor A {a:+.2} / B {b:+.2} dB"));
                if self.source.null {
                    ui.label("Null audio · visual only");
                } else if self.player.is_some() {
                    if ui.button("Stop preview").clicked() {
                        self.player = None;
                    }
                    ui.ctx().request_repaint_after(Duration::from_millis(30));
                } else if ui.button("Play A/B · default output").clicked() {
                    self.play = true;
                }
            }
        }
    }

    fn poll(&mut self, until: Instant) {
        if matches!(&self.stage, Stage::Rendering(job) if job.is_finished()) {
            let failed = Stage::Failed("Worker stopped");
            if let Stage::Rendering(job) = std::mem::replace(&mut self.stage, failed) {
                self.stage = match job.join().unwrap_or(Err("Worker stopped")) {
                    Ok(mix) => Stage::Ready(mix),
                    Err(e) => Stage::Failed(e),
                };
            }
        }
        if std::mem::take(&mut self.play)
            && !self.source.null
            && let Stage::Ready(mix) = &self.stage
        {
            match Player::start_until(mix.monitor(self.matched).pair(), self.after, until) {
                Ok(p) => self.player = Some(p),
                Err(_) => self.stage = Stage::Failed("Check the default output and prepare again"),
            }
        }
        if let Some(p) = &mut self.player {
            match p.poll(self.after) {
                Ok(Some(_)) => (),
                Ok(None) => self.player = None,
                Err(_) => {
                    self.player = None;
                    self.stage = Stage::Failed("Audio output stopped");
                }
            }
        }
    }
}

impl Review {
    pub(in crate::link) fn preparing_preview(&self) -> bool {
        self.prepare.is_some()
    }

    pub(in crate::link) fn cancel_preview(&mut self) {
        self.prepare = None;
        self.preview = None;
    }

    pub(super) fn show_preview(&mut self, ui: &mut egui::Ui, session: &Session, id: Uuid) {
        ui.horizontal_wrapped(|ui| {
            if let Some(p) = self.preview.as_mut().filter(|p| p.id == id) {
                p.controls(ui);
                if ui.button("Discard preview").clicked() {
                    self.preview = None;
                }
            } else if session.engine().playing {
                ui.label("Stop transport to preview");
            } else if ui.button("Prepare full-mix A/B").clicked() {
                self.prepare = Some(id);
            }
        });
    }

    // Called after dispatch, including any local edit or transport action.
    pub(in crate::link) fn poll_preview(
        &mut self,
        s: &mut Session,
        ready: bool,
        slot: &mut Weak<AtomicBool>,
    ) {
        let request = self.prepare.take();
        let Some(id) = request.or_else(|| self.preview.as_ref().map(|p| p.id)) else {
            return;
        };
        let valid = self.receipts.iter().find(|r| r.id == id).and_then(|r| {
            let State::Pending { until, change } = r.state else {
                return None;
            };
            (ready
                && self.reviewing == Some(id)
                && !s.busy()
                && !s.engine().playing
                && !s.read_only()
                && s.edit_generation() == Some(r.payload.generation)
                && plan(s, r.payload) == Some(change)
                && Instant::now() < until)
                .then_some((until, change))
        });
        let Some((until, change)) = valid else {
            self.preview = None;
            if request.is_some() {
                s.notices
                    .push("A/B unavailable · check the selection and stop transport.".into());
            }
            return;
        };
        if request.is_some() {
            match Preview::start(s, id, change, until, slot) {
                Ok(p) => self.preview = Some(p),
                Err(reason) => s.notices.push(format!("A/B unavailable · {reason}")),
            }
        } else if let Some(p) = &mut self.preview {
            if p.source.current(s) {
                p.poll(until);
            } else {
                self.preview = None;
            }
        }
    }
}
