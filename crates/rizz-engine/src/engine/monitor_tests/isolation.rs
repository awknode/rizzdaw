//! Test-only cost and ownership boundary for parked wet monitoring. The
//! transport always advances its own graph. A fresh stopped graph replaces
//! silent output only on fully parked blocks. No shared delay histories,
//! processor handover, second device owner or mixing of two limited masters.
//! Frozen clipless fixture only: no hosting, live edits or seek mirroring.
use super::*;
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

const N: usize = 257;
type Block = [[f32; N]; 2];
type Target = (TrackId, DeviceId);

struct Prepared {
    epoch: u64,
    graph: Engine,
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
    fn publish(&mut self, epoch: u64, graph: Engine) -> bool {
        self.epoch.load(Ordering::Acquire) == epoch
            && self
                .install
                .push(Box::new(Prepared { epoch, graph }))
                .is_ok()
    }
}

impl Parked {
    fn process(&mut self, transport: &mut Engine, block: &mut Block, input: &mut Pulse) -> bool {
        let [l, r] = block;
        let mut positions = [-1; N];
        transport.process_block_with_positions(&mut [l, r], N, &mut positions);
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
        if p.epoch != epoch || epoch <= self.invalid_through || input.epoch != epoch {
            return false;
        }
        if !p.graph.process_block_with_monitor(&mut [l, r], N, input) {
            self.invalid_through = epoch;
            return false;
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
    assert!(control.publish(key.epoch, prepare(&doc).engine));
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
    assert!(control.publish(key.epoch, prepare(&doc).engine));
    key.next = Some([0.25, 0.]);
    assert!(render(&mut parked, &mut transport, &mut key, &mut out));
    let second = key.epoch;
    key.epoch = control.cancel();
    assert!(!control.publish(second, prepare(&doc).engine));
    assert!(control.publish(key.epoch, prepare(&doc).engine));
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
    assert!(control.publish(epoch, prepare(&doc).engine));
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
