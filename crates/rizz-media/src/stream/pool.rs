use super::{Error, MAX_PAGES, PAGE_FRAMES, Source, wav};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PageKey {
    pub hash: blake3::Hash,
    pub rate: u32,
    pub page: usize,
    /// Local to this pool. Compare before handing off a prepared window.
    pub generation: u64,
}

/// Pins one immutable page. Retire on a control thread, never in a callback.
#[derive(Clone)]
pub struct Lease {
    key: PageKey,
    pcm: Arc<wav::Planes>,
    frames: usize,
    channels: usize,
}

impl Lease {
    pub fn key(&self) -> PageKey {
        self.key
    }
    pub fn frames(&self) -> usize {
        self.frames
    }
    pub fn channels(&self) -> usize {
        self.channels
    }
    pub fn first_frame(&self) -> u64 {
        self.key.page as u64 * PAGE_FRAMES as u64
    }

    /// Native channel, clipped to the valid part of the final page.
    pub fn channel(&self, channel: usize) -> &[f32] {
        if channel >= self.channels {
            return &[];
        }
        self.pcm
            .get(channel)
            .and_then(|p| p.get(..self.frames))
            .unwrap_or_default()
    }

    /// Stereo playback mapping, duplicating mono without copying.
    pub fn stereo(&self) -> (&[f32], &[f32]) {
        (
            self.channel(0),
            self.channel(usize::from(self.channels == 2)),
        )
    }
}

pub enum Request {
    Ready(Lease),
    Queued(PageKey),
    /// Already queued. All joined bindings share one completion; a change to
    /// any binding fails that completion. Unaffected bindings may retry.
    Pending(PageKey),
}

pub struct Completion {
    pub key: PageKey,
    pub result: Result<Lease, Error>,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Stats {
    pub pcm_bytes: usize,
    pub pinned_pages: usize,
    pub leases: usize,
    pub outstanding: usize,
    pub high_water: usize,
    pub evictions: u64,
    pub pressure: u64,
    pub cancelled: u64,
    pub failures: u64,
}

// Exactly one owning reference per slot, either here or in transit. Only
// published pages can have additional references (leases).
enum Slot {
    Free(Arc<wav::Planes>),
    Reading(PageKey, Bindings),
    Ready(Lease),
}

// A content key may be shared by independent files. Keep the binding list
// on the control side so even callers joining after disk I/O are validated.
struct Bindings([Option<Source>; 8]);

impl Bindings {
    fn new(source: &Source) -> Self {
        let mut bindings = Self([const { None }; 8]);
        bindings.0[0] = Some(source.clone());
        bindings
    }

    fn join(&mut self, source: &Source) -> bool {
        for entry in &mut self.0 {
            match entry {
                Some(existing) if existing.same_binding(source) => return true,
                None => {
                    *entry = Some(source.clone());
                    return true;
                }
                _ => (),
            }
        }
        false
    }

    fn validate(&self) -> Result<(), Error> {
        self.0.iter().flatten().try_for_each(Source::validate)
    }
}

struct Job {
    slot: usize,
    source: Source,
    lease: Lease,
}

type Return = (Job, Result<usize, Error>);

/// Shared control-side cache. All methods may use OS services.
pub struct PagePool {
    slots: Vec<Slot>,
    lru: Vec<usize>,
    requests: SyncSender<Job>,
    completions: Receiver<Return>,
    depth: usize,
    generation: Arc<AtomicU64>,
    stats: Stats,
}

/// Single-consumer disk worker, with one bounded byte buffer.
pub struct Reader {
    requests: Receiver<Job>,
    completions: SyncSender<Return>,
    generation: Arc<AtomicU64>,
    scratch: Vec<u8>,
}

impl Reader {
    /// Serve queued requests until the pool is dropped.
    pub fn run(mut self) {
        while let Ok(job) = self.requests.recv() {
            if self.process(job).is_err() {
                break;
            }
        }
    }

