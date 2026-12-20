//! Deterministic interleavings of real root DSP. Frozen parameters and one
//! plan only. A successful worker leaves the local chain one input behind:
//! hand that input back for exactly one replay on the next worker turn.
//! This buys immediate serial fallback at the cost of nearly twice the DSP.
//! Never share a processor or wait for an outstanding ticket.
use super::{Fixture, Harness, exact, routed};
use crate::scheduler::{
    fixture::runtime,
    slots::{Input, Slot},
};
use crate::{RenderPlan, alloc_guard, plan::RtState, render};
use rizz_core::engine_api::MeterFrame;
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use std::mem::swap;

const MAX: usize = 193;

struct Job {
    shadow: Slot,
    next: Input,
    replay: usize,
    frames: usize,
    cursor: i64,
}

// The test driver owns the two endpoints independently. It can delay either
// dequeue or publication across any number of simulated callbacks.
struct Worker {
    request: Consumer<Box<Job>>,
    reply: Producer<Box<Job>>,
    held: Option<Box<Job>>,
    rendered: usize,
    replayed: usize,
}

impl Worker {
    fn run(&mut self) {
        if self.held.is_some() {
            return;
        }
        let Ok(mut job) = self.request.pop() else {
            return;
        };
        if job.replay != 0 {
            job.shadow.process(job.replay);
            self.replayed += job.replay;
        }
        job.next.install(&mut job.shadow);
        job.shadow.process(job.frames);
        self.rendered += job.frames;
        self.held = Some(job);
    }

    fn publish(&mut self) {
        if let Some(job) = self.held.take()
            && let Err(PushError::Full(job)) = self.reply.push(job)
        {
            self.held = Some(job);
        }
    }
}

struct Lane {
    local: Slot,
    credit: Option<Box<Job>>,
    request: Producer<Box<Job>>,
    reply: Consumer<Box<Job>>,
    serial: bool,
    accepted: usize,
    fallback: usize,
}

impl Lane {
    fn prepare(local: Slot, shadow: Slot) -> (Self, Worker) {
        let (tx, request) = RingBuffer::new(1);
        let (reply, rx) = RingBuffer::new(1);
        let job = Job {
            next: Input::prepare(&shadow),
            shadow,
            replay: 0,
            frames: 0,
            cursor: 0,
        };
        (
            Self {
                local,
                credit: Some(Box::new(job)),
                request: tx,
                reply: rx,
                serial: false,
                accepted: 0,
                fallback: 0,
            },
            Worker {
                request,
                reply,
                held: None,
                rendered: 0,
                replayed: 0,
            },
        )
    }

    fn dispatch(&mut self, cursor: i64, n: usize) {
        if self.serial {
            return;
        }
        let Some(mut job) = self.credit.take() else {
            self.serial = true;
            return;
        };
        job.next.capture(&self.local, n);
        job.frames = n;
        job.cursor = cursor;
        if let Err(PushError::Full(job)) = self.request.push(job) {
            self.credit = Some(job);
            self.serial = true;
        }
    }

    fn resolve(&mut self, cursor: i64, n: usize) {
        // One observation. A late reply stays in its dedicated queue for
        // control-side disposal; it cannot become a later block's state.
        if !self.serial
            && let Ok(mut job) = self.reply.pop()
        {
            let hit = job.cursor == cursor && job.frames == n;
            if hit {
                swap(&mut job.shadow, &mut self.local);
                job.replay = n;
                self.accepted += n;
            }
            self.credit = Some(job);
            if hit {
                return;
            }
        }
        self.serial = true;
        self.local.process(n);
        self.fallback += n;
    }
}

struct Graph {
    plan: RenderPlan,
    rt: RtState,
    lanes: Vec<Lane>,
    meters: Producer<MeterFrame>,
    cursor: i64,
}

impl Graph {
    fn prepare(f: &Fixture) -> (Self, Vec<Worker>) {
        let plan = f.plan(MAX);
        let rt = runtime(&f.doc, &plan).unwrap();
        let mut copy = f.plan(MAX);
        let mut mirror = runtime(&f.doc, &copy).unwrap();
        let roots = Slot::roots(&plan, &rt);
        let shadows = Slot::roots(&copy, &mirror);
        assert_eq!(roots.len(), shadows.len());
        let (lanes, workers) = roots
            .into_iter()
            .zip(shadows)
            .map(|(local, mut shadow)| {
                shadow.assign(&mut copy, &mut mirror, 0);
                Lane::prepare(local, shadow)
            })
            .unzip();
        (
            Self {
                plan,
                rt,
                lanes,
                meters: RingBuffer::new(128).0,
                cursor: 0,
            },
            workers,
        )
    }

