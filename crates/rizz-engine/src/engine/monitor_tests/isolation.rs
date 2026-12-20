//! Test-only cost and ownership boundary for parked wet monitoring. The
//! transport always advances its own graph. A fresh stopped graph replaces
//! silent output only on fully parked blocks. No shared delay histories,
//! processor handover, second device owner or mixing of two limited masters.
//! Frozen clipless fixture only: no hosting, live edits or seek mirroring.
use super::returns::{Drain, parked_gap};
use super::*;
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

mod room;

const N: usize = 257;
type Block = [[f32; N]; 2];
type Target = (TrackId, DeviceId);

struct Prepared {
    epoch: u64,
    graph: Engine,
    target: Target,
    gap: usize,
    drain: Drain,
}

struct Control {
    epoch: Arc<AtomicU64>,
    install: Producer<Box<Prepared>>,
    retired: Consumer<Box<Prepared>>,
}

struct Parked {
    epoch: Arc<AtomicU64>,
    incoming: Consumer<Box<Prepared>>,
    retired: Producer<Box<Prepared>>,
    active: Option<Box<Prepared>>,
    // A rolling observation permanently revokes this generation. It cannot
    // become valid again after a stop, even if retirement is backpressured.
    invalid_through: u64,
}

fn pair() -> (Control, Parked) {
    let epoch = Arc::new(AtomicU64::new(0));
    let (install, incoming) = RingBuffer::new(1);
    let (tx, retired) = RingBuffer::new(1);
    (
        Control {
            epoch: epoch.clone(),
            install,
            retired,
        },
        Parked {
            epoch,
            incoming,
            retired: tx,
            active: None,
            invalid_through: 0,
        },
    )
}

fn prepare(doc: &Document) -> EngineParts {
    let mut graph = Engine::create(EngineConfig::new(48_000, 193)).unwrap();
    submit(&mut graph, doc.clone());
    graph
}

impl Control {
    fn cancel(&self) -> u64 {
        self.epoch.fetch_add(1, Ordering::Release) + 1
    }

    // Invalidate before starting worker preparation. A late result from a
    // superseded request is discarded by the producer, never by the callback.
    fn publish(&mut self, epoch: u64, doc: &Document, target: Target) -> bool {
        if self.epoch.load(Ordering::Acquire) != epoch {
            return false;
        }
        let config = EngineConfig::new(48_000, 193);
        let plan = compile(doc, &RampMedia, &DspProcessorFactory, &NoPlugins, config).unwrap();
        let Some(gap) = parked_gap(&plan, doc, target.0) else {
            return false;
        };
        let mut parts = Engine::create(config).unwrap();
        parts.handle.submit_plan(Arc::new(plan)).unwrap();
        self.epoch.load(Ordering::Acquire) == epoch
            && self
                .install
                .push(Box::new(Prepared {
                    epoch,
                    graph: parts.engine,
                    target,
                    gap,
                    drain: Drain::default(),
                }))
                .is_ok()
    }
}

impl Parked {
    fn process(&mut self, transport: &mut Engine, block: &mut Block, input: &mut Pulse) -> bool {
        self.process_frames(transport, block, input, N)
    }

