//! Editor/worker only. The device still receives a single validated packet
//! via player::Sender. Neither this mailbox nor a snapshot reaches audio.
use super::*;
use std::sync::{Condvar, Mutex};
mod reuse;

struct Request {
    ticket: player::Ticket,
    job: Job,
}

// Editor-owned. A key-up before publication cancels work, including a
// complete render waiting for credit. Once committed only its original
// sender can taper the audible packet. Never look up the newest request.
pub(super) struct Press {
    key: player::ReleaseKey,
    pub(super) progress: ExportProgress,
}

impl Press {
    pub(super) fn release(self, sender: &mut player::Sender) {
        if !self.progress.cancel() {
            sender.release(&self.key);
        }
    }
}

struct Reply {
    ticket: player::Ticket,
    cue: Result<Cue>,
}

#[derive(Default)]
struct Mailbox {
    active: Option<ExportProgress>,
    pending: Option<Request>,
    ready: Option<Reply>,
    closed: bool,
}

// The editor has a unique handle. Closing revokes pending and in-flight
// renders without waiting for compilation. Join on the teardown owner.
pub(super) struct Queue {
    shared: Arc<(Mutex<Mailbox>, Condvar)>,
    session: player::Session,
    focused: bool,
}

impl Queue {
    pub(super) fn start(
        sender: &player::Sender,
        boundary: impl FnMut(usize) + Send + 'static,
    ) -> Result<(Self, JoinHandle<()>)> {
        Self::worker(sender, boundary, false)
    }

    pub(super) fn worker(
        sender: &player::Sender,
        mut boundary: impl FnMut(usize) + Send + 'static,
        reuse: bool,
    ) -> Result<(Self, JoinHandle<()>)> {
        let queue = Self {
            shared: Arc::default(),
            session: sender.session(),
            focused: true,
        };
        let shared = queue.shared.clone();
        let worker = thread::Builder::new()
            .name("rune-cue-queue".into())
            .spawn(move || {
                let (state, changed) = &*shared;
                let mut last = None;
                loop {
                    let Request { ticket, job } = {
                        let mut slot = changed
                            .wait_while(state.lock().unwrap(), |m| !m.closed && m.pending.is_none())
                            .unwrap();
                        if slot.closed {
                            return;
                        }
                        let next = slot.pending.take().unwrap();
                        slot.active = Some(next.job.cancel.clone());
                        next
                    };
                    let cue = if reuse {
                        reuse::render(&mut last, &ticket, job, &mut boundary)
                    } else {
                        job.render(&mut boundary)
                    };
                    let mut slot = state.lock().unwrap();
                    let active = slot.active.take().unwrap();
                    if cue.is_err() {
                        active.cue_failed();
                    }
                    if slot.closed {
                        return;
                    }
                    if !active.cancelled() && slot.pending.is_none() {
                        debug_assert!(slot.ready.is_none());
                        slot.ready = Some(Reply { ticket, cue });
                        changed.notify_one();
                    }
                }
            })?;
        Ok((queue, worker))
    }

    pub(super) fn request(
        &mut self,
        sender: &player::Sender,
        ctl: &DocumentController,
        clip: &Arc<Clip>,
        group: &[usize],
    ) -> Result<ExportProgress> {
        Ok(self.press(sender, ctl, clip, group)?.progress)
    }

    pub(super) fn press(
        &mut self,
        sender: &player::Sender,
        ctl: &DocumentController,
        clip: &Arc<Clip>,
        group: &[usize],
    ) -> Result<Press> {
        self.press_with(sender, ctl, || {
            Job::capture(
                ctl,
                clip,
                group,
                ExportProgress::default(),
                edges::Cut::Taper,
            )
        })
    }

    pub(super) fn press_loop(
        &mut self,
        sender: &player::Sender,
        ctl: &DocumentController,
    ) -> Result<Press> {
        self.press_with(sender, ctl, || Job::rehearsal(ctl, edges::Cut::Taper))
    }

    pub(super) fn press_lead(
        &mut self,
        sender: &player::Sender,
        ctl: &DocumentController,
        lead_ticks: i64,
    ) -> Result<Press> {
        self.press_context(sender, ctl, lead_ticks, 0)
    }

    pub(super) fn press_context(
        &mut self,
        sender: &player::Sender,
        ctl: &DocumentController,
        lead_ticks: i64,
        post_ticks: i64,
    ) -> Result<Press> {
        self.press_with(sender, ctl, || {
            Job::with_context(ctl, edges::Cut::Taper, lead_ticks, post_ticks)
        })
    }

    fn press_with(
        &mut self,
        sender: &player::Sender,
        ctl: &DocumentController,
        capture: impl FnOnce() -> Result<Job>,
    ) -> Result<Press> {
        ensure!(self.session.owns(sender), "Audition session changed");
        ensure!(self.focused, "Audition requires editor focus");
        // Reject bad spans before disturbing a valid preview.
        let job = capture()?;
        let ticket = sender.request(ctl);
        Ok(self.enqueue(ticket, job))
    }

