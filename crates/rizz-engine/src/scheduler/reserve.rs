//! Test-only, one speculative resident clip block per graph. Only immutable
//! source reads are repeated on a miss. Device chains, position history,
//! meters and reduction remain on the callback side and advance exactly once.
use super::{Fixture, SR, exact, fixture, routed};
use crate::{RenderPlan, alloc_guard, plan::RtState, render, scheduler::fixture::runtime};
use rizz_core::engine_api::MeterFrame;
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use std::{mem::swap, time::Instant};

const BLOCK: usize = 256;

#[path = "paced.rs"]
mod paced;
#[path = "tailcut.rs"]
mod tailcut;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    plan: u64,
    start: i64,
    frames: usize,
}

struct Packet {
    key: Key,
    planes: Vec<[Box<[f32]>; 2]>,
}

impl Packet {
    fn exchange(&mut self, rt: &mut RtState) {
        for ([l, r], track) in self.planes.iter_mut().zip(&mut rt.tracks) {
            swap(l, &mut track.l);
            swap(r, &mut track.r);
        }
    }
}

struct Ahead {
    free: Option<Packet>,
    requests: Producer<Packet>,
    results: Consumer<Packet>,
    generation: u64,
}

struct Source {
    generation: u64,
    requests: Consumer<Packet>,
    results: Producer<Packet>,
    held: Option<Packet>,
}

fn pair(plan: &RenderPlan) -> (Ahead, Source) {
    assert!(!plan.has_paged_media());
    assert_eq!(plan.config().max_block, BLOCK);
    let generation = plan.generation();
    let (request, requests) = RingBuffer::new(1);
    let (results, result) = RingBuffer::new(1);
    let packet = Packet {
        key: Key {
            plan: generation,
            start: 0,
            frames: 0,
        },
        planes: plan
            .track_ids()
            .map(|_| std::array::from_fn(|_| vec![0.; BLOCK].into_boxed_slice()))
            .collect(),
    };
    (
        Ahead {
            free: Some(packet),
            requests: request,
            results: result,
            generation,
        },
        Source {
            generation,
            requests,
            results,
            held: None,
        },
    )
}

impl Ahead {
    fn request(&mut self, key: Key) -> bool {
        if key.plan != self.generation
            || !(1..=BLOCK).contains(&key.frames)
            || key.start < 0
            || key.start.checked_add(key.frames as i64).is_none()
        {
            return false;
        }
        let Some(mut p) = self.free.take() else {
            return false;
        };
        p.key = key;
        if let Err(PushError::Full(p)) = self.requests.push(p) {
            self.free = Some(p);
            return false;
        }
        true
    }

    fn consume(&mut self, key: Key, rt: &mut RtState, copy: bool) -> bool {
        let Ok(mut p) = self.results.pop() else {
            return false;
        };
        let hit = p.key == key;
        if hit {
            if copy {
                let n = key.frames;
                for ([l, r], track) in p.planes.iter().zip(&mut rt.tracks) {
                    track.l[..n].copy_from_slice(&l[..n]);
                    track.r[..n].copy_from_slice(&r[..n]);
                }
            } else {
                p.exchange(rt);
            }
            for (dst, pos) in rt.positions.iter_mut().take(key.frames).zip(key.start..) {
                *dst = pos;
            }
        }
        self.free = Some(p);
        hit
    }
}

fn fill(plan: &RenderPlan, rt: &mut RtState, key: Key) {
    render::clear_sources(rt, key.frames);
    render::render_clips(plan, rt, 0, key.start..key.start + key.frames as i64);
}

impl Source {
    fn step(&mut self, plan: &RenderPlan, rt: &mut RtState) -> bool {
        if plan.generation() != self.generation {
            return false;
        }
        let packet = if let Some(packet) = self.held.take() {
            packet
        } else {
            let Ok(mut packet) = self.requests.pop() else {
                return false;
            };
            fill(plan, rt, packet.key);
            packet.exchange(rt);
            packet
        };
        if let Err(PushError::Full(packet)) = self.results.push(packet) {
            self.held = Some(packet);
            return false;
        }
        true
    }
}

