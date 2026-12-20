//! Single-owner worker trial. A drag is an absolute edit against the last
//! published revision. The pending slot owns no source, conversion or print.
//! No part of this protocol runs in the audio callback.
use super::*;
use std::sync::{
    Weak,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy)]
enum Edit {
    Pitch(i16),
    Drag {
        index: usize,
        from: Anchor,
        to: Anchor,
    },
}

// Identity rather than a hash of the markers: Undo and a device round trip
// can restore identical values without restoring authority to publish.
#[derive(Clone)]
struct Cursor(Arc<()>);

struct Mailbox<'a> {
    current: Revision<'a>,
    cursor: Cursor,
    pending: Option<Edit>,
    active: Weak<AtomicBool>,
    limit: usize,
}

struct Work<'a> {
    base: Revision<'a>,
    edit: Edit,
    limit: usize,
    // Last to drop, including on abandonment. No second PCM candidate
    // while a completed but undelivered print is still alive.
    cancelled: Arc<AtomicBool>,
}

struct Ready<'a> {
    result: Result<Revision<'a>, &'static str>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Mailbox<'_> {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl<'a> Mailbox<'a> {
    fn new(phrase: Phrase<'a>, limit: usize) -> Self {
        Self {
            current: Revision::new(phrase),
            cursor: Cursor(Arc::new(())),
            pending: None,
            active: Weak::new(),
            limit,
        }
    }

    fn cancel(&mut self) {
        self.pending = None;
        if let Some(active) = self.active.upgrade() {
            active.store(true, Ordering::Release);
        }
    }

    // Rebind only to a fresh layout. An old conversion would have a
    // different device clock and would escape the outstanding job's budget.
    fn rebind(&mut self, phrase: Phrase<'a>, rate: u32) -> Result<(), &'static str> {
        if phrase.source.sample_rate() != rate || phrase.pitched.is_some() {
            return Err("Prepare a fresh phrase at the device rate");
        }
        self.cancel();
        self.current = Revision::new(phrase);
        self.cursor = Cursor(Arc::new(()));
        Ok(())
    }

    fn request(&mut self, cursor: &Cursor, edit: Edit) -> bool {
        if !Arc::ptr_eq(&cursor.0, &self.cursor.0) {
            return false;
        }
        self.cancel();
        self.pending = Some(edit);
        true
    }

    fn take(&mut self) -> Option<Work<'a>> {
        if self.active.upgrade().is_some() {
            return None;
        }
        let edit = self.pending.take()?;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.active = Arc::downgrade(&cancelled);
        Some(Work {
            base: self.current.clone(),
            edit,
            limit: self.limit,
            cancelled,
        })
    }

    fn publish(&mut self, ready: Ready<'a>) -> Result<(), &'static str> {
        if !self.active.ptr_eq(&Arc::downgrade(&ready.cancelled))
            || ready.cancelled.load(Ordering::Acquire)
        {
            return Err(CANCELLED);
        }
        self.current = ready.result?;
        self.cursor = Cursor(Arc::new(()));
        Ok(())
    }
}

impl<'a> Work<'a> {
    fn run(self, mut observe: impl FnMut(Stage)) -> Ready<'a> {
        let Self {
            base,
            edit,
            limit,
            cancelled,
        } = self;
        let mut proceed = |stage| {
            observe(stage);
            !cancelled.load(Ordering::Acquire)
        };
        let result = if cancelled.load(Ordering::Acquire) {
            Err(CANCELLED)
        } else {
            match edit {
                Edit::Pitch(cents) => base.repitch_while(cents, limit, &mut proceed),
                Edit::Drag { index, from, to } => base
                    .move_anchor(index, from, to)
                    .and_then(|candidate| candidate.finish_while(&base, limit, &mut proceed)),
            }
        };
        Ready { result, cancelled }
    }
}

const FROM: Anchor = Anchor {
    file: 4096,
    out: 3072,
};

fn layout(input: &DecodedBuffer) -> Phrase<'_> {
    Phrase::prepare(input, 0..8192, 6144, false, Mode::Beats, &[FROM]).unwrap()
}

fn drag(out: usize) -> Edit {
    Edit::Drag {
        index: 0,
        from: FROM,
        to: Anchor { file: 4100, out },
    }
}

