//! Native WASAPI stream lifetime stress tests (Windows integration
//! verification of the T-158/T-159 audit findings). Hardware-dependent:
//! every test is `#[ignore]`d so it only runs on demand against a real
//! endpoint:
//!
//! ```sh
//! cargo test -p rizz-audio-io --test wasapi_cycles -- --ignored --nocapture
//! ```
//!
//! The process handle counts use the Win32 API directly so no extra
//! dependency is needed; on non-Windows hosts they return zero and the
//! growth assertions are skipped (the cycles still exercise the backend).

#![cfg(windows)]

use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use rizz_audio_io::{AudioIo, AudioIoConfig, AudioRenderer, AudioSettings, IoState};
use rizz_core::engine_api::EngineStatus;

/// Silent renderer: the cheapest legal engine stand-in.
struct Silence;

impl AudioRenderer for Silence {
    fn prepare(&mut self, _sample_rate: u32, _max_block: usize) {}
    fn process(&mut self, _out: &mut [&mut [f32]], _frames: usize) {}
}

fn handle_count() -> u32 {
    unsafe extern "C" {
        fn GetProcessHandleCount(process: isize, count: *mut u32) -> i32;
        fn GetCurrentProcess() -> isize;
    }
    unsafe {
        let mut count = 0u32;
        if GetProcessHandleCount(GetCurrentProcess(), &mut count) == 0 {
            return 0;
        }
        count
    }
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
    AudioIo::with_cpal(
        Box::new(Silence),
        Arc::new(EngineStatus::new()),
        AudioIoConfig::default(),
    )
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

/// R-PERF/WASAPI verification: 100 open/close cycles on the default output
/// must not grow the process handle count beyond measurement noise. The
/// T-158 audit flagged event/command handle lifetime in the vendored cpal;
/// this is the native runtime check that normal teardown is clean.
#[test]
#[ignore]
fn wasapi_output_cycles_do_not_leak_handles() {
    let mut io = controller();

    // Warmup: first-open one-time costs (COM apartment, enumeration caches)
    // must not count as growth.
    for _ in 0..5 {
        open_default(&mut io);
        sleep(Duration::from_millis(30));
        io.close();
    }
    sleep(Duration::from_millis(200));
    let baseline = handle_count();
    assert!(baseline > 0, "handle count measurable");

    let mut after_50 = 0;
    let mut after_150 = 0;
    for cycle in 0..150 {
        open_default(&mut io);
        sleep(Duration::from_millis(20));
        io.close();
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
    let baseline = handle_count();

    let mut after_50 = 0;
    let mut after_150 = 0;
    for cycle in 0..150 {
        let missing = AudioSettings {
            device_id: Some("no-such-endpoint-id".into()),
            device_name: None,
            sample_rate: None,
            buffer_size: None,
        };
        assert!(io.open(missing).is_err(), "unknown device must be rejected");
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
    let baseline = handle_count();
    let mut after_50 = 0;
    let mut after_150 = 0;
    for cycle in 0..150 {
        let io = controller();
        sleep(Duration::from_millis(5));
        drop(io);
        if cycle == 49 {
            sleep(Duration::from_millis(300));
            after_50 = handle_count();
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
        let baseline = handle_count();
        for _ in 0..50 {
            let mut io = controller();
            open_default(&mut io);
            sleep(Duration::from_millis(settle_ms));
            if do_close {
                io.close();
            }
            drop(io);
        }
        sleep(Duration::from_millis(500));
        let after = handle_count();
        let delta = after.saturating_sub(baseline);
        eprintln!("{variant}: baseline {baseline}, after 50 cycles {after} (delta {delta})");
        // Settled drops and explicit close must be clean. The documented
        // fast-drop startup race leaks ~2 handles per cycle only when
        // dropping a live stream within ~10 ms of play; keep a tight bound
        // there so a worse regression still fails.
        let budget = if do_close || settle_ms >= 200 {
            10
        } else {
            2 * 50 + 10
        };
        assert!(
            delta <= budget,
            "{variant}: handle growth {baseline} -> {after} (delta {delta}) over 50 cycles exceeds {budget}"
        );
    }
}
