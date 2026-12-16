//! Native WASAPI stream lifetime stress tests (Windows integration
//! verification of the T-158/T-159 audit findings). Hardware-dependent:
//! every test is `#[ignore]`d so it only runs on demand against a real
//! endpoint:
//!
//! ```sh
//! cargo test -p rizz-audio-io --test wasapi_cycles -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Run serially because Win32 handle counts are process-wide.

#![cfg(windows)]

use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::thread::sleep;
use std::time::{Duration, Instant};

use rizz_audio_io::{
    AudioIo, AudioIoConfig, AudioIoError, AudioRenderer, AudioSettings, CallbackTiming, IoState,
};
use rizz_core::engine_api::EngineStatus;

/// Silent renderer: the cheapest legal engine stand-in.
struct Silence;

impl AudioRenderer for Silence {
    fn prepare(&mut self, _sample_rate: u32, _max_block: usize) {}
    fn process(&mut self, _out: &mut [&mut [f32]], _frames: usize) {}
}

fn handle_count() -> u32 {
    rizz_audio_io::windows_process::handle_count().expect("GetProcessHandleCount")
}

/// Two-phase slope: a per-cycle leak separates the count measured after 50
/// cycles from the count measured after 150 cycles by far more than ±2.
fn assert_two_phase_slope(label: &str, after_50: u32, after_150: u32) {
    let delta = after_150.abs_diff(after_50);
    eprintln!(
        "{label}: handles after 50 cycles {after_50}, after 150 cycles {after_150} (delta {delta})"
    );
    assert!(
        delta <= 2,
        "{label}: handle count moved {after_50} -> {after_150} between 50 and 150 cycles (allowed ±2)"
    );
}

fn controller() -> AudioIo {
    controller_with_status(Arc::new(EngineStatus::new()))
}

fn controller_with_status(status: Arc<EngineStatus>) -> AudioIo {
    AudioIo::with_cpal(Box::new(Silence), status, AudioIoConfig::default())
        .expect("WASAPI host available")
}

fn open_default(io: &mut AudioIo) {
    io.open(AudioSettings::default())
        .expect("default output device opens");
    assert!(
        matches!(io.state(), IoState::Running { .. }),
        "stream running, got {:?}",
        io.state()
    );
}

// Counting renderer calls alone would also count the Null driver. Bind to
// this hardware generation only, and poll for faults *before* closing it.
// Never use this wait in the fast-drop or immediate recovery probes.
fn ordinary_cycle(io: &mut AudioIo, settle_ms: u64) {
    let timing = Arc::new(CallbackTiming::default());
    open_default(io);
    let start = Instant::now();
    let timeout = Duration::from_secs(5);
    while !io.try_measure(timing.clone()) {
        assert!(start.elapsed() < timeout, "could not bind output probe");
        sleep(Duration::from_millis(1));
    }
    sleep(Duration::from_millis(settle_ms));
    loop {
        io.poll();
        assert!(
            matches!(io.state(), IoState::Running { .. }) && !timing.interrupted(),
            "output failed or restarted: {:?}",
            io.state()
        );
        if timing.frames.load(Relaxed) > 0 {
            break;
        }
        assert!(
            start.elapsed() < timeout,
            "no nonempty hardware output callback"
        );
        sleep(Duration::from_millis(1));
    }
    io.close();
    // Closing deliberately interrupts the probe when Null takes over.
    let summary = timing.summary();
    assert!(!summary.null && summary.frames > 0, "{summary:?}");
}