struct Graph {
    rt: RtState,
    meters: Producer<MeterFrame>,
    cursor: i64,
}

impl Graph {
    fn new(f: &Fixture, plan: &RenderPlan) -> Self {
        Self::try_new(f, plan).unwrap()
    }

    fn try_new(f: &Fixture, plan: &RenderPlan) -> Result<Self, &'static str> {
        Ok(Self {
            rt: runtime(&f.doc, plan)?,
            meters: RingBuffer::new(128).0,
            cursor: 0,
        })
    }

    fn block(
        &mut self,
        plan: &RenderPlan,
        n: usize,
        ahead: Option<&mut Ahead>,
        copy: bool,
    ) -> bool {
        if !(1..=BLOCK).contains(&n) || self.cursor < 0 {
            return false;
        }
        let Some(end) = self.cursor.checked_add(n as i64) else {
            return false;
        };
        let key = Key {
            plan: plan.generation(),
            start: self.cursor,
            frames: n,
        };
        let mut hit = false;
        if let Some(ahead) = ahead {
            hit = ahead.consume(key, &mut self.rt, copy);
            // The worker has until the following callback. A size change or
            // a seek simply invalidates this prediction, not the transport.
            ahead.request(Key { start: end, ..key });
        }
        if !hit {
            fill(plan, &mut self.rt, key);
        }
        self.finish(plan, n, end);
        hit
    }

    fn finish(&mut self, plan: &RenderPlan, n: usize, end: i64) {
        let time = rizz_plugin_clap::PluginTransport::new(plan.time_map(), self.cursor, true, None);
        render::process_graph(
            plan,
            &mut self.rt,
            n,
            &[1.; BLOCK],
            &mut self.meters,
            time,
            None,
        );
        for plane in [&mut self.rt.master.l, &mut self.rt.master.r] {
            for x in &mut plane[..n] {
                *x = if x.is_finite() { x.clamp(-1., 1.) } else { 0. };
            }
        }
        self.cursor = end;
    }
}

#[test]
fn resident_reserve_rejects_late_wrong_size_and_replaced_graph() {
    assert!(alloc_guard::is_installed());
    let f = routed();
    let plan = f.plan(BLOCK);
    let replacement = f.plan(BLOCK);
    let (mut ahead, mut source) = pair(&plan);
    let mut scratch = runtime(&f.doc, &plan).unwrap();
    let mut graph = Graph::new(&f, &plan);
    let mut oracle = f.oracle(BLOCK);
    for (cursor, n) in [(0, 0), (0, BLOCK + 1), (-1, 1), (i64::MAX, 1)] {
        graph.cursor = cursor;
        assert!(!alloc_guard::assert_no_alloc(|| graph.block(
            &plan,
            n,
            Some(&mut ahead),
            false
        )));
        assert_eq!(graph.cursor, cursor);
        assert!(ahead.free.is_some());
    }
    graph.cursor = 0;
    // Predict 193 twice, withhold the third reply, then deliver it late.
    // Resize to 1 and recover. Swap at the exact predicted start and size.
    let cases = [
        (193, false, false),
        (193, true, true),
        (193, false, false),
        (193, true, false),
        (1, true, false),
        (1, true, true),
        (1, true, true),
        (1, true, false),
    ];
    for (index, (n, service, expected_hit)) in cases.into_iter().enumerate() {
        let mut expected = (vec![0.; n], vec![0.; n]);
        let active = if index == 7 { &replacement } else { &plan };
        if service {
            // A worker accidentally handed a new graph must leave the old
            // request for its owner, never mislabel replacement samples.
            assert!(!alloc_guard::assert_no_alloc(
                || source.step(&replacement, &mut scratch)
            ));
        }
        let (advanced, hit) = alloc_guard::assert_no_alloc(|| {
            let advanced = service && source.step(&plan, &mut scratch);
            oracle.render_into(&mut expected.0, &mut expected.1);
            (
                advanced,
                graph.block(active, n, Some(&mut ahead), index % 2 == 1),
            )
        });
        assert_eq!((advanced, hit), (service, expected_hit), "block {index}");
        exact(&graph.rt.master.l[..n], &graph.rt.master.r[..n], &expected);
    }
    assert!(ahead.free.is_some());
}