    fn process_frames(
        &mut self,
        transport: &mut Engine,
        block: &mut Block,
        input: &mut Pulse,
        n: usize,
    ) -> bool {
        if n == 0 || n > N {
            return false;
        }
        let [l, r] = block;
        let (l, r) = (&mut l[..n], &mut r[..n]);
        let mut positions = [-1; N];
        transport.process_block_with_positions(&mut [&mut *l, &mut *r], n, &mut positions[..n]);
        let epoch = self.epoch.load(Ordering::Acquire);
        if transport.is_faulted() || transport.is_playing() || positions.iter().any(|&at| at >= 0) {
            self.invalid_through = epoch;
        }
        // At most one retirement and one installation. Keep ownership when
        // full; never drop an engine, plan, or final Arc in the callback.
        if self
            .active
            .as_ref()
            .is_some_and(|p| p.epoch != epoch || epoch <= self.invalid_through)
            && let Some(old) = self.active.take()
            && let Err(PushError::Full(old)) = self.retired.push(old)
        {
            self.active = Some(old);
            return false;
        }
        if self.active.is_none() {
            self.active = self.incoming.pop().ok();
        }
        let Some(p) = &mut self.active else {
            return false;
        };
        if p.epoch != epoch || epoch <= self.invalid_through {
            return false;
        }
        if input.epoch != epoch || input.target != p.target {
            // Skipping the graph would suspend a live delay indefinitely.
            // Once it has sounded, discontinuity requires fresh DSP history.
            if !p.drain.finished() {
                self.invalid_through = epoch;
            }
            return false;
        }
        // This fixture's excitation is a one-sample pulse. An installed
        // graph can sleep indefinitely before that first input. Only a new
        // input renews the absolute budget; feedback only resets quiet time.
        let rate = p.graph.config().sample_rate as usize;
        if input.next.is_some() {
            p.drain.arm(rate, p.gap);
        } else if p.drain.finished() {
            return false;
        }
        if !p
            .graph
            .process_block_with_monitor(&mut [&mut *l, &mut *r], n, input)
        {
            self.invalid_through = epoch;
            return false;
        }
        p.drain.observe(rate, l, r);
        if p.drain.finished() {
            self.invalid_through = epoch;
        }
        true
    }
}

struct Pulse {
    epoch: u64,
    target: Target,
    next: Option<[f32; 2]>,
}

impl TrackMonitor for Pulse {
    fn target(&self) -> Target {
        self.target
    }
    fn mix(&mut self, _: &[i64], _: i64, left: &mut [f32], right: &mut [f32]) -> bool {
        if let (Some(l), Some(r)) = (left.first_mut(), right.first_mut())
            && let Some([a, b]) = self.next.take()
        {
            *l += a;
            *r += b;
        }
        true
    }
}

fn delay_project() -> (Document, Target) {
    let (live, source) = direct(track());
    let delay = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Delay))
        .with_params(
            ParamValues::new()
                .with("sync", 1.)
                .with("division", 0.)
                .with("feedback", 0.)
                .with("mix", 100.),
        );
    let master = rizz_core::MasterBus::new().with_devices(vec![Arc::new(delay)]);
    (
        project()
            .with_track(Arc::new(live))
            .with_tempo(rizz_core::TempoBpm::new(120.).unwrap())
            .with_master(Arc::new(master)),
        source.target,
    )
}