    fn begin(&mut self, n: usize) {
        render::clear_sources(&mut self.rt, n);
        render::render_clips(
            &self.plan,
            &mut self.rt,
            0,
            self.cursor..self.cursor + n as i64,
        );
        for lane in &mut self.lanes {
            lane.local.assign(&mut self.plan, &mut self.rt, n);
            lane.dispatch(self.cursor, n);
        }
    }

    fn finish(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len();
        for lane in &mut self.lanes {
            lane.resolve(self.cursor, n);
            lane.local.return_audio(&mut self.rt);
        }
        let time =
            rizz_plugin_clap::PluginTransport::new(self.plan.time_map(), self.cursor, true, None);
        // All summation, sidechains, faders and PDC in original compiled order.
        render::process_graph(
            &self.plan,
            &mut self.rt,
            n,
            &[1.; MAX],
            &mut self.meters,
            time,
            None,
        );
        for lane in &mut self.lanes {
            lane.local.restore(&mut self.plan, &mut self.rt);
        }
        for (dst, src) in [(left, &self.rt.master.l), (right, &self.rt.master.r)] {
            for (x, y) in dst.iter_mut().zip(src.iter()) {
                *x = if y.is_finite() { y.clamp(-1., 1.) } else { 0. };
            }
        }
        self.cursor += n as i64;
    }
}

pub(super) fn check_final_write(f: &Fixture, expected: &(Vec<f32>, Vec<f32>)) {
    let (mut graph, _workers) = Graph::prepare(f);
    let (mut l, mut r) = ([0.; 5], [0.; 5]);
    alloc_guard::assert_no_alloc(|| {
        graph.begin(5);
        graph.finish(&mut l, &mut r);
    });
    exact(&l, &r, expected);
}

#[test]
fn nowait_late_roots_keep_delay_history_and_compiled_reduction_order() {
    assert!(alloc_guard::is_installed());
    let f = routed();
    // Rotate the stalled worker through every root, including the limiter
    // followed by automated gain. Do not rely on a particular track order.
    let mut miss = [0, 3, 17, usize::MAX];
    for _ in 0..4 {
        compare(&f, miss);
        miss.rotate_left(1);
    }
}

fn compare(f: &Fixture, miss: [usize; 4]) {
    let (mut graph, mut workers) = Graph::prepare(f);
    assert_eq!(workers.len(), 4);
    let mut oracle = f.oracle(MAX);
    let mut offline = Harness::new(&f.doc, f, MAX, 2).unwrap();
    let mut audible = false;
    // First miss before dequeue, after DSP, and after a long successful run.
    // One lane never misses. Include callbacks shorter than limiter lookahead.
    let mut hits = [0; 4];
    let mut total = 0;
    for block in 0..64 {
        let n = [1, 127, 31, 193, 2, 89][block % 6];
        let mut expected = (vec![0.; n], vec![0.; n]);
        alloc_guard::assert_no_alloc(|| oracle.render_into(&mut expected.0, &mut expected.1));
        audible |= expected.0.iter().any(|x| x.abs() > 1e-5);
        let (mut l, mut r) = ([0.; MAX], [0.; MAX]);
        let (l, r) = (&mut l[..n], &mut r[..n]);
        offline.render(l, r).unwrap();
        exact(l, r, &expected);
        l.fill(f32::NAN);
        r.fill(f32::NAN);
        alloc_guard::assert_no_alloc(|| {
            graph.begin(n);
            for (i, worker) in workers.iter_mut().enumerate().rev() {
                if block < miss[i] {
                    worker.run();
                    worker.publish();
                    hits[i] += n;
                } else if block == miss[i] && block != 0 {
                    worker.run();
                } else if block == miss[i].saturating_add(2) {
                    worker.run();
                    worker.publish();
                }
            }
            graph.finish(l, r);
        });
        exact(l, r, &expected);
        total += n;
    }
    assert!(audible);
    for (i, (lane, worker)) in graph.lanes.iter_mut().zip(&workers).enumerate() {
        assert_eq!(lane.accepted, hits[i]);
        assert_eq!(lane.fallback, total - hits[i]);
        if miss[i] != usize::MAX {
            let late = lane.reply.pop().expect("late job retained for retirement");
            assert_eq!(late.cursor, hits[i] as i64);
            assert_eq!(worker.rendered, hits[i] + late.frames);
            assert_eq!(worker.replayed, hits[i]);
        } else {
            assert_eq!(worker.rendered, total);
            assert_eq!(worker.replayed, total - 193);
            assert!(lane.reply.pop().is_err());
        }
    }
}