    fn enqueue(&mut self, ticket: player::Ticket, job: Job) -> Press {
        let press = Press {
            key: ticket.release_key(),
            progress: job.cancel.clone(),
        };
        let (state, changed) = &*self.shared;
        let mut slot = state.lock().unwrap();
        if let Some(active) = &slot.active {
            active.cancel();
        }
        let old = slot.pending.replace(Request { ticket, job });
        let late = slot.ready.take();
        drop(slot);
        changed.notify_one();
        if let Some(old) = old {
            old.job.cancel.cancel();
        }
        discard(late);
        press
    }

    // Test synchronization only. Never wait in the poll or delivery paths.
    pub(super) fn wait_ready(&self) {
        let (state, changed) = &*self.shared;
        let (slot, _) = changed
            .wait_timeout_while(
                state.lock().unwrap(),
                std::time::Duration::from_secs(30),
                |m| m.ready.is_none(),
            )
            .unwrap();
        assert!(slot.ready.is_some());
    }

    pub(super) fn poll(
        &mut self,
        sender: &mut player::Sender,
        ctl: &DocumentController,
    ) -> Result<Option<bool>> {
        // A stale device poll must not collect an old credit or take a
        // ready result belonging to the replacement session.
        if !self.session.owns(sender) {
            return Ok(None);
        }
        let credit = sender.has_credit();
        let (state, _) = &*self.shared;
        // Only an actual publication needs credit. Surface failures now,
        // and clear released previews without waiting for the next callback.
        let reply = state.lock().unwrap().ready.take_if(|r| {
            credit
                || match &r.cue {
                    Err(_) => true,
                    Ok(cue) => cue.progress.as_ref().is_some_and(ExportProgress::cancelled),
                }
        });
        let Some(Reply { ticket, cue }) = reply else {
            return Ok(None);
        };
        let cue = cue?;
        let progress = cue.progress.clone();
        if progress.as_ref().is_some_and(ExportProgress::cancelled) {
            return Ok(Some(false));
        }
        let published = sender.publish(ctl, ticket, cue);
        if !published && let Some(progress) = progress {
            progress.cancel();
        }
        Ok(Some(published))
    }
}

fn discard(reply: Option<Reply>) {
    if let Some(Reply { cue: Ok(cue), .. }) = reply
        && let Some(progress) = cue.progress
    {
        progress.cancel();
    }
}

impl Queue {
    // Editor only. Revoke before taking the mailbox lock, while the old
    // sender is still attached. Refocus never replays a held key or grants
    // a new credit: the old packet must make its normal retirement trip.
    pub(super) fn blur(&mut self, sender: &player::Sender) {
        if !self.session.owns(sender) || !self.focused {
            return;
        }
        self.focused = false;
        self.session.revoke();
        self.clear(false);
    }

    pub(super) fn refocus(&mut self, sender: &player::Sender) {
        if self.session.owns(sender) {
            self.focused = true;
        }
    }

    // Enforce old-session teardown even if the OS never delivered blur.
    // Only a fresh focus notification for the new owner can resume input.
    pub(super) fn replace(&mut self, old: &player::Sender, new: &player::Sender) -> bool {
        if !self.session.owns(old) || self.session.owns(new) {
            return false;
        }
        self.blur(old);
        self.session = new.session();
        true
    }

    fn clear(&mut self, closing: bool) {
        let (state, changed) = &*self.shared;
        let mut slot = state.lock().unwrap();
        slot.closed = closing;
        if let Some(active) = &slot.active {
            active.cancel();
        }
        let pending = slot.pending.take();
        let late = slot.ready.take();
        drop(slot);
        changed.notify_one();
        if let Some(req) = pending {
            req.job.cancel.cancel();
        }
        discard(late);
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        self.session.revoke();
        self.clear(true);
    }
}

#[test]
fn selected_mix_cue_press_terminates_failed_render_even_without_credit() -> Result<()> {
    let folder = super::super::tests::Folder::new()?;
    let file = DocumentController::create(&folder.0.join("Failed cue.rizz"))?;
    let mut ctl = DocumentController::open(file, true)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = |c: &DocumentController| c.project().track(id).unwrap().clips()[0].clone();
    ctl.insert_note(&clip(&ctl), 960, 60, 480, 96)?;
    let source = clip(&ctl);
    for cache in [false, true] {
        let (mut sender, _bridge) = player::bridge();
        sender.observe(&mut ctl);
        let (mut q, worker) = Queue::worker(&sender, |_| {}, cache)?;
        q.request(&sender, &ctl, &source, &[0])?;
        q.wait_ready();
        assert_eq!(q.poll(&mut sender, &ctl)?, Some(true));
        assert!(!sender.has_credit());
        // Inject a history overrun after capture. It must reach the worker's
        // post-compile guard before allocating or rendering the long range.
        let mut job = Job::capture(
            &ctl,
            &source,
            &[0],
            ExportProgress::default(),
            edges::Cut::Taper,
        )?;
        job.first = 28_800_000;
        job.end = job.first + 1;
        let failed = q.enqueue(sender.request(&ctl), job);
        q.wait_ready();
        assert_eq!(failed.progress.stage(), "Failed");
        assert!(failed.progress.completed_phases().is_none());
        assert!(!failed.progress.cancel());
        let error = q.poll(&mut sender, &ctl).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Compensated cue exceeds preroll budget")
        );
        assert_eq!(q.poll(&mut sender, &ctl)?, None);
        assert!(!sender.has_credit());
        drop(q);
        worker.join().unwrap();
    }
    Ok(())
}

