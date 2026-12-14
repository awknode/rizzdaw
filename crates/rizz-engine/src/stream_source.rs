//! CR-008: one M1 pool per prepared plan. The worker hands off immutable
//! windows via SPSC; processing never calls the reader or releases a lease.
use crate::{RenderPlan, plan::ClipSource};
use rizz_core::MediaId;
use rizz_media::stream::{Error, Lease, PAGE_FRAMES, PagePool, Reader, Request, Source, Stats};
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
};

/// Cumulative per-plan telemetry. Frames count source contributions, including
/// simultaneous clips; recoveries count the first complete nonempty read block.
#[derive(Clone, Copy, Debug, Default)]
pub struct StreamStats {
    pub missing_frames: u64,
    pub queue_pressure: u64,
    pub recoveries: u64,
    /// Sticky diagnostic, not a mute: verified pages remain playable.
    pub failed: bool,
}

#[derive(Default)]
pub(crate) struct Counters {
    missing: AtomicU64,
    pressure: AtomicU64,
    recoveries: AtomicU64,
    failed: AtomicBool,
}

impl Counters {
    // A caller submitted a paged plan without preparing it. Keep the same
    // zero-source layering semantics, but surface the configuration failure.
    pub(crate) fn unprepared(&self, frames: usize) {
        self.failed.store(true, Relaxed);
        self.missing.fetch_add(frames as u64, Relaxed);
    }

    pub(crate) fn snapshot(&self) -> StreamStats {
        StreamStats {
            missing_frames: self.missing.load(Relaxed),
            queue_pressure: self.pressure.load(Relaxed),
            recoveries: self.recoveries.load(Relaxed),
            failed: self.failed.load(Relaxed),
        }
    }
}

struct Span {
    start: i64,
    end: i64,
    offset: usize,
    id: MediaId,
    source: Source,
}

#[derive(Clone, Copy)]
struct Demand {
    epoch: u64,
    pos: i64,
    range: Option<(i64, i64)>,
}

impl Demand {
    /// Visit the next block across all spans, then the nearer and farther
    /// parts of lookahead. Elapsed time carries across the loop wrap.
    fn segments(
        self,
        frames: usize,
        required: usize,
    ) -> impl Iterator<Item = (std::ops::Range<i64>, bool)> {
        // At most two distinct ranges, even for hundreds of short wraps.
        let end = self.pos.saturating_add(frames as i64);
        let mut ranges = [self.pos..end, 0..0];
        if let Some((a, b)) = self
            .range
            .filter(|&(a, b)| a >= 0 && a < b && self.pos < b && b <= end)
        {
            ranges[0].end = b;
            ranges[1] = a..b.min(a.saturating_add(frames as i64 - (b - self.pos)));
        }
        let mut elapsed = 0;
        ranges
            .into_iter()
            .flat_map(move |range| {
                let boundary = |horizon: usize| {
                    range.end.min(
                        range
                            .start
                            .saturating_add(horizon.saturating_sub(elapsed) as i64),
                    )
                };
                let block = boundary(required);
                let near = boundary(required.max(PAGE_FRAMES));
                elapsed += (range.end - range.start) as usize;
                [
                    (range.start..block, false),
                    (block..near, true),
                    (near..range.end, true),
                ]
            })
            .filter(|(range, _)| !range.is_empty())
    }
}

#[derive(Default)]
struct Window {
    epoch: u64,
    pages: Vec<((MediaId, usize), Lease)>,
}

pub(crate) struct StreamRt {
    active: Window,
    ready: Consumer<Window>,
    retire: Producer<Window>,
    held: Option<Window>,
    demands: Producer<Demand>,
    counters: Arc<Counters>,
    epoch: u64,
    seek: Option<u64>,
    online: bool,
    offline: bool,
    missing: u64,
    touched: bool,
    starved: bool,
}

impl StreamRt {
    fn send_back(&mut self, window: Window) {
        if let Err(PushError::Full(window)) = self.retire.push(window) {
            self.held = Some(window);
            self.counters.pressure.fetch_add(1, Relaxed);
        }
    }

    fn observe_seek(&mut self, seek: u64) {
        if !self.offline && self.seek.replace(seek).is_some_and(|s| s != seek) {
            self.epoch = self.epoch.wrapping_add(1);
        }
    }