#[test]
fn beatcut_mailbox_coalesces_during_sinc_and_keeps_credit_through_delivery() {
    let samples = (0..8192)
        .map(|i| (i * 31 % 127) as f32 / 128. - 0.5)
        .collect();
    let input = DecodedBuffer::new(vec![samples], 48_000).unwrap();
    let mut owner = Mailbox::new(layout(&input), 256_000);
    let before = owner.cursor.clone();
    assert!(owner.request(&before, Edit::Pitch(-1200)));
    let job = owner.take().unwrap();
    let cancelled = std::thread::scope(|scope| {
        let (started, wait) = std::sync::mpsc::sync_channel(0);
        let (resume, paused) = std::sync::mpsc::sync_channel(0);
        let worker = scope.spawn(move || {
            let mut seen = false;
            job.run(|stage| {
                assert!(!seen, "obsolete worker advanced after its next checkpoint");
                if stage == Stage::Convert {
                    seen = true;
                    started.send(()).unwrap();
                    paused.recv().unwrap();
                }
            })
        });
        wait.recv().unwrap();
        for end in 1000..=3600 {
            assert!(owner.request(&before, drag(end)));
            assert!(owner.take().is_none());
        }
        resume.send(()).unwrap();
        worker.join().unwrap()
    });
    assert!(matches!(&cancelled.result, Err(CANCELLED)));
    assert!(owner.take().is_none());
    assert_eq!(owner.publish(cancelled), Err(CANCELLED));
    let done = owner
        .take()
        .unwrap()
        .run(|stage| assert_ne!(stage, Stage::Convert));
    assert!(owner.request(&before, drag(3700)));
    assert!(owner.take().is_none());
    assert_eq!(owner.publish(done), Err(CANCELLED));
    let latest = owner.take().unwrap().run(|_| {});
    owner.publish(latest).unwrap();
    assert!(!owner.request(&before, Edit::Pitch(0)));
    assert!(owner.take().is_none());
    let cold = Phrase::prepare(
        &input,
        0..8192,
        6144,
        false,
        Mode::Beats,
        &[Anchor {
            file: 4100,
            out: 3700,
        }],
    )
    .unwrap();
    for i in 0..2 {
        assert_eq!(
            &**owner.current.prints[i].as_ref().unwrap(),
            cold.render(i).unwrap().as_slice()
        );
    }
}

#[test]
fn beatcut_mailbox_rejects_device_round_trip_foreign_and_abandoned_jobs() {
    let a = DecodedBuffer::new(vec![vec![0.25; 8192]], 48_000).unwrap();
    let b = DecodedBuffer::new(vec![vec![-0.5; 8192]], 44_100).unwrap();
    let mut owner = Mailbox::new(layout(&a), 256_000);
    let first = owner.cursor.clone();
    assert!(owner.request(&first, drag(2999)));
    let old = owner.take().unwrap().run(|_| {});
    assert!(owner.rebind(layout(&a), 44_100).is_err());
    owner.rebind(layout(&b), 44_100).unwrap();
    let second = owner.cursor.clone();
    assert!(owner.request(&second, drag(3050)));
    owner.rebind(layout(&a), 48_000).unwrap();
    assert!(!owner.request(&first, drag(2900)));
    assert!(!owner.request(&second, drag(2900)));
    assert_eq!(owner.publish(old), Err(CANCELLED));
    assert!(owner.take().is_none());
    let now = owner.cursor.clone();
    assert!(owner.request(&now, drag(3300)));
    let abandoned = owner.take().unwrap();
    assert!(owner.request(&now, drag(3100)));
    drop(abandoned);
    let latest = owner.take().unwrap().run(|_| {});
    let mut other = Mailbox::new(layout(&a), 256_000);
    assert!(other.request(&other.cursor.clone(), drag(3500)));
    let foreign = other.take().unwrap().run(|_| {});
    assert_eq!(owner.publish(foreign), Err(CANCELLED));
    owner.publish(latest).unwrap();
    let print = Arc::downgrade(owner.current.prints[0].as_ref().unwrap());
    let cursor = owner.cursor.clone();
    assert!(owner.request(&cursor, drag(3200)));
    let stale = owner
        .take()
        .unwrap()
        .run(|_| panic!("stale marker rendered"));
    assert_eq!(owner.publish(stale), Err("Anchor moved"));
    assert_eq!(print.strong_count(), 1);
    assert!(owner.request(&cursor, Edit::Pitch(700)));
    let orphan = owner.take().unwrap();
    drop(owner);
    assert!(matches!(
        orphan.run(|_| panic!("orphan rendered")).result,
        Err(CANCELLED)
    ));
    assert_eq!(print.strong_count(), 0);
}