#[test]
#[ignore = "paired unpaced worker and serial timing; release single-test run"]
fn resident_reserve_service_cost() {
    use std::sync::atomic::{AtomicBool, Ordering};
    // Release the scoped worker even when a guarded callback fails.
    struct Stop<'a>(&'a AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    assert!(alloc_guard::is_installed());
    for width in [8, 16, 32] {
        let f = fixture(width, 1);
        let plan = f.plan(BLOCK);
        for copy in [true, false] {
            let (mut ahead, mut source) = pair(&plan);
            let mut serial = Graph::new(&f, &plan);
            let mut trial = Graph::new(&f, &plan);
            let running = AtomicBool::new(true);
            let mut times = [Vec::new(), Vec::new()];
            let mut hits = 0;
            let mut equal = true;
            std::thread::scope(|scope| {
                let worker = scope.spawn(|| {
                    let mut rt = runtime(&f.doc, &plan).unwrap();
                    let mut served = 0;
                    while running.load(Ordering::Acquire) {
                        if alloc_guard::assert_no_alloc(|| source.step(&plan, &mut rt)) {
                            served += 1;
                        } else {
                            std::thread::yield_now();
                        }
                    }
                    served
                });
                let stop = Stop(&running);
                for i in 0..640 {
                    // Repeat within the resident second. Every wrap
                    // should reject the prior speculative timeline segment.
                    if i % 160 == 0 {
                        serial.cursor = 0;
                        trial.cursor = 0;
                    }
                    for j in [i % 2, 1 - i % 2] {
                        let t = Instant::now();
                        let hit = alloc_guard::assert_no_alloc(|| {
                            if j == 0 {
                                serial.block(&plan, BLOCK, None, false)
                            } else {
                                trial.block(&plan, BLOCK, Some(&mut ahead), copy)
                            }
                        });
                        let us = t.elapsed().as_secs_f64() * 1e6;
                        if i >= 64 {
                            times[j].push(us);
                            hits += usize::from(hit);
                        }
                    }
                    let a = &serial.rt.master;
                    let b = &trial.rt.master;
                    equal &=
                        a.l.iter()
                            .chain(a.r.iter())
                            .zip(b.l.iter().chain(b.r.iter()))
                            .all(|(x, y)| x.to_bits() == y.to_bits());
                }
                drop(stop);
                let served = worker.join().unwrap();
                println!(
                    "width={width} copy={copy} worker blocks={served} measured hits={hits}/576"
                );
            });
            assert!(equal);
            assert!(hits > 0, "no speculative blocks reached the callback");
            for (name, mut values) in ["serial", "speculative"].into_iter().zip(times) {
                let mut run = 0;
                let mut longest = 0;
                let mut misses = 0;
                for &us in &values {
                    if us > BLOCK as f64 * 1e6 / f64::from(SR) {
                        misses += 1;
                        run += 1;
                    } else {
                        run = 0;
                    }
                    longest = longest.max(run);
                }
                values.sort_by(f64::total_cmp);
                let n = values.len();
                println!(
                    "{name} mean_us={} p95={} p99={} max={} misses={misses} longest={longest}",
                    values.iter().sum::<f64>() / n as f64,
                    values[n * 95 / 100],
                    values[n * 99 / 100],
                    values[n - 1]
                );
            }
        }
    }
}
