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

    pub(crate) fn begin(&mut self, seek: u64) {
        if !self.offline && self.seek.replace(seek).is_some_and(|s| s != seek) {
            self.epoch = self.epoch.wrapping_add(1);
        }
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
        self.online = (self.offline || self.active.epoch == self.epoch)
            && !self.counters.failed.load(Relaxed);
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

    pub(crate) fn finish(&mut self, pos: i64, range: Option<(i64, i64)>) {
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

/// Worker half of one plan. Prepare off-thread before submission. Move this
/// value to a non-RT thread and call `step` regularly until retirement.
pub struct StreamWorker {
    pool: PagePool,
    reader: Reader,
    limit: usize,
    spans: Vec<Span>,
    ready: Producer<Window>,
    retired: Consumer<Window>,
    demands: Consumer<Demand>,
    counters: Arc<Counters>,
    epoch: u64,
    pending: bool,
}

impl StreamWorker {
    /// Prime two pages of timeline starting at `start` (engine samples). Use
    /// 2..=256 pages. Half are reserved for the next window during playback.
    pub fn prepare(plan: &mut RenderPlan, pages: usize, start: i64) -> Result<Self, Error> {
        let mut worker = Self::attach(plan, pages, false)?;
        let (range, enabled) = plan.loop_samples();
        let demand = Demand {
            epoch: 0,
            pos: start.max(0),
            range: range.filter(|_| enabled),
        };
        if let Err(e) = worker.publish(demand, 2 * PAGE_FRAMES) {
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
    /// calls. On error report the failure and retire/rebuild the plan.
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
            && let Err(e) = self.publish(demand, 2 * PAGE_FRAMES)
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
            frames,
        )
    }

    fn publish(&mut self, d: Demand, frames: usize) -> Result<(), Error> {
        if self.epoch != d.epoch {
            self.pool.invalidate();
            self.epoch = d.epoch;
        }
        // At most two distinct ranges, even for hundreds of short wraps.
        let end = d.pos.saturating_add(frames as i64);
        let mut ranges = [d.pos..end, 0..0];
        if let Some((a, b)) = d
            .range
            .filter(|&(a, b)| a >= 0 && a < b && d.pos < b && b <= end)
        {
            ranges[0].end = b;
            ranges[1] = a..b.min(a.saturating_add(frames as i64 - (b - d.pos)));
        }
        let mut pages = Vec::new();
        for span in &self.spans {
            for range in &ranges {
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
                        return Err(Error::Busy);
                    }
                    let frame = (page * PAGE_FRAMES) as i64;
                    let lease = match self.pool.request(&span.source, frame)? {
                        Request::Ready(l) => l,
                        Request::Queued(_) => {
                            self.reader.step()?;
                            self.pool.poll()?.ok_or(Error::Disconnected)?.result?
                        }
                        Request::Pending(_) => return Err(Error::Busy),
                    };
                    pages.insert(i, (key, lease));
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
        Ok(())
    }
}
