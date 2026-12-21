//! Test-only output stage after normal engine processing. A caller must
//! explicitly grant the whole callback to the cue. A partial stop, playing
//! transport, wet monitor, or fault always retains its original output.
use super::{Cue, DocumentController, edges};
use rizz_engine::alloc_guard;
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

// The editor captures the requested stream before the worker starts. The
// callback receives a value snapshot, never a document or device handle.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Stream {
    revision: u64,
    plan: u64,
    device: u64,
    rate: u32,
}

impl Stream {
    pub(super) fn capture(ctl: &DocumentController, device: u64) -> Self {
        Self {
            revision: ctl.document_revision(),
            plan: ctl.audio.plan.generation(),
            device,
            rate: ctl.render_rate(),
        }
    }
}

pub(super) struct Ticket {
    epoch: u64,
    owner: Arc<AtomicU64>,
    stream: Stream,
}

// No publication authority. Any interruption (including a processed Seek
// while stopped) advances the output epoch independently of requests.
pub(super) struct Previous {
    epoch: u64,
    owner: std::sync::Weak<AtomicU64>,
    stream: Stream,
}

impl Previous {
    pub(super) fn capture(ticket: &Ticket) -> Self {
        Self {
            epoch: ticket.epoch,
            owner: Arc::downgrade(&ticket.owner),
            stream: ticket.stream,
        }
    }

    pub(super) fn immediately_precedes(&self, ticket: &Ticket) -> bool {
        self.epoch.checked_add(1) == Some(ticket.epoch)
            && self.stream == ticket.stream
            && self.owner.ptr_eq(&Arc::downgrade(&ticket.owner))
            && ticket.owner.load(Ordering::Acquire) == ticket.epoch
    }
}

// Retain a key-up identity without duplicating publication authority.
pub(super) struct ReleaseKey {
    epoch: u64,
    owner: Arc<AtomicU64>,
}

impl Ticket {
    pub(super) fn release_key(&self) -> ReleaseKey {
        ReleaseKey {
            epoch: self.epoch,
            owner: self.owner.clone(),
        }
    }
}
struct Packet {
    ticket: Ticket,
    cue: Cue,
    at: usize,
    release: Option<edges::Release>,
}

pub(super) struct Port {
    epoch: Arc<AtomicU64>,
    release_epoch: Arc<AtomicU64>,
    send: Producer<Packet>,
    returned: Consumer<Packet>,
    outstanding: bool,
}

pub(super) struct Output {
    epoch: Arc<AtomicU64>,
    release_epoch: Arc<AtomicU64>,
    pending: Consumer<Packet>,
    retired: Producer<Packet>,
    active: Option<Packet>,
}

pub(super) fn pair() -> (Port, Output) {
    let (send, pending) = RingBuffer::new(1);
    let (retired, returned) = RingBuffer::new(1);
    let epoch = Arc::new(AtomicU64::new(0));
    let release_epoch = Arc::new(AtomicU64::new(0));
    (
        Port {
            epoch: epoch.clone(),
            release_epoch: release_epoch.clone(),
            send,
            returned,
            outstanding: false,
        },
        Output {
            epoch,
            release_epoch,
            pending,
            retired,
            active: None,
        },
    )
}

impl Port {
    // Only an explicit preview release may fade. A transport command,
    // replaced device, changed document or new key always preempts it.
    fn release(&mut self, key: &ReleaseKey) {
        if Arc::ptr_eq(&key.owner, &self.epoch) && key.epoch == self.epoch.load(Ordering::Acquire) {
            self.release_epoch.store(key.epoch, Ordering::Release);
        }
    }

    fn cancel(&self) -> u64 {
        self.epoch.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
    }

    pub(super) fn request(&self, stream: Stream) -> Ticket {
        Ticket {
            epoch: self.cancel(),
            owner: self.epoch.clone(),
            stream,
        }
    }

    // A rejected worker result is dropped here on the editor thread. Only
    // explicit collection of the previous packet releases publication credit.
    pub(super) fn publish(&mut self, ticket: Ticket, mut cue: Cue, now: Stream) -> bool {
        let [l, r] = &cue.samples;
        if self.outstanding
            || !Arc::ptr_eq(&ticket.owner, &self.epoch)
            || ticket.epoch != self.epoch.load(Ordering::Acquire)
            || ticket.epoch == self.release_epoch.load(Ordering::Acquire)
            || ticket.stream != now
            || cue.revision != now.revision
            || cue.plan != now.plan
            || cue.rate != now.rate
            || l.is_empty()
            || l.len() != r.len()
            || l.len() > super::MAX_CUE_FRAMES
            || !l.iter().chain(r).all(|x| x.is_finite())
        {
            return false;
        }
        // Cancellation and publication compete for the same transition.
        // Single credit guarantees room, and no progress state travels to DSP.
        let progress = cue.progress.take();
        if progress.as_ref().is_some_and(|p| p.commit().is_err()) {
            return false;
        }
        self.outstanding = self
            .send
            .push(Packet {
                ticket,
                cue,
                at: 0,
                release: None,
            })
            .is_ok();
        if self.outstanding
            && let Some(p) = progress
        {
            p.complete();
        }
        self.outstanding
    }