    /// Offline pump: process at most one job, returning false if idle.
    pub fn step(&mut self) -> Result<bool, Error> {
        match self.requests.try_recv() {
            Ok(job) => self.process(job).map(|()| true),
            Err(TryRecvError::Empty) => Ok(false),
            Err(TryRecvError::Disconnected) => Err(Error::Disconnected),
        }
    }

    fn process(&mut self, mut job: Job) -> Result<(), Error> {
        let key = job.lease.key;
        let result = if key.generation != self.generation.load(Ordering::Relaxed) {
            Err(Error::Cancelled)
        } else if let Some(dst) = Arc::get_mut(&mut job.lease.pcm) {
            job.source.read(key.page, &mut self.scratch, dst)
        } else {
            Err(Error::Busy)
        };
        // No more than depth jobs total including unread completions.
        self.completions
            .try_send((job, result))
            .map_err(|_| Error::Disconnected)
    }
}

impl PagePool {
    /// Both queues have `depth` slots. The same limit applies to the sum of
    /// waiting, reading and returned-but-not-collected jobs.
    pub fn new(pages: usize, depth: usize) -> Result<(Self, Reader), Error> {
        if depth == 0 || depth > pages || pages > MAX_PAGES {
            return Err(Error::Capacity);
        }
        let (tx, requests) = sync_channel(depth);
        let (completions, rx) = sync_channel(depth);
        let generation = Arc::new(AtomicU64::new(0));
        let pool = Self {
            slots: (0..pages)
                .map(|_| Slot::Free(Arc::new(wav::planes())))
                .collect(),
            lru: (0..pages).collect(),
            requests: tx,
            completions: rx,
            depth,
            generation: generation.clone(),
            stats: Stats {
                pcm_bytes: pages * PAGE_FRAMES * 2 * size_of::<f32>(),
                ..Stats::default()
            },
        };
        Ok((
            pool,
            Reader {
                requests,
                completions,
                generation,
                scratch: vec![0; wav::SCRATCH],
            },
        ))
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    /// Immediately hide old keys. Late jobs return their slots via `poll`.
    /// Only the pool advances this counter. The reader's relaxed check is a
    /// work-saving hint, not the publication fence (the queues transfer data).
    pub fn invalidate(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub fn stats(&self) -> Stats {
        let mut stats = self.stats;
        for slot in &self.slots {
            if let Slot::Ready(lease) = slot {
                let count = Arc::strong_count(&lease.pcm) - 1;
                stats.leases += count;
                stats.pinned_pages += usize::from(count > 0);
            }
        }
        stats
    }

    fn touch(&mut self, slot: usize) {
        self.lru.retain(|&i| i != slot);
        self.lru.push(slot);
    }

    /// Resolve a native frame. There is no blocking queue send, but this
    /// checks source metadata (including on cache hits); run on a worker.
    /// Up to eight distinct scans may join one pending key. Further scans
    /// get `Full` and must retry after publication. Clones share a binding.
    pub fn request(&mut self, source: &Source, frame: i64) -> Result<Request, Error> {
        if frame < 0 || frame as u64 >= source.frames() {
            return Err(Error::Range);
        }
        source.validate()?;
        let key = PageKey {
            hash: source.hash(),
            rate: source.rate(),
            page: frame as usize / PAGE_FRAMES,
            generation: self.generation(),
        };
        for (i, slot) in self.slots.iter_mut().enumerate() {
            match slot {
                Slot::Ready(lease) if lease.key == key => {
                    let hit = lease.clone();
                    self.touch(i);
                    return Ok(Request::Ready(hit));
                }
                Slot::Reading(k, bindings) if *k == key => {
                    if bindings.join(source) {
                        return Ok(Request::Pending(key));
                    }
                    self.stats.pressure += 1;
                    return Err(Error::Full);
                }
                _ => (),
            }
        }
        if self.stats.outstanding >= self.depth {
            self.stats.pressure += 1;
            return Err(Error::Full);
        }
        let free = self
            .slots
            .iter()
            .position(|slot| matches!(slot, Slot::Free(_)));
        let victim = || {
            self.lru.iter().copied().find(|&i| {
                matches!(&self.slots[i], Slot::Ready(page) if Arc::strong_count(&page.pcm) == 1)
            })
        };
        let Some(slot) = free.or_else(victim) else {
            self.stats.pressure += 1;
            return Err(Error::Busy);
        };
        let reading = Slot::Reading(key, Bindings::new(source));
        let pcm = match std::mem::replace(&mut self.slots[slot], reading) {
            Slot::Free(pcm) => pcm,
            Slot::Ready(old) => {
                self.stats.evictions += 1;
                old.pcm
            }
            Slot::Reading(..) => unreachable!("selected only free or unpinned slots"),
        };
        let lease = Lease {
            key,
            pcm,
            frames: 0,
            channels: source.channels(),
        };
        let job = Job {
            slot,
            source: source.clone(),
            lease,
        };
        if let Err(err) = self.requests.try_send(job) {
            let (job, reason) = match err {
                TrySendError::Full(job) => (job, Error::Full),
                TrySendError::Disconnected(job) => (job, Error::Disconnected),
            };
            self.slots[slot] = Slot::Free(job.lease.pcm);
            return Err(reason);
        }
        self.stats.outstanding += 1;
        self.stats.high_water = self.stats.high_water.max(self.stats.outstanding);
        Ok(Request::Queued(key))
    }

    /// Predict the current page, loop head (if any), then the following page.
    /// Keep hits pinned while selecting victims. On pressure some earlier jobs
    /// may already be queued; drain completions, then retry the same window.
    pub fn prefetch(
        &mut self,
        source: &Source,
        frame: i64,
        loop_head: Option<i64>,
    ) -> Result<usize, Error> {
        if loop_head.is_some_and(|f| f < 0 || f as u64 >= source.frames()) {
            return Err(Error::Range);
        }
        let mut hits = [None, None, None];
        let mut queued = 0;
        let next = (frame / PAGE_FRAMES as i64 + 1)
            .checked_mul(PAGE_FRAMES as i64)
            .filter(|&f| f < source.frames() as i64);
        for (hit, f) in hits
            .iter_mut()
            .zip([Some(frame), loop_head, next].into_iter().flatten())
        {
            match self.request(source, f)? {
                Request::Ready(lease) => *hit = Some(lease),
                Request::Queued(_) => queued += 1,
                Request::Pending(_) => (),
            }
        }
        Ok(queued)
    }

    /// Consume one completion. Never publish an invalidated generation,
    /// a failed read or a page from a replaced path.
    pub fn poll(&mut self) -> Result<Option<Completion>, Error> {
        let (mut job, result) = match self.completions.try_recv() {
            Ok(pair) => pair,
            Err(TryRecvError::Empty) => return Ok(None),
            Err(TryRecvError::Disconnected) => return Err(Error::Disconnected),
        };
        self.stats.outstanding -= 1;
        let key = job.lease.key;
        let result = if key.generation != self.generation() {
            Err(Error::Cancelled)
        } else {
            result.and_then(|frames| {
                let Slot::Reading(_, bindings) = &self.slots[job.slot] else {
                    return Err(Error::Disconnected);
                };
                bindings.validate()?;
                Ok(frames)
            })
        };
        let result = match result {
            Ok(frames) => {
                job.lease.frames = frames;
                self.slots[job.slot] = Slot::Ready(job.lease.clone());
                self.touch(job.slot);
                Ok(job.lease)
            }
            Err(err) => {
                if matches!(err, Error::Cancelled) {
                    self.stats.cancelled += 1;
                } else {
                    self.stats.failures += 1;
                }
                self.slots[job.slot] = Slot::Free(job.lease.pcm);
                Err(err)
            }
        };
        Ok(Some(Completion { key, result }))
    }
}
