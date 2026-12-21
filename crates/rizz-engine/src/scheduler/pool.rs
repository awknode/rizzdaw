//! Blocking **offline test** executor. One credit per lane, no overlapping
//! blocks. Ownership, not a shared ready flag, authorizes processing.

use super::{fixture, slots::Slot};
use crate::{
    DspProcessorFactory, EngineConfig, MediaProvider, NoPlugins, RenderPlan, alloc_guard, compile,
    plan::RtState, render,
};
use rizz_core::{Document, Samples, engine_api::MeterFrame, time::TimeMap};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{self, JoinHandle};

type Status = Result<(), &'static str>;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Fault {
    CancelFake,
    Request,
    Result,
}

struct Batch {
    slots: Vec<Slot>,
    frames: usize,
    status: Status,
}

impl Batch {
    fn execute(&mut self) {
        let (_, calls) = alloc_guard::count_allocations(|| {
            for slot in &mut self.slots {
                slot.process(self.frames);
            }
        });
        self.status = if calls == 0 {
            Ok(())
        } else {
            Err("worker DSP allocated")
        };
    }
}

struct Worker {
    request: Option<SyncSender<Batch>>,
    result: Receiver<Batch>,
    thread: Option<JoinHandle<Option<Batch>>>,
}

impl Worker {
    fn start(disconnect_result: bool) -> Result<Self, &'static str> {
        let (tx, rx) = sync_channel::<Batch>(1);
        let (reply, result) = sync_channel(1);
        let handle = thread::Builder::new()
            .spawn(move || {
                while let Ok(mut batch) = rx.recv() {
                    batch.execute();
                    // Drop the reply sender without publishing. Join still
                    // returns the advanced state for control-side disposal.
                    if disconnect_result {
                        return Some(batch);
                    }
                    if let Err(err) = reply.send(batch) {
                        return Some(err.0);
                    }
                }
                None
            })
            .map_err(|_| "worker spawn failed")?;
        Ok(Self {
            request: Some(tx),
            result,
            thread: Some(handle),
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // One outstanding job => the reply always fits, even on early exit.
        drop(self.request.take());
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

struct Lane {
    home: Option<Batch>,
    worker: Option<Worker>,
}

pub(super) struct Harness {
    plan: RenderPlan,
    rt: RtState,
    lanes: Vec<Lane>,
    meters: rtrb::Producer<MeterFrame>,
    unity: Vec<f32>,
    cursor: i64,
    completed: usize,
    failed: bool,
}

impl Harness {
    pub(super) fn new(
        doc: &Document,
        media: &dyn MediaProvider,
        block: usize,
        workers: usize,
    ) -> Result<Self, &'static str> {
        Self::prepare(doc, media, block, workers, None)
    }

    fn prepare(
        doc: &Document,
        media: &dyn MediaProvider,
        block: usize,
        workers: usize,
        fault: Option<Fault>,
    ) -> Result<Self, &'static str> {
        assert!(alloc_guard::is_installed());
        let cfg = EngineConfig::new(48_000, block);
        let plan = compile(doc, media, &DspProcessorFactory, &NoPlugins, cfg)
            .map_err(|_| "compile failed")?;
        let rt = fixture::runtime(doc, &plan)?;
        let roots = Slot::roots(&plan, &rt);
        let count = workers.min(roots.len());
        let mut lanes = Vec::new();
        for i in 0..count {
            lanes.push(Lane {
                home: Some(Batch {
                    slots: vec![],
                    frames: 0,
                    status: Ok(()),
                }),
                worker: if fault == Some(Fault::CancelFake) {
                    None
                } else {
                    // Lane zero is collected last, after successful returns.
                    Some(Worker::start(i == 0 && fault == Some(Fault::Result))?)
                },
            });
        }
        if count > 0 {
            for (i, slot) in roots.into_iter().enumerate() {
                lanes[i % count].home.as_mut().unwrap().slots.push(slot);
            }
        }
        Ok(Self {
            plan,
            rt,
            lanes,
            meters: rtrb::RingBuffer::new(128).0,
            unity: vec![1.; block],
            cursor: 0,
            completed: 0,
            failed: false,
        })
    }

    pub(super) fn worker_blocks(&self) -> usize {
        self.completed
    }

    pub(super) fn fault(doc: &Document, media: &dyn MediaProvider, fault: Fault) -> Self {
        let mut h = Self::prepare(doc, media, 64, 3, Some(fault)).unwrap();
        if fault == Fault::CancelFake {
            h.lanes[0].home.as_mut().unwrap().status = Err("cancelled");
        } else if fault == Fault::Request {
            // Disconnect the last lane; earlier lanes will be in flight.
            let w = h.lanes[2].worker.as_mut().unwrap();
            w.request = Some(sync_channel(1).0);
        }
        h
    }

    pub(super) fn replace(&mut self, mut next: Self) -> Status {
        if self.failed
            || next.failed
            || next.cursor != 0
            || self.plan.config.max_block != next.plan.config.max_block
        {
            return Err("incompatible replacement");
        }
        alloc_guard::assert_no_alloc(|| {
            render::hand_over(&self.plan, &mut self.rt, &next.plan, &mut next.rt)
        });
        // Match Transport::install_plan for linear playback. Exact tick
        // anchors round-trip through ticks; keep sub-tick precision elsewhere.
        let old = self.plan.time_map();
        let new = next.plan.time_map();
        next.cursor = if old.tempo() == new.tempo() {
            self.cursor
        } else {
            let tick = old.samples_to_ticks(Samples(self.cursor));
            if old.ticks_to_samples(tick).get() == self.cursor {
                new.ticks_to_samples(tick).get()
            } else {
                (self.cursor as f64 * old.tempo().get() / new.tempo().get()).round() as i64
            }
        };
        *self = next;
        Ok(())
    }

    pub(super) fn render(&mut self, l: &mut [f32], r: &mut [f32]) -> Status {
        let n = l.len();
        if self.failed {
            return Err("discard failed export");
        }
        if n == 0 || n > self.unity.len() || r.len() != n {
            return Err("invalid segment");
        }
        // Fail closed, including on disconnect. Never retry an advanced chain.
        self.failed = true;
        let end = self.cursor.checked_add(n as i64).ok_or("end overflow")?;
        alloc_guard::assert_no_alloc(|| {
            render::clear_sources(&mut self.rt, n);
            render::render_clips(&self.plan, &mut self.rt, 0, self.cursor..end);
            for lane in &mut self.lanes {
                let batch = lane.home.as_mut().unwrap();
                batch.frames = n;
                for s in &mut batch.slots {
                    s.assign(&mut self.plan, &mut self.rt, n);
                }
            }
        });
        for lane in &mut self.lanes {
            if let Some(w) = &lane.worker {
                w.request
                    .as_ref()
                    .unwrap()
                    .send(lane.home.take().unwrap())
                    .map_err(|_| "request disconnected")?;
            }
        }
        // Reverse the collection order on purpose. Never sum in reply order.
        let mut result = Ok(());
        for lane in self.lanes.iter_mut().rev() {
            if let Some(w) = &lane.worker {
                lane.home = Some(w.result.recv().map_err(|_| "result disconnected")?);
            } else {
                let b = lane.home.as_mut().unwrap();
                if b.status.is_ok() {
                    b.execute();
                }
            }
            result = result.and(lane.home.as_ref().unwrap().status);
        }
        result?;
        alloc_guard::assert_no_alloc(|| {
            for lane in &mut self.lanes {
                for s in &mut lane.home.as_mut().unwrap().slots {
                    s.return_audio(&mut self.rt);
                }
            }
            let time = rizz_plugin_clap::PluginTransport::new(
                self.plan.time_map(),
                self.cursor,
                true,
                None,
            );
            render::process_graph(
                &self.plan,
                &mut self.rt,
                n,
                &self.unity,
                &mut self.meters,
                time,
                None,
            );
            for lane in &mut self.lanes {
                for s in &mut lane.home.as_mut().unwrap().slots {
                    s.restore(&mut self.plan, &mut self.rt);
                }
            }
            let master = &self.rt.master;
            for (out, src) in [(l, &master.l), (r, &master.r)] {
                for (x, &y) in out.iter_mut().zip(src.iter()) {
                    *x = if y.is_finite() { y.clamp(-1., 1.) } else { 0. };
                }
            }
        });
        self.completed += self.lanes.len();
        self.cursor = end;
        self.failed = false;
        Ok(())
    }
}