    pub(super) fn collect(&mut self) -> Option<Cue> {
        let packet = self.returned.pop().ok()?;
        self.outstanding = false;
        Some(packet.cue)
    }
}

impl Output {
    fn retire(&mut self) {
        if let Some(packet) = self.active.take()
            && let Err(PushError::Full(mut packet)) = self.retired.push(packet)
        {
            // Defensive under single credit: retry retirement, never replay
            // a rejected buffer even if the old device identity reappears.
            packet.at = packet.cue.samples[0].len();
            self.active = Some(packet);
        }
    }

    pub(super) fn render(
        &mut self,
        stream: Stream,
        parked: bool,
        left: &mut [f32],
        right: &mut [f32],
    ) -> usize {
        if !parked {
            // Revoke even an in-flight worker that has not published yet.
            self.epoch.fetch_add(1, Ordering::AcqRel);
        }
        if self.active.is_none() {
            self.active = self.pending.pop().ok();
        }
        let Some(packet) = &mut self.active else {
            return 0;
        };
        let [a, b] = &packet.cue.samples;
        if !parked
            || packet.ticket.epoch != self.epoch.load(Ordering::Acquire)
            || packet.ticket.stream != stream
            || packet.at >= a.len()
            || left.len() != right.len()
        {
            self.retire();
            return 0;
        }
        if packet.release.is_none()
            && packet.ticket.epoch == self.release_epoch.load(Ordering::Acquire)
        {
            // A cancelled queued cue must never start with a lone attack.
            if packet.at == 0 {
                self.retire();
                return 0;
            }
            packet.release = Some(edges::Release::new(packet.at, a.len(), stream.rate));
        }
        let stop = packet.release.map_or(a.len(), |release| release.stop);
        let n = left.len().min(stop.saturating_sub(packet.at));
        let end = packet.at + n;
        left[..n].copy_from_slice(&a[packet.at..end]);
        right[..n].copy_from_slice(&b[packet.at..end]);
        if let Some(release) = packet.release {
            release.apply(packet.at, &mut left[..n], &mut right[..n]);
        }
        left[n..].fill(0.);
        right[n..].fill(0.);
        packet.at = end;
        if end == stop {
            self.retire();
        }
        n
    }
}

// Test-only endpoint: no controller access from the callback. A driver
// change invalidates tickets even when rate and buffer size stay unchanged.
pub(in crate::controller) struct Bridge {
    output: Output,
    device: Arc<AtomicU64>,
    revision: Arc<AtomicU64>,
}

pub(in crate::controller) struct Sender {
    port: Port,
    device: Arc<AtomicU64>,
    revision: Arc<AtomicU64>,
}

pub(in crate::controller) fn bridge() -> (Sender, Bridge) {
    let (port, output) = pair();
    let revision = Arc::new(AtomicU64::new(1));
    let device = Arc::new(AtomicU64::new(0));
    (
        Sender {
            port,
            device: device.clone(),
            revision: revision.clone(),
        },
        Bridge {
            output,
            device,
            revision,
        },
    )
}

// Editor-only revocation authority. Retain just the counter, not the
// document, device, publication port or any retired PCM.
pub(super) struct Session(Arc<AtomicU64>);

impl Session {
    pub(super) fn owns(&self, sender: &Sender) -> bool {
        Arc::ptr_eq(&self.0, &sender.port.epoch)
    }

    pub(super) fn revoke(&self) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }
}

impl Sender {
    pub(super) fn session(&self) -> Session {
        Session(self.port.epoch.clone())
    }

    pub(super) fn release(&mut self, key: &ReleaseKey) {
        self.port.release(key);
    }

    pub(super) fn observe(&self, ctl: &mut DocumentController) {
        ctl.history.cue_revision = Some(self.revision.clone());
        ctl.history.publish_cue_revision();
    }

    // Capture before spawning the worker. Never label a completed buffer
    // with a later stream's rate, device identity or document generation.
    pub(super) fn request(&self, ctl: &DocumentController) -> Ticket {
        let stream = Stream::capture(ctl, self.device.load(Ordering::Acquire));
        self.port.request(stream)
    }