#[test]
fn selected_mix_cue_queue_replaces_waiting_work_and_closes_during_preroll() -> Result<()> {
    use std::{sync::mpsc::sync_channel, time::Duration};
    let timeout = Duration::from_secs(30);
    let folder = super::super::tests::Folder::new()?;
    let file = DocumentController::create(&folder.0.join("Queue.rizz"))?;
    let mut ctl = DocumentController::open(file, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let clip = |c: &DocumentController| c.project().track(id).unwrap().clips()[0].clone();
    for (start, key) in [(960, 60), (1920, 64), (14400, 67)] {
        ctl.insert_note(&clip(&ctl), start, key, 480, 96)?;
    }
    let source = clip(&ctl);
    let (mut sender, mut bridge) = player::bridge();
    sender.observe(&mut ctl);
    let (started, entered) = sync_channel(1);
    let (resume, gate) = sync_channel(1);
    let (mut queue, worker) = Queue::start(&sender, move |at| {
        if at == BLOCK {
            started.send(thread::current().id()).unwrap();
            gate.recv_timeout(timeout).unwrap();
        }
    })?;
    let first = queue.request(&sender, &ctl, &source, &[2])?;
    let worker_id = entered.recv_timeout(timeout)?;
    let pending = queue.press(&sender, &ctl, &source, &[1])?;
    let middle = pending.progress.clone();
    pending.release(&mut sender);
    assert!(middle.cancelled());
    let last = queue.request(&sender, &ctl, &source, &[0])?;
    assert!(first.cancelled() && middle.cancelled() && !last.cancelled());
    assert_eq!(queue.poll(&mut sender, &ctl)?, None);
    resume.send(())?;
    assert_eq!(entered.recv_timeout(timeout)?, worker_id);
    resume.send(())?;
    queue.wait_ready();
    assert!(queue.request(&sender, &ctl, &source, &[]).is_err());
    bridge.reconnect();
    assert_eq!(queue.poll(&mut sender, &ctl)?, Some(false));
    assert!(last.cancelled());
    let late = queue.request(&sender, &ctl, &source, &[0])?;
    assert_eq!(entered.recv_timeout(timeout)?, worker_id);
    resume.send(())?;
    queue.wait_ready();
    let valid = queue.request(&sender, &ctl, &source, &[1])?;
    assert!(late.cancelled());
    assert_eq!(entered.recv_timeout(timeout)?, worker_id);
    resume.send(())?;
    queue.wait_ready();
    assert_eq!(queue.poll(&mut sender, &ctl)?, Some(true));
    assert!(!valid.cancel());
    // A slow callback still owns the last packet, so publication must
    // defer without consuming the new result, even if the render finished.
    let waiting = queue.request(&sender, &ctl, &source, &[0])?;
    assert_eq!(entered.recv_timeout(timeout)?, worker_id);
    resume.send(())?;
    queue.wait_ready();
    assert_eq!(queue.poll(&mut sender, &ctl)?, None);
    assert!(!waiting.cancelled());
    let running = queue.request(&sender, &ctl, &source, &[2])?;
    assert!(waiting.cancelled());
    assert_eq!(entered.recv_timeout(timeout)?, worker_id);
    let pending = queue.request(&sender, &ctl, &source, &[0])?;
    drop(queue);
    assert!(running.cancelled() && pending.cancelled());
    resume.send(())?;
    worker.join().unwrap();
    assert!(entered.try_recv().is_err());

    // No newer request here: dropping the sole editor must itself cancel
    // the active render before the next block, even during long pre-roll.
    let (started, entered) = sync_channel(1);
    let (resume, gate) = sync_channel(1);
    let (mut queue, worker) = Queue::start(&sender, move |at| {
        assert!(at <= BLOCK, "render continued after teardown");
        if at == BLOCK {
            started.send(()).unwrap();
            gate.recv_timeout(timeout).unwrap();
        }
    })?;
    let only = queue.request(&sender, &ctl, &source, &[2])?;
    entered.recv_timeout(timeout)?;
    assert!(!only.cancelled());
    drop(queue);
    assert!(only.cancelled());
    resume.send(())?;
    worker.join().unwrap();
    Ok(())
}