#[test]
fn isolated_return_survives_rebind_without_replaying_transport_or_prior_key() {
    assert!(alloc_guard::is_installed());
    let (doc, target) = delay_project();
    let (mut control, mut parked) = pair();
    let mut transport = prepare(&doc);
    let mut out = [[0.; N]; 2];
    let mut key = Pulse {
        epoch: control.cancel(),
        target,
        next: Some([0.5, 0.]),
    };
    assert!(control.publish(key.epoch, &doc, target));
    let render = |p: &mut Parked, t: &mut EngineParts, k: &mut Pulse, b: &mut Block| {
        alloc_guard::assert_no_alloc(|| p.process(&mut t.engine, b, k))
    };
    assert!(render(&mut parked, &mut transport, &mut key, &mut out));
    // A separate rolling input is now in the transport's fully wet master.
    transport.engine.start_without_fade();
    key.next = Some([-0.75, 0.]);
    let [l, r] = &mut out;
    assert!(alloc_guard::assert_no_alloc(|| transport
        .engine
        .process_block_with_monitor(&mut [l, r], N, &mut key)));
    transport.handle.transport(TransportCmd::Stop).unwrap();
    // 240 rolling frames + 17 parked: do not open the stopped graph here.
    assert!(!render(&mut parked, &mut transport, &mut key, &mut out));
    assert!(!transport.engine.is_playing());
    assert!(!render(&mut parked, &mut transport, &mut key, &mut out));
    let first = key.epoch;
    key.epoch = control.cancel();
    assert!(control.publish(key.epoch, &doc, target));
    key.next = Some([0.25, 0.]);
    assert!(render(&mut parked, &mut transport, &mut key, &mut out));
    let second = key.epoch;
    key.epoch = control.cancel();
    assert!(!control.publish(second, &doc, target));
    assert!(control.publish(key.epoch, &doc, target));
    key.next = Some([0., -0.5]);
    // The first retired graph still occupies the only credit. Hold the
    // second, leave the new attack unconsumed, and output no old samples.
    // Hold past both old impulse times, not just a single silent callback.
    for _ in 0..25 {
        out = [[f32::NAN; N]; 2];
        assert!(!render(&mut parked, &mut transport, &mut key, &mut out));
        assert_eq!(out, [[0.; N]; 2]);
        assert!(key.next.is_some());
    }
    assert_eq!(control.retired.pop().unwrap().epoch, first);
    let mut fresh = prepare(&doc);
    let mut reference = Pulse { ..key };
    let mut onset = None;
    for i in 0..32 {
        let mut expected = [[0.; N]; 2];
        let [l, r] = &mut expected;
        assert!(alloc_guard::assert_no_alloc(|| fresh
            .engine
            .process_block_with_monitor(&mut [l, r], N, &mut reference)));
        assert!(render(&mut parked, &mut transport, &mut key, &mut out));
        assert_eq!(out, expected, "callback {i}");
        assert!(out[0].iter().all(|&s| s == 0.));
        if let Some(j) = out[1].iter().position(|&s| s < -0.001) {
            onset.get_or_insert(i * N + j);
        }
    }
    // A sixteenth at 120 BPM is exactly 125 ms. A muted path cannot pass.
    assert_eq!(onset, Some(6_000));
    assert_eq!(control.retired.pop().unwrap().epoch, second);
    control.cancel();
    assert!(!render(&mut parked, &mut transport, &mut key, &mut out));
    assert_eq!(control.retired.pop().unwrap().epoch, key.epoch);
}

const SHAPES: [usize; 7] = [1, 257, 31, 192, 193, 194, 89];