    pub(crate) fn begin(&mut self, seek: u64) {
        self.observe_seek(seek);
        if let Some(old) = self.held.take() {
            self.send_back(old);
        }
        if self.held.is_none()
            && let Ok(mut window) = self.ready.pop()
        {
            if self.offline || window.epoch == self.epoch {
                std::mem::swap(&mut self.active, &mut window);
            }
            // Even an empty previous window goes back to the worker. The
            // offline consumer also returns the consumed one after processing.
            self.send_back(window);
        }
        if self.ready.is_abandoned() {
            self.counters.failed.store(true, Relaxed);
        }
        self.online = self.offline || self.active.epoch == self.epoch;
        self.touched = false;
        self.missing = 0;
    }

    pub(crate) fn page(&mut self, id: MediaId, page: usize, frames: usize) -> Option<&Lease> {
        self.touched = true;
        if self.online
            && let Ok(i) = self.active.pages.binary_search_by_key(&(id, page), |e| e.0)
        {
            return Some(&self.active.pages[i].1);
        }
        self.missing = self.missing.saturating_add(frames as u64);
        None
    }

    pub(crate) fn finish(&mut self, seek: u64, pos: i64, range: Option<(i64, i64)>) {
        // A Stop fade can finish during rendering. Tag the return position
        // with its new epoch now, before the worker primes the next Play.
        self.observe_seek(seek);
        if self.missing > 0 {
            self.counters.missing.fetch_add(self.missing, Relaxed);
            self.starved = true;
        } else if self.touched && self.starved {
            self.counters.recoveries.fetch_add(1, Relaxed);
            self.starved = false;
        }
        if self.offline {
            if self.held.is_none() {
                let old = std::mem::take(&mut self.active);
                self.send_back(old);
            }
        } else if self
            .demands
            .push(Demand {
                epoch: self.epoch,
                pos,
                range,
            })
            .is_err()
        {
            self.counters.pressure.fetch_add(1, Relaxed);
        }
    }
}

enum Delivery {
    LivePrime,
    LiveUpdate,
    Offline(usize),
}

/// Worker half of one plan. Prepare off-thread before submission. Move this
/// value to a non-RT thread and call `step` regularly until retirement.
pub struct StreamWorker {
    pool: PagePool,
    reader: Reader,
    limit: usize,
    max_block: usize,
    spans: Vec<Span>,
    ready: Producer<Window>,
    retired: Consumer<Window>,
    demands: Consumer<Demand>,
    counters: Arc<Counters>,
    epoch: u64,
    pending: bool,
}

impl StreamWorker {
    /// Prime the next plan block at `start` (engine samples), prefetching up
    /// to two pages of timeline as space permits. Use 2..=256 pages. Half
    /// are reserved for the next window during playback.
    pub fn prepare(plan: &mut RenderPlan, pages: usize, start: i64) -> Result<Self, Error> {
        let mut worker = Self::attach(plan, pages, false)?;
        let (range, enabled) = plan.loop_samples();
        let demand = Demand {
            epoch: 0,
            pos: start.max(0),
            range: range.filter(|_| enabled),
        };
        if let Err(e) = worker.publish(demand, Delivery::LivePrime) {
            *plan.stream_slot() = None;
            return Err(e);
        }
        Ok(worker)
    }

    pub(crate) fn attach(
        plan: &mut RenderPlan,
        pages: usize,
        offline: bool,
    ) -> Result<Self, Error> {
        if plan.stream_slot().is_some() || (!offline && pages < 2) {
            return Err(Error::Invalid(
                "already prepared or live budget below two pages",
            ));
        }
        let counters = plan
            .stream
            .clone()
            .ok_or(Error::Invalid("no paged media"))?;
        let (pool, reader) = PagePool::new(pages, 1)?;
        let spans = plan
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .filter_map(|c| {
                let ClipSource::Paged(id, source) = &c.source else {
                    return None;
                };
                Some(Span {
                    start: c.start,
                    end: c.start + c.len,
                    offset: c.src,
                    id: *id,
                    source: source.clone(),
                })
            })
            .collect();
        let (ready, rx) = RingBuffer::new(1);
        let (tx, retired) = RingBuffer::new(if offline { 2 } else { 1 });
        let (request, demands) = RingBuffer::new(8);
        *plan.stream_slot() = Some(Box::new(StreamRt {
            active: Window::default(),
            ready: rx,
            retire: tx,
            held: None,
            demands: request,
            counters: counters.clone(),
            epoch: 0,
            seek: None,
            online: false,
            offline,
            missing: 0,
            touched: false,
            starved: false,
        }));
        Ok(Self {
            pool,
            reader,
            limit: if offline { pages } else { pages / 2 },
            max_block: plan.config.max_block,
            spans,
            ready,
            retired,
            demands,
            counters,
            epoch: 0,
            pending: false,
        })
    }

