//! Paced resident-source trial. The clock, sleeps and statistics belong to
//! the test driver. The callback never waits for a worker or advances a
//! second graph. Compare the captured stereo planes after each full pass.
use super::*;
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::Duration,
};

// 45,056 frames before the first trim or end of any source. No wraps: a
// late request cannot alias another cycle at the same timeline position.
const COUNT: usize = 176;
const WARM: usize = 16;
const FAULT: std::ops::Range<usize> = 80..84;

fn offset(block: usize) -> Duration {
    Duration::from_nanos((block * BLOCK) as u64 * 1_000_000_000 / u64::from(SR))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Serial,
    Exchange,
    Late,
}

// Linux scheduler run time includes polling and handoff, excludes time asleep.
// Take only two readings per thread, outside the callback loop. Missing CPU
// accounting is explicitly unavailable, never a zero-cost worker.
fn cpu_ns() -> Option<u64> {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn cpu_ms(start: Option<u64>) -> Option<f64> {
    Some(cpu_ns()?.checked_sub(start?)? as f64 / 1e6)
}

#[derive(Default)]
struct Worker {
    served: usize,
    cpu_ms: Option<f64>,
}

// Wait only on the worker side. A held prediction for block 80 is released
// after block 83 finishes; even a fast worker must return that packet stale.
fn withheld(source: &Source, completed: &AtomicUsize) -> bool {
    source.requests.peek().is_ok_and(|packet| {
        FAULT.contains(&(packet.key.start as usize / BLOCK))
            && completed.load(Ordering::Acquire) < FAULT.end
    })
}

struct Finish<'a>(&'a AtomicUsize);

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        self.0.store(COUNT, Ordering::Release);
    }
}

#[derive(Default, Clone, Copy)]
struct Sample {
    start_lag: Duration,
    service: Duration,
    period: Duration,
    hit: bool,
}

type Stereo = [Vec<f32>; 2];

fn drive(
    plan: &RenderPlan,
    graph: &mut Graph,
    mut ahead: Option<&mut Ahead>,
    completed: &AtomicUsize,
    pcm: &mut Stereo,
    samples: &mut [Sample],
) -> Option<f64> {
    let cpu = cpu_ns();
    let origin = Instant::now();
    for (i, sample) in samples.iter_mut().enumerate() {
        let due = origin + offset(i);
        let period = offset(i + 1) - offset(i);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
        let at = Instant::now();
        let hit = alloc_guard::assert_no_alloc(|| {
            let hit = graph.block(plan, BLOCK, ahead.as_deref_mut(), false);
            let dst = i * BLOCK..(i + 1) * BLOCK;
            pcm[0][dst.clone()].copy_from_slice(&graph.rt.master.l);
            pcm[1][dst].copy_from_slice(&graph.rt.master.r);
            hit
        });
        let service = at.elapsed();
        completed.store(i + 1, Ordering::Release);
        *sample = Sample {
            start_lag: at.saturating_duration_since(due),
            service,
            period,
            hit,
        };
    }
    cpu_ms(cpu)
}