    pub(super) fn publish(&mut self, ctl: &DocumentController, ticket: Ticket, cue: Cue) -> bool {
        let now = Stream::capture(ctl, self.device.load(Ordering::Acquire));
        ctl.history
            .cue_revision
            .as_ref()
            .is_some_and(|r| Arc::ptr_eq(r, &self.revision))
            && self.port.publish(ticket, cue, now)
    }

    // Synthetic signal for the isolated renderer ownership fixtures only.
    pub(in crate::controller) fn probe(&self, plan: u64, rate: u32) -> Probe {
        let stream = Stream {
            revision: self.revision.load(Ordering::Acquire),
            plan,
            rate,
            device: self.device.load(Ordering::Acquire),
        };
        Probe(self.port.request(stream))
    }

    pub(in crate::controller) fn finish_probe(
        &mut self,
        probe: Probe,
        samples: [Vec<f32>; 2],
    ) -> bool {
        let ticket = probe.0;
        let stream = ticket.stream;
        let cue = Cue {
            progress: None,
            revision: stream.revision,
            plan: stream.plan,
            rate: stream.rate,
            samples,
        };
        let now = Stream {
            revision: self.revision.load(Ordering::Acquire),
            device: self.device.load(Ordering::Acquire),
            ..stream
        };
        self.port.publish(ticket, cue, now)
    }

    pub(in crate::controller) fn edit(&self) {
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub(in crate::controller) fn returned(&mut self) -> bool {
        self.port.collect().is_some()
    }

    // Keep the latest result on the editor side until the callback has
    // actually retired the superseded audio. Never consume a ticket twice.
    pub(super) fn has_credit(&mut self) -> bool {
        !self.port.outstanding || self.returned()
    }
}

pub(in crate::controller) struct Probe(Ticket);

impl Bridge {
    pub(in crate::controller) fn reconnect(&mut self) {
        self.device.fetch_add(1, Ordering::Release);
        self.output.epoch.fetch_add(1, Ordering::AcqRel);
    }

