//! Isolation harness for the handle-growth finding in `wasapi_cycles.rs`:
//! cycles raw vendored-cpal output streams with no rizz-audio-io controller,
//! null driver or renderer involvement. A leak here is inside vendored cpal
//! (or the OS); a clean result points at the controller layer.
//!
//! ```sh
//! cargo test -p rizz-audio-io --test wasapi_cpal_raw -- --ignored --nocapture
//! ```

#![cfg(windows)]

use std::thread::sleep;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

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

fn one_cycle(host: &cpal::Host) {
    let device = host.default_output_device().expect("default output");
    let supported = device.default_output_config().expect("default config");
    let config = supported.config();
    let stream = device
        .build_output_stream(
            config,
            |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                data.fill(0.0);
            },
            |err| {
                eprintln!("stream error: {err}");
            },
            None,
        )
        .expect("build output stream");
    stream.play().expect("play");
    sleep(Duration::from_millis(20));
    drop(stream);
}

/// One host instance reused across cycles (the controller's usage pattern).
#[test]
#[ignore]
fn cpal_raw_cycles_shared_host() {
    let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
    for _ in 0..5 {
        one_cycle(&host);
    }
    sleep(Duration::from_millis(300));
    let baseline = handle_count();
    for cycle in 0..100 {
        one_cycle(&host);
        if cycle % 25 == 24 {
            eprintln!("cycle {}: handles {}", cycle + 1, handle_count());
        }
    }
    sleep(Duration::from_millis(500));
    let after = handle_count();
    eprintln!("shared host: baseline {baseline}, after {after}");
    assert!(
        after <= baseline + 10,
        "handle growth {baseline} -> {after} over 100 raw cpal cycles"
    );
}