fn misses(samples: &[Sample], include_lag: bool) -> (usize, usize) {
    let (mut total, mut longest, mut run) = (0, 0, 0);
    for sample in samples {
        let budget = if include_lag {
            sample.service + sample.start_lag
        } else {
            sample.service
        };
        if budget > sample.period {
            run += 1;
            total += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    (total, longest)
}

fn timing(values: impl Iterator<Item = Duration>) -> [f64; 4] {
    let mut us: Vec<_> = values.map(|v| v.as_secs_f64() * 1e6).collect();
    us.sort_by(f64::total_cmp);
    let n = us.len();
    [
        us.iter().sum::<f64>() / n as f64,
        us[(n * 95).div_ceil(100) - 1],
        us[(n * 99).div_ceil(100) - 1],
        us[n - 1],
    ]
}

fn pass(f: &Fixture, plan: &RenderPlan, mode: Mode) -> Stereo {
    let mut pcm = std::array::from_fn(|_| vec![0.; COUNT * BLOCK]);
    let mut samples = vec![Sample::default(); COUNT];
    let completed = AtomicUsize::new(0);
    let mut graph = Graph::new(f, plan);
    let (driver_cpu, worker) = if mode == Mode::Serial {
        let cpu = drive(plan, &mut graph, None, &completed, &mut pcm, &mut samples);
        (cpu, Worker::default())
    } else {
        let (mut ahead, mut source) = pair(plan);
        thread::scope(|scope| {
            let (ready, wait) = std::sync::mpsc::sync_channel(1);
            let done = &completed;
            let worker = scope.spawn(move || {
                let mut rt = runtime(&f.doc, plan).unwrap();
                let mut served = 0;
                let start = cpu_ns();
                ready.send(()).unwrap();
                while done.load(Ordering::Acquire) < COUNT {
                    if source.requests.is_empty() && source.held.is_none()
                        || mode == Mode::Late && withheld(&source, done)
                    {
                        thread::sleep(Duration::from_micros(100));
                        continue;
                    }
                    served +=
                        usize::from(alloc_guard::assert_no_alloc(|| source.step(plan, &mut rt)));
                }
                Worker {
                    served,
                    cpu_ms: cpu_ms(start),
                }
            });
            let _finish = Finish(&completed);
            wait.recv().unwrap();
            let cpu = drive(
                plan,
                &mut graph,
                Some(&mut ahead),
                &completed,
                &mut pcm,
                &mut samples,
            );
            (cpu, worker.join().unwrap())
        })
    };
    if mode == Mode::Late {
        assert!(samples[FAULT].iter().all(|sample| !sample.hit));
        assert!(
            samples[FAULT.end..].iter().any(|sample| sample.hit),
            "no recovery"
        );
    }
    let samples = &samples[WARM..];
    let hits = samples.iter().filter(|s| s.hit).count();
    assert!(mode == Mode::Serial || hits > 0, "serial fallback only");
    println!(
        "{mode:?} hits={hits}/{} service_us(mean,p95,p99,max)={:?} start_lag_us={:?} service_misses(total,burst)={:?} deadline_misses(total,burst)={:?} full_pass_cpu_ms(driver,worker)=({driver_cpu:?},{:?}) full_pass_jobs={}",
        samples.len(),
        timing(samples.iter().map(|s| s.service)),
        timing(samples.iter().map(|s| s.start_lag)),
        misses(samples, false),
        misses(samples, true),
        worker.cpu_ms,
        worker.served
    );
    pcm
}

#[test]
fn resident_paced_deadlines_include_start_lag_without_drifting() {
    assert_eq!(offset(3), Duration::from_millis(16));
    assert_eq!(offset(150), Duration::from_millis(800));
    let samples = [(0, 4800), (600, 4800), (0, 5400), (0, 5300), (800, 4700)]
        .into_iter()
        .enumerate()
        .map(|(i, (lag, service))| Sample {
            start_lag: Duration::from_micros(lag),
            service: Duration::from_micros(service),
            period: offset(i + 1) - offset(i),
            hit: false,
        })
        .collect::<Vec<_>>();
    assert_eq!(misses(&samples, false), (1, 1));
    assert_eq!(misses(&samples, true), (3, 2));
}

#[test]
fn resident_paced_rejects_delayed_credit_then_recovers() {
    assert!(alloc_guard::is_installed());
    let f = fixture(8, 1);
    let plan = f.plan(BLOCK);
    let mut graph = Graph::new(&f, &plan);
    let mut reference = f.oracle(BLOCK);
    let mut expected = (vec![0.; BLOCK], vec![0.; BLOCK]);
    let mut scratch = runtime(&f.doc, &plan).unwrap();
    let (mut ahead, mut source) = pair(&plan);
    let completed = AtomicUsize::new(0);
    // Force the critical interleaving independently of host timer precision.
    // Block 84 consumes the stale reply; 85 gets a fresh one.
    for i in 0..=86 {
        let held = withheld(&source, &completed);
        let hit = alloc_guard::assert_no_alloc(|| {
            if !held {
                source.step(&plan, &mut scratch);
            }
            reference.render_into(&mut expected.0, &mut expected.1);
            graph.block(&plan, BLOCK, Some(&mut ahead), false)
        });
        completed.store(i + 1, Ordering::Release);
        assert_eq!(held, (80..84).contains(&i), "held at block {i}");
        assert_eq!(hit, matches!(i, 1..=79 | 85..=86), "hit at block {i}");
        exact(&graph.rt.master.l, &graph.rt.master.r, &expected);
    }
}

#[test]
#[ignore = "release only; run alone, independently clocked passes at 48 kHz/256"]
// The oracle renders through interchangeable `chunks_exact_mut` channels; the
// const-generic `as_chunks_mut` rewrite would not change behaviour here, and
// this ignored timing measurement must keep its exact established shape.
#[allow(clippy::chunks_exact_to_as_chunks)]
fn resident_paced_service_cost() {
    assert!(alloc_guard::is_installed());
    for width in [8, 16, 32] {
        let f = fixture(width, 1);
        let plan = f.plan(BLOCK);
        let mut oracle = f.oracle(BLOCK);
        let mut expected = (vec![0.; BLOCK * COUNT], vec![0.; BLOCK * COUNT]);
        for (l, r) in expected
            .0
            .chunks_exact_mut(BLOCK)
            .zip(expected.1.chunks_exact_mut(BLOCK))
        {
            alloc_guard::assert_no_alloc(|| oracle.render_into(l, r));
        }
        for channel in [&expected.0, &expected.1] {
            assert!(channel.iter().any(|v| v.abs() > 0.01));
        }
        let mut modes = [Mode::Serial, Mode::Exchange, Mode::Late];
        for order in 0..2 {
            println!(
                "resident width={width} order={order} frames={} measured={}",
                BLOCK * COUNT,
                COUNT - WARM
            );
            for mode in modes {
                let [l, r] = pass(&f, &plan, mode);
                exact(&l, &r, &expected);
            }
            modes.reverse();
        }
    }
}