    pub(in crate::controller) fn deliver(
        &mut self,
        engine: &rizz_engine::Engine,
        out: &mut [&mut [f32]],
        frames: usize,
        idle: bool,
    ) {
        let plan = engine.active_plan();
        let stream = Stream {
            revision: self.revision.load(Ordering::Acquire),
            plan: plan.map_or(0, |p| p.generation()),
            device: self.device.load(Ordering::Acquire),
            rate: engine.config().sample_rate,
        };
        if let [l, r] = out
            && l.len() == frames
            && r.len() == frames
        {
            self.output.render(
                stream,
                idle && plan.is_some() && !engine.is_playing() && !engine.is_faulted(),
                l,
                r,
            );
        } else {
            self.output.render(stream, false, &mut [], &mut []);
        }
    }
}

#[test]
fn selected_mix_cue_queue_identical_streams_cannot_exchange_authority() {
    let stream = Stream {
        revision: 1,
        plan: 2,
        device: 3,
        rate: 48_000,
    };
    let cue = || Cue {
        progress: None,
        revision: stream.revision,
        plan: stream.plan,
        rate: stream.rate,
        samples: [vec![0.25; 16], vec![-0.5; 16]],
    };
    let (old, _previous) = pair();
    let (mut current, mut output) = pair();
    let stale = old.request(stream);
    let valid = current.request(stream);
    assert_eq!(stale.epoch, valid.epoch);
    let release = stale.release_key();
    assert!(!current.publish(stale, cue(), stream));
    assert!(current.publish(valid, cue(), stream));
    current.release(&release);
    let mut left = [0.; 16];
    let mut right = [0.; 16];
    assert_eq!(
        alloc_guard::assert_no_alloc(|| output.render(stream, true, &mut left, &mut right)),
        16
    );
    assert_eq!(left, [0.25; 16]);
    assert_eq!(right, [-0.5; 16]);
    assert!(current.collect().is_some());
}

#[test]
fn selected_mix_cue_release_is_bounded_across_callbacks_and_yields_to_transport() {
    assert!(alloc_guard::is_installed());
    let stream = Stream {
        revision: 1,
        plan: 2,
        device: 3,
        rate: 48_000,
    };
    let cue = || Cue {
        progress: None,
        revision: 1,
        plan: 2,
        rate: 48_000,
        samples: [vec![1.; 1000], vec![-0.5; 1000]],
    };
    let (mut port, mut output) = pair();
    let ticket = port.request(stream);
    let stale = ticket.release_key();
    port.release(&stale);
    assert!(!port.publish(ticket, cue(), stream));
    let mut render = |n: usize, parked: bool| {
        let mut left = [0.75; 257];
        let mut right = [-0.125; 257];
        let copied = alloc_guard::assert_no_alloc(|| {
            output.render(stream, parked, &mut left[..n], &mut right[..n])
        });
        if copied == 0 {
            assert_eq!(left, [0.75; 257]);
            assert_eq!(right, [-0.125; 257]);
        } else {
            assert!(
                left[..n]
                    .iter()
                    .zip(&right[..n])
                    .all(|(&a, &b)| b == -0.5 * a)
            );
            assert!(left[copied..n].iter().all(|&x| x == 0.));
        }
        (copied, left)
    };
    let ticket = port.request(stream);
    let queued = ticket.release_key();
    assert!(port.publish(ticket, cue(), stream));
    port.release(&queued);
    port.release(&stale);
    assert_eq!(render(17, true).0, 0);
    assert!(port.collect().is_some());
    for interrupt in [false, true] {
        let ticket = port.request(stream);
        let playing = ticket.release_key();
        port.release(&stale);
        assert!(port.publish(ticket, cue(), stream));
        port.release(&queued);
        assert_eq!(render(31, true).0, 31);
        port.release(&playing);
        let (n, l) = render(61, true);
        assert_eq!((n, l[0], l[60]), (61, 1., 0.84375));
        assert!(port.collect().is_none());
        port.release(&playing); // no extension or restart
        port.release(&queued);
        if interrupt {
            assert_eq!(render(257, false).0, 0);
        } else {
            let (n, l) = render(257, true);
            assert_eq!((n, l[59], l[119], l[179]), (180, 0.5, 0.15625, 0.));
        }
        assert!(port.collect().is_some());
        assert_eq!(render(257, true).0, 0);
    }
}

#[test]
fn selected_mix_cue_rejects_late_workers_and_never_overwrites_transport() {
    assert!(alloc_guard::is_installed());
    let stream = Stream {
        revision: 7,
        plan: 11,
        device: 13,
        rate: 48_000,
    };
    let cue = || Cue {
        progress: None,
        revision: 7,
        plan: 11,
        rate: 48_000,
        samples: [vec![0.25; 9], vec![-0.5; 9]],
    };
    let (mut port, mut output) = pair();
    let untouched = |out: &mut Output, now, parked| {
        let mut l = [0.75; 4];
        let mut r = [-0.25; 4];
        assert_eq!(
            alloc_guard::assert_no_alloc(|| out.render(now, parked, &mut l, &mut r)),
            0
        );
        assert_eq!((l, r), ([0.75; 4], [-0.25; 4]));
    };
    let late = port.request(stream);
    untouched(&mut output, stream, false);
    assert!(!port.publish(late, cue(), stream));
    let mut malformed = cue();
    malformed.samples[1].pop();
    let ticket = port.request(stream);
    assert!(!port.publish(ticket, malformed, stream));
    let ticket = port.request(stream);
    assert!(port.publish(ticket, cue(), stream));
    // A second request supersedes the queued cue before the first callback.
    let replacement = port.request(stream);
    untouched(&mut output, stream, true);
    assert!(port.collect().is_some());
    assert!(port.publish(replacement, cue(), stream));
    let mut left = [0.; 16];
    let mut right = [-1.; 16];
    assert_eq!(
        alloc_guard::assert_no_alloc(|| output.render(stream, true, &mut left, &mut right)),
        9
    );
    assert_eq!(left[..9], [0.25; 9]);
    assert_eq!(right[..9], [-0.5; 9]);
    assert_eq!(right[9..], [0.; 7]);
    assert!(port.collect().is_some());
    for now in [
        Stream {
            revision: 8,
            ..stream
        },
        Stream { plan: 12, ..stream },
        Stream {
            rate: 44_100,
            ..stream
        },
        Stream {
            device: 14,
            ..stream
        },
    ] {
        let ticket = port.request(stream);
        assert!(!port.publish(ticket, cue(), now));
        let ticket = port.request(stream);
        assert!(port.publish(ticket, cue(), stream));
        untouched(&mut output, now, true);
        untouched(&mut output, stream, true);
        assert!(port.collect().is_some());
    }
    for cancel in [true, false] {
        let ticket = port.request(stream);
        assert!(port.publish(ticket, cue(), stream));
        let mut l = [0.; 4];
        let mut r = [0.; 4];
        assert_eq!(
            alloc_guard::assert_no_alloc(|| output.render(stream, true, &mut l, &mut r)),
            4
        );
        assert_eq!((l, r), ([0.25; 4], [-0.5; 4]));
        if cancel {
            port.cancel();
        }
        untouched(&mut output, stream, cancel);
        let queued = port.request(stream);
        assert!(!port.publish(queued, cue(), stream));
        untouched(&mut output, stream, true);
        assert!(port.collect().is_some());
        assert!(port.collect().is_none());
    }
}