    /// Bounded PCM, lease and eviction diagnostics. Worker thread only.
    pub fn pool_stats(&self) -> Stats {
        self.pool.stats()
    }

    fn reclaim(&mut self) -> bool {
        if self.pending && self.retired.pop().is_ok() {
            self.pending = false;
        }
        !self.pending
    }

    /// Pump once. `Ok(false)` means the plan was dropped. Sleep between
    /// calls. A page error is reported after publishing the available pages.
    /// Keep pumping for healthy tracks and recovery. A disconnected reader
    /// requires a new plan; changed sources need fresh verification.
    pub fn step(&mut self) -> Result<bool, Error> {
        if self.ready.is_abandoned() {
            return Ok(false);
        }
        if !self.reclaim() {
            return Ok(true);
        }
        let mut latest = None;
        for _ in 0..self.demands.slots() {
            latest = self.demands.pop().ok();
        }
        if let Some(demand) = latest
            && let Err(e) = self.publish(demand, Delivery::LiveUpdate)
        {
            self.counters.failed.store(true, Relaxed);
            return Err(e);
        }
        Ok(true)
    }

    pub(crate) fn offline(
        &mut self,
        pos: i64,
        range: Option<(i64, i64)>,
        frames: usize,
        seek: bool,
    ) -> Result<(), Error> {
        if self.pending && self.retired.pop().is_err() {
            return Err(Error::Busy);
        }
        if !self.reclaim() {
            return Err(Error::Busy);
        }
        self.publish(
            Demand {
                epoch: self.epoch.wrapping_add(u64::from(seek)),
                pos,
                range,
            },
            Delivery::Offline(frames),
        )
    }

    fn publish(&mut self, d: Demand, delivery: Delivery) -> Result<(), Error> {
        if self.epoch != d.epoch {
            self.pool.invalidate();
            self.epoch = d.epoch;
        }
        let mut pages = Vec::new();
        let mut first_error = None;
        // Two pages are a prefetch target, never a ceiling on the next block.
        let (required, frames) = match delivery {
            Delivery::LivePrime | Delivery::LiveUpdate => {
                (self.max_block, self.max_block.max(2 * PAGE_FRAMES))
            }
            Delivery::Offline(frames) => (frames, frames),
        };
        'window: for (range, speculative) in d.segments(frames, required) {
            for span in &self.spans {
                let a = range.start.max(span.start);
                let b = range.end.min(span.end);
                if a >= b {
                    continue;
                }
                let first = (span.offset + (a - span.start) as usize) / PAGE_FRAMES;
                let last = (span.offset + (b - 1 - span.start) as usize) / PAGE_FRAMES;
                for page in first..=last {
                    let key = (span.id, page);
                    let Err(i) =
                        pages.binary_search_by_key(&key, |e: &((MediaId, usize), Lease)| e.0)
                    else {
                        continue;
                    };
                    if pages.len() >= self.limit {
                        if speculative {
                            break 'window;
                        }
                        if matches!(delivery, Delivery::LiveUpdate) {
                            first_error.get_or_insert(Error::Busy);
                            break 'window;
                        }
                        return Err(Error::Busy);
                    }
                    let frame = (page * PAGE_FRAMES) as i64;
                    match load_page(&mut self.pool, &mut self.reader, &span.source, frame) {
                        Ok(lease) => pages.insert(i, (key, lease)),
                        Err(e) if matches!(delivery, Delivery::LiveUpdate) => {
                            first_error.get_or_insert(e);
                        }
                        Err(e) => return Err(e),
                    }
                }
            }
        }
        self.ready
            .push(Window {
                epoch: self.epoch,
                pages,
            })
            .map_err(|_| Error::Full)?;
        self.pending = true;
        first_error.map_or(Ok(()), Err)
    }
}

fn load_page(
    pool: &mut PagePool,
    reader: &mut Reader,
    source: &Source,
    frame: i64,
) -> Result<Lease, Error> {
    match pool.request(source, frame)? {
        Request::Ready(lease) => Ok(lease),
        Request::Queued(_) => {
            reader.step()?;
            pool.poll()?.ok_or(Error::Disconnected)?.result
        }
        Request::Pending(_) => Err(Error::Busy),
    }
}