#[test]
fn isolated_return_rearm_at_last_fade_sample_requires_live_ownership() {
    assert!(alloc_guard::is_installed());
    let (doc, target) = delay_project();
    for late in [false, true] {
        let (mut control, mut parked) = pair();
        let mut transport = prepare(&doc);
        let mut out = [[0.; N]; 2];
        let mut render = |p: &mut Parked, key: &mut Pulse, block: &mut Block, n| {
            alloc_guard::assert_no_alloc(|| p.process_frames(&mut transport.engine, block, key, n))
        };
        // Leave a previous graph in the only off-thread retirement slot.
        let old = control.cancel();
        assert!(control.publish(old, &doc, target));
        let mut key = Pulse {
            epoch: old,
            target,
            next: Some([0.5, 0.]),
        };
        assert!(render(&mut parked, &mut key, &mut out, N));
        let active = control.cancel();
        assert!(control.publish(active, &doc, target));
        key.epoch = active;
        key.next = Some([0.5, 0.]);
        // Measure the actual first echo and the last above-threshold sample.
        // Use those observations, not the drain's internal countdown, to
        // place a new attack either one sample before expiry or exactly at it.
        let mut at = 0;
        let mut first = None;
        let mut last = None;
        let mut response = [0.; 64];
        for n in SHAPES.into_iter().cycle() {
            assert!(render(&mut parked, &mut key, &mut out, n));
            for (i, &x) in out[0][..n].iter().enumerate() {
                let frame = at + i;
                assert_eq!(out[1][i], 0.);
                if x.abs() > 1e-6 {
                    first.get_or_insert(frame);
                    last = Some(frame);
                }
                if (6000..6064).contains(&frame) {
                    response[frame - 6000] = x;
                }
            }
            at += n;
            if at >= 6400 {
                break;
            }
        }
        assert_eq!(first, Some(6000));
        assert!(response[0] > 0.001);
        let expiry = last.unwrap() + 1 + 288_000 + 240;
        let arrival = expiry - usize::from(!late);
        while at < arrival {
            let n = N.min(arrival - at);
            assert!(render(&mut parked, &mut key, &mut out, n));
            at += n;
        }
        assert_eq!(parked.invalid_through == active, late);
        key.next = Some([0., -0.5]);
        if late {
            // A full queue must not let an already expired graph resume.
            // Even after the slot opens, the pulse belongs to the old epoch.
            for _ in 0..25 {
                out = [[f32::NAN; N]; 2];
                assert!(!render(&mut parked, &mut key, &mut out, N));
                assert_eq!(out, [[0.; N]; 2]);
                assert_eq!(key.next, Some([0., -0.5]));
            }
            let fresh = control.cancel();
            assert!(control.publish(fresh, &doc, target));
            assert_eq!(control.retired.pop().unwrap().epoch, old);
            assert!(!render(&mut parked, &mut key, &mut out, N));
            assert_eq!(key.next, Some([0., -0.5]));
            assert_eq!(control.retired.pop().unwrap().epoch, active);
            key = Pulse {
                epoch: fresh,
                target,
                next: Some([0., -0.5]),
            };
        }
        // Both legitimate attacks must yield the same full-level impulse,
        // including its filter tail, regardless of the old fade position.
        let mut offset = 0;
        for n in SHAPES.into_iter().cycle() {
            assert!(render(&mut parked, &mut key, &mut out, n));
            assert_eq!(key.next, None);
            for i in 0..n {
                let frame = offset + i;
                assert_eq!(out[0][i], 0.);
                if frame < 6000 {
                    assert_eq!(out[1][i], 0.);
                } else if frame < 6064 {
                    assert_eq!(out[1][i], -response[frame - 6000]);
                }
            }
            offset += n;
            if offset >= 6064 {
                break;
            }
        }
        if !late {
            assert_eq!(control.retired.pop().unwrap().epoch, old);
        }
    }
}

#[test]
fn isolated_return_mismatched_input_revokes_pending_delay() {
    assert!(alloc_guard::is_installed());
    let (doc, target) = delay_project();
    for change_target in [false, true] {
        let mut transport = prepare(&doc);
        let (mut control, mut parked) = pair();
        let epoch = control.cancel();
        assert!(control.publish(epoch, &doc, target));
        let mut input = Pulse {
            epoch,
            target,
            next: Some([0.5, 0.]),
        };
        let mut out = [[0.; N]; 2];
        let mut render = |key: &mut Pulse, block: &mut Block| {
            alloc_guard::assert_no_alloc(|| parked.process(&mut transport.engine, block, key))
        };
        assert!(render(&mut input, &mut out));
        assert_eq!(out, [[0.; N]; 2]);
        if change_target {
            input.target.1 = DeviceId::new();
        } else {
            input.epoch = epoch - 1;
        }
        input.next = Some([0., 0.25]);
        for _ in 0..(288_000 + 240) / N + 1 {
            assert!(!render(&mut input, &mut out));
            assert_eq!(out, [[0.; N]; 2]);
        }
        assert_eq!(control.retired.pop().unwrap().epoch, epoch);
        input.epoch = epoch;
        input.target = target;
        for _ in 0..25 {
            assert!(!render(&mut input, &mut out));
            assert_eq!(out, [[0.; N]; 2]);
            assert_eq!(input.next, Some([0., 0.25]));
        }
    }
}