/// R-PERF/WASAPI verification: 150 open/close cycles on the default output
/// must not grow the process handle count beyond measurement noise. The
/// T-158 audit flagged event/command handle lifetime in the vendored cpal;
/// this is the native runtime check that normal teardown is clean.
#[test]
#[ignore]
fn wasapi_output_cycles_do_not_leak_handles() {
    let status = Arc::new(EngineStatus::new());
    let mut io = controller_with_status(status.clone());

    // Warmup: first-open one-time costs (COM apartment, enumeration caches)
    // must not count as growth.
    for _ in 0..5 {
        ordinary_cycle(&mut io, 30);
    }
    sleep(Duration::from_millis(200));
    let baseline = handle_count();
    assert!(baseline > 0, "handle count measurable");

    let mut after_50 = 0;
    let mut after_150 = 0;
    for cycle in 0..150 {
        ordinary_cycle(&mut io, 20);
        if cycle == 49 {
            sleep(Duration::from_millis(300));
            io.poll();
            after_50 = handle_count();
            eprintln!("cycle 50: handles {after_50} (baseline {baseline})");
        } else if cycle == 149 {
            sleep(Duration::from_millis(300));
            io.poll();
            after_150 = handle_count();
        } else if cycle % 25 == 24 {
            io.poll();
            let now = handle_count();
            eprintln!("cycle {}: handles {now} (baseline {baseline})", cycle + 1);
        }
    }
    assert_two_phase_slope("output open/close", after_50, after_150);
    drop(io);
    let observed = status.snapshot();
    eprintln!(
        "output warmup + measured cycles: xruns={}",
        observed.xrun_count
    );
    assert!(!observed.fault_reset, "output renderer fault");
}

/// Rejected device configurations must fail cleanly every time, without
/// leaking handles or wedging the controller (the error paths return
/// acquired packets per the T-159 fixes).
#[test]
#[ignore]
fn wasapi_rejected_open_cycles_stay_clean() {
    let mut io = controller();

    open_default(&mut io);
    io.close();
    sleep(Duration::from_millis(200));
    let mut after_50 = 0;
    let mut after_150 = 0;
    for cycle in 0..150 {
        let missing = AudioSettings {
            device_id: Some("no-such-endpoint-id".into()),
            device_name: None,
            sample_rate: None,
            buffer_size: None,
        };
        assert!(
            matches!(io.open(missing), Err(AudioIoError::DeviceNotFound(id)) if id == "no-such-endpoint-id"),
            "expected missing endpoint rejection"
        );
        assert!(
            matches!(io.state(), IoState::Lost { .. }),
            "rejected open enters Lost, got {:?}",
            io.state()
        );
        // Recovery path every iteration: the controller must come back.
        open_default(&mut io);
        io.close();
        if cycle == 49 {
            sleep(Duration::from_millis(300));
            io.poll();
            after_50 = handle_count();
            eprintln!("rejected open/recovery: cycle 50 handles {after_50}");
        } else if cycle == 149 {
            sleep(Duration::from_millis(300));
            io.poll();
            after_150 = handle_count();
        }
    }
    assert_two_phase_slope("rejected open/recovery", after_50, after_150);
}

/// Controller create/drop with no device stream at all: isolates the null
/// driver, host and enumeration lifetime from stream teardown.
#[test]
#[ignore]
fn controller_create_drop_cycles_are_clean() {
    sleep(Duration::from_millis(200));
    let mut after_50 = 0;
    let mut after_150 = 0;
    for cycle in 0..150 {
        let io = controller();
        sleep(Duration::from_millis(5));
        drop(io);
        if cycle == 49 {
            sleep(Duration::from_millis(300));
            after_50 = handle_count();
            eprintln!("controller create/drop: cycle 50 handles {after_50}");
        } else if cycle == 149 {
            sleep(Duration::from_millis(300));
            after_150 = handle_count();
        }
    }
    assert_two_phase_slope("controller create/drop", after_50, after_150);
}

/// Bisect variants of the drop-without-close path: `close` is the control
/// (explicit teardown), `drop_playing` drops with the stream live, and
/// `drop_settled` adds startup settle time before the drop.
#[test]
#[ignore]
fn wasapi_drop_without_close_is_clean() {
    for (variant, settle_ms, do_close) in [
        ("drop_playing", 10, false),
        ("drop_settled", 200, false),
        ("close_control", 10, true),
    ] {
        sleep(Duration::from_millis(200));
        let mut after_50 = 0;
        for cycle in 1..=150 {
            let mut io = controller();
            open_default(&mut io);
            sleep(Duration::from_millis(settle_ms));
            if do_close {
                io.close();
            }
            drop(io);
            if cycle == 50 {
                sleep(Duration::from_millis(500));
                after_50 = handle_count();
                eprintln!("{variant}: cycle 50 handles {after_50}");
            }
        }
        sleep(Duration::from_millis(500));
        // The known fast-drop startup race must fail the same gate as close.
        assert_two_phase_slope(variant, after_50, handle_count());
    }
}