#[test]
fn isolated_return_noise_expires_mid_callback_with_stereo_fade() {
    assert!(alloc_guard::is_installed());
    let mut drain = Drain::default();
    drain.arm(48_000, 288_000);
    let mut at = 0;
    for n in SHAPES.into_iter().cycle() {
        let mut l = [0.25; N];
        let mut r = [-0.5; N];
        alloc_guard::assert_no_alloc(|| drain.observe(48_000, &mut l[..n], &mut r[..n]));
        // Exactly 30 seconds even for sustained output. Last 5 ms taper
        // both channels together. The unused prefix/suffix cannot advance time.
        for i in 0..n {
            let gain = (1_439_999usize.saturating_sub(at + i).min(240) as f32) / 240.;
            assert_eq!([l[i], r[i]], [0.25 * gain, -0.5 * gain]);
        }
        assert!(l[n..].iter().all(|&x| x == 0.25));
        at += n;
        assert_eq!(drain.finished(), at >= 1_440_000);
        if at > 1_440_257 {
            break;
        }
    }
}

#[test]
#[ignore = "serialized release: compare six-second parked returns against rolling over irregular blocks"]
fn isolated_return_retires_after_last_audible_echo() {
    assert!(alloc_guard::is_installed());
    for feedback in [0., 50.] {
        let (live, source) = direct(track());
        let target = source.target;
        let doc = project()
            .with_track(Arc::new(live))
            .with_tempo(rizz_core::TempoBpm::new(20.).unwrap())
            .with_master(Arc::new(
                rizz_core::MasterBus::new().with_devices(vec![returns::delay(feedback)]),
            ));
        let mut transport = prepare(&doc);
        let mut rolling = prepare(&doc);
        rolling.engine.start_without_fade();
        let (mut control, mut parked) = pair();
        let epoch = control.cancel();
        assert!(control.publish(epoch, &doc, target));
        let mut key = Pulse {
            epoch,
            target,
            next: None,
        };
        let mut out = [[0.; N]; 2];
        let mut render = |parked: &mut Parked, key: &mut Pulse, out: &mut Block, n| {
            alloc_guard::assert_no_alloc(|| {
                parked.process_frames(&mut transport.engine, out, key, n)
            })
        };
        // No key yet. Installation alone does not open a stopped master.
        assert!(!render(&mut parked, &mut key, &mut out, 31));
        assert_eq!(parked.active.as_ref().unwrap().gap, 288_000);
        key.next = Some([0., -0.5]);
        let mut input = Pulse { ..key };
        let mut expected = [[0.; N]; 2];
        let mut first = None;
        let mut last = None;
        let mut at = 0;
        const LIMIT: usize = 30 * 48_000;
        let mut peaks = [0f32; 4];
        for n in SHAPES.into_iter().cycle() {
            let [l, r] = &mut expected;
            assert!(alloc_guard::assert_no_alloc(|| rolling
                .engine
                .process_block_with_monitor(
                    &mut [&mut l[..n], &mut r[..n]],
                    n,
                    &mut input
                )));
            assert!(render(&mut parked, &mut key, &mut out, n));
            for (actual, reference) in out.iter().zip(&expected) {
                for (i, (&sample, &original)) in actual.iter().zip(reference).take(n).enumerate() {
                    let gain = (LIMIT - 1).saturating_sub(at + i).min(240) as f32 / 240.;
                    assert_eq!(sample, original * gain, "frame {}", at + i);
                }
            }
            for (i, &x) in out[1][..n].iter().enumerate() {
                let frame = at + i;
                if x.abs() > 1e-6 {
                    first.get_or_insert(frame);
                    last = Some(frame);
                }
                if (288_000..LIMIT).contains(&frame) {
                    let peak = &mut peaks[frame / 288_000 - 1];
                    *peak = peak.max(x.abs());
                }
            }
            let start = at;
            at += n;
            if parked.invalid_through == epoch || at >= LIMIT {
                let stop = if feedback == 0. {
                    last.unwrap() + 1 + 288_000 + 240
                } else {
                    LIMIT
                };
                assert!(
                    start < stop && stop <= at,
                    "retired in {start}..{at}, expected {stop}"
                );
                assert_eq!(parked.invalid_through, epoch);
                if feedback != 0. {
                    // The fifth echo reaches the rolling oracle exactly at
                    // the exclusive cap, two frames before this block ends.
                    assert!(at > LIMIT);
                    assert!(expected[1][LIMIT - start].abs() > 1e-6);
                    assert_eq!(out[1][LIMIT - start], 0.);
                }
                break;
            }
        }
        assert_eq!(first, Some(288_000));
        assert!(peaks[0] > 0.001);
        if feedback != 0. {
            assert!(peaks.windows(2).all(|p| p[0] > p[1]) && peaks[3] > 0.001);
        }
        key.next = Some([0.25, 0.]);
        assert!(!render(&mut parked, &mut key, &mut out, N));
        assert_eq!(out, [[0.; N]; 2]);
        assert!(key.next.is_some());
        assert_eq!(control.retired.pop().unwrap().epoch, epoch);
        println!("feedback={feedback} first={first:?} last={last:?} frames={at} peaks={peaks:?}");
    }
}

fn rss_kib() -> Option<u64> {
    std::fs::read_to_string("/proc/self/status")
        .ok()?
        .lines()
        .find_map(|line| {
            line.strip_prefix("VmRSS:")?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
}

#[test]
#[ignore = "paired release service cost, run alone with --nocapture --test-threads=1"]
fn isolated_return_service_cost() {
    assert!(alloc_guard::is_installed());
    let (doc, target) = delay_project();
    let mut shared = prepare(&doc);
    let mut transport = prepare(&doc);
    let (mut control, mut parked) = pair();
    let epoch = control.cancel();
    let before = rss_kib();
    let start = Instant::now();
    assert!(control.publish(epoch, &doc, target));
    let setup = start.elapsed();
    let prepared = rss_kib();
    let mut samples = [Vec::new(), Vec::new()];
    let mut keys = [0, 1].map(|_| Pulse {
        epoch,
        target,
        next: None,
    });
    let mut outputs = [[[0.; N]; 2]; 2];
    for i in 0..2_304 {
        for j in [i % 2, 1 - i % 2] {
            let key = &mut keys[j];
            key.next = (i % 16 == 0).then_some([0.5, -0.25]);
            let t = Instant::now();
            let ok = alloc_guard::assert_no_alloc(|| {
                if j == 0 {
                    let [l, r] = &mut outputs[j];
                    shared
                        .engine
                        .process_block_with_monitor(&mut [l, r], N, key)
                } else {
                    parked.process(&mut transport.engine, &mut outputs[j], key)
                }
            });
            let us = t.elapsed().as_secs_f64() * 1e6;
            assert!(ok);
            if i >= 256 {
                samples[j].push(us);
            }
        }
        assert_eq!(outputs[0], outputs[1]);
    }
    println!(
        "setup={setup:?} process RSS KiB before={before:?} prepared={prepared:?} after={:?}; additional stereo delay storage={} bytes",
        rss_kib(),
        (6 * 48_000 + 4) * 2 * 4
    );
    for (name, mut times) in ["shared", "isolated"].into_iter().zip(samples) {
        let mut run = 0;
        let mut burst = 0;
        let mut missed = 0;
        for &us in &times {
            if us > N as f64 * 1e6 / 48_000. {
                run += 1;
                missed += 1;
            } else {
                run = 0;
            }
            burst = burst.max(run);
        }
        times.sort_by(f64::total_cmp);
        let n = times.len();
        println!(
            "{name} n={n} mean_us={} p95={} p99={} max={} misses={missed} longest={burst}",
            times.iter().sum::<f64>() / n as f64,
            times[n * 95 / 100],
            times[n * 99 / 100],
            times[n - 1]
        );
    }
}
