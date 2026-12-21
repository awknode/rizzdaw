//! Instance lifecycle, processing, parameters, latency, state, host requests,
//! and the RT allocation guard (R-PLUG-02..06, R-ENG-05, R-RT-01).

mod common;

use common::alloc_guard::{assert_no_alloc, count_allocs};
use common::{Variant, plugin_path};
use rizz_core::plugin_api::{
    HostRequests, ParamEvent, PluginError, PluginInstance, PluginParamChange, PluginProcessor,
};
use rizz_plugin_clap::ClapInstance;
use rizz_test_plugin::{
    Action, EMITTED_GAIN, PARAM_ACTION, PARAM_COUNTER, PARAM_GAIN, PARAM_LATENCY, PLUGIN_ID,
    decode_state,
};

#[global_allocator]
static ALLOC: common::alloc_guard::CountingAlloc = common::alloc_guard::CountingAlloc;

const SR: u32 = 48_000;
const BLOCK: usize = 256;

fn new_instance() -> ClapInstance {
    ClapInstance::load(&plugin_path(Variant::Normal), PLUGIN_ID).expect("instantiate")
}

/// Deterministic test signal in [-1, 1].
fn signal(frames: usize, seed: f32) -> Vec<f32> {
    (0..frames)
        .map(|i| (i as f32 * 0.0173 + seed).sin() * 0.9)
        .collect()
}

/// Processes one block through `p` and returns the output (allocates only
/// outside the guarded section).
fn run(
    p: &mut dyn PluginProcessor,
    l: &[f32],
    r: &[f32],
    events: &[ParamEvent],
) -> (Vec<f32>, Vec<f32>) {
    let frames = l.len();
    let mut ol = vec![f32::NAN; frames];
    let mut or = vec![f32::NAN; frames];
    {
        let mut outs: [&mut [f32]; 2] = [&mut ol, &mut or];
        let ins: [&[f32]; 2] = [l, r];
        assert_no_alloc(|| p.process(&ins, &mut outs, frames, events));
    }
    (ol, or)
}

fn assert_close(actual: &[f32], expected: &[f32], tol: f32) {
    assert_eq!(actual.len(), expected.len());
    for (i, (a, e)) in actual.iter().zip(expected).enumerate() {
        assert!((a - e).abs() <= tol, "sample {i}: {a} vs {e}");
    }
}

fn poll(inst: &mut ClapInstance) -> HostRequests {
    inst.poll_main_thread()
}

#[test]
fn alloc_guard_detects_allocations() {
    assert_eq!(
        count_allocs(|| drop(std::hint::black_box(vec![1u8; 16]))),
        2
    );
    assert_eq!(count_allocs(|| ()), 0);
    let r =
        std::panic::catch_unwind(|| assert_no_alloc(|| drop(std::hint::black_box(Box::new(5)))))
            .is_err();
    assert!(r, "guard must panic on allocation");
}

#[test]
fn params_are_listed_with_text() {
    let inst = new_instance();
    let params = inst.params();
    let ids: Vec<u32> = params.iter().map(|p| p.id).collect();
    assert_eq!(
        ids,
        vec![PARAM_GAIN, PARAM_LATENCY, PARAM_ACTION, PARAM_COUNTER]
    );
    let gain = &params[0];
    assert_eq!(gain.name, "Gain");
    assert_eq!((gain.min, gain.max, gain.default), (0.0, 2.0, 1.0));
    assert!(!gain.is_stepped && !gain.is_read_only);
    assert!(params[3].is_read_only && params[3].is_stepped);
    assert_eq!(inst.param_value(PARAM_GAIN), Some(1.0));
    assert_eq!(
        inst.param_value_text(PARAM_GAIN, 0.5).as_deref(),
        Some("0.500 x")
    );
    assert_eq!(inst.param_value(9999), None);
    // The test plugin offers Win32 and X11 (no Wayland). Headless Linux
    // keeps the same parameter list and falls back to generic controls.
    let x11 =
        cfg!(target_os = "linux") && std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
    assert_eq!(inst.has_editor(), cfg!(windows) || x11);
}

#[test]
fn invalid_param_ids_are_safe_inactive_active_and_in_guarded_block_events() {
    let mut inst = new_instance();
    assert_eq!(inst.param_value(u32::MAX), None);
    assert_eq!(inst.param_value_text(u32::MAX, 1.0), None);
    inst.set_param(u32::MAX, 0.0);
    inst.activate(SR, BLOCK as u32).unwrap();
    let mut processor = inst.audio_processor().unwrap();
    inst.set_param(u32::MAX, 0.0);
    inst.set_param(PARAM_GAIN, 0.5);
    let invalid = ParamEvent {
        param_id: u32::MAX,
        value: 0.0,
        sample_offset: 0,
    };
    let (left, right) = run(&mut *processor, &[1.0], &[1.0], &[invalid]);
    assert_eq!((left[0], right[0]), (0.5, 0.5));
    assert_eq!(
        inst.processor_stats()
            .dropped_input_events
            .load(std::sync::atomic::Ordering::Relaxed),
        1
    );
}

#[test]
fn gain_half_scales_output_by_half() {
    let mut inst = new_instance();
    // Set while inactive: delivered through params.flush on the main thread.
    inst.set_param(PARAM_GAIN, 0.5);
    assert_eq!(inst.param_value(PARAM_GAIN), Some(0.5));
    inst.activate(SR, BLOCK as u32).unwrap();
    assert!(matches!(
        inst.activate(SR, BLOCK as u32),
        Err(PluginError::AlreadyActivated)
    ));
    let mut p = inst.audio_processor().unwrap();
    assert!(matches!(
        inst.audio_processor(),
        Err(PluginError::ProcessorTaken)
    ));

    let (l, r) = (signal(BLOCK, 0.0), signal(BLOCK, 1.3));
    for _ in 0..3 {
        let (ol, or) = run(p.as_mut(), &l, &r, &[]);
        let el: Vec<f32> = l.iter().map(|x| x * 0.5).collect();
        let er: Vec<f32> = r.iter().map(|x| x * 0.5).collect();
        assert_close(&ol, &el, 1e-6);
        assert_close(&or, &er, 1e-6);
    }

    // Host change while active: applied at sample offset 0 of the next block.
    inst.set_param(PARAM_GAIN, 0.25);
    let (ol, _) = run(p.as_mut(), &l, &r, &[]);
    assert_close(&ol, &l.iter().map(|x| x * 0.25).collect::<Vec<_>>(), 1e-6);
    assert_eq!(inst.param_value(PARAM_GAIN), Some(0.25));

    // Sample-accurate block event at offset 100.
    let ev = [ParamEvent {
        sample_offset: 100,
        param_id: PARAM_GAIN,
        value: 1.0,
    }];
    let (ol, _) = run(p.as_mut(), &l, &r, &ev);
    assert_close(
        &ol[..100],
        &l[..100].iter().map(|x| x * 0.25).collect::<Vec<_>>(),
        1e-6,
    );
    assert_close(&ol[100..], &l[100..], 1e-6);

    // A block longer than max_block is processed in chunks.
    let (l2, r2) = (signal(BLOCK * 2 + 17, 0.4), signal(BLOCK * 2 + 17, 2.0));
    inst.set_param(PARAM_GAIN, 0.5);
    let (ol, or) = run(p.as_mut(), &l2, &r2, &[]);
    assert_close(&ol, &l2.iter().map(|x| x * 0.5).collect::<Vec<_>>(), 1e-6);
    assert_close(&or, &r2.iter().map(|x| x * 0.5).collect::<Vec<_>>(), 1e-6);

    assert_eq!(
        inst.processor_stats()
            .errors
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );
    drop(p);
    inst.deactivate();
    assert!(!inst.is_active());
    // Re-activation works.
    inst.activate(SR, BLOCK as u32).unwrap();
    let mut p = inst.audio_processor().unwrap();
    let (ol, _) = run(p.as_mut(), &l, &r, &[]);
    assert_close(&ol, &l.iter().map(|x| x * 0.5).collect::<Vec<_>>(), 1e-6);
    drop(p);
    inst.deactivate();
}

#[test]
fn latency_is_reported_and_applied() {
    let mut inst = new_instance();
    inst.set_param(PARAM_LATENCY, 64.0);
    let req = poll(&mut inst);
    assert!(req.latency_changed, "{req:?}");
    inst.activate(SR, BLOCK as u32).unwrap();
    assert_eq!(inst.latency_samples(), 64);

    // R-ENG-05: an impulse at sample 0 comes out at sample 64.
    let mut p = inst.audio_processor().unwrap();
    let mut l = vec![0.0f32; BLOCK];
    l[0] = 1.0;
    let r = l.clone();
    let (ol, or) = run(p.as_mut(), &l, &r, &[]);
    for (i, (a, b)) in ol.iter().zip(&or).enumerate() {
        let expected = if i == 64 { 1.0 } else { 0.0 };
        assert!(
            (a - expected).abs() <= 1e-6 && (b - expected).abs() <= 1e-6,
            "{i}"
        );
    }

    // Changing the latency while active asks for a restart; the new latency
    // applies on re-activation, which reports `latency_changed`.
    inst.set_param(PARAM_LATENCY, 128.0);
    let zeros = vec![0.0f32; BLOCK];
    let _ = run(p.as_mut(), &zeros, &zeros, &[]);
    let req = poll(&mut inst);
    assert!(req.restart, "{req:?}");
    assert_eq!(inst.latency_samples(), 64);
    drop(p);
    inst.deactivate();
    assert_eq!(inst.latency_samples(), 64, "cached while inactive");
    inst.activate(SR, BLOCK as u32).unwrap();
    assert_eq!(inst.latency_samples(), 128);
    assert!(poll(&mut inst).latency_changed);
    inst.deactivate();
}

#[test]
fn state_round_trips_with_counter() {
    let mut a = new_instance();
    a.set_param(PARAM_GAIN, 0.75);
    a.activate(SR, BLOCK as u32).unwrap();
    let mut p = a.audio_processor().unwrap();
    let z = vec![0.0f32; BLOCK];
    for _ in 0..3 {
        let _ = run(p.as_mut(), &z, &z, &[]);
    }
    assert_eq!(a.param_value(PARAM_COUNTER), Some(3.0));
    let blob = a.save_state().unwrap();
    let decoded = decode_state(&blob).expect("valid blob");
    assert_eq!(decoded.counter, 3);
    assert_eq!(decoded.gain, 0.75);
    drop(p);
    a.deactivate();

    // R-PLUG-04: restored before activation into a fresh instance.
    let mut b = new_instance();
    assert_eq!(b.param_value(PARAM_COUNTER), Some(0.0));
    b.load_state(&blob).unwrap();
    assert_eq!(b.param_value(PARAM_COUNTER), Some(3.0));
    assert_eq!(b.param_value(PARAM_GAIN), Some(0.75));
    assert_eq!(b.save_state().unwrap(), blob, "blob survives a re-save");
    assert!(matches!(
        b.load_state(b"garbage"),
        Err(PluginError::State(_))
    ));
}

type RequestCheck = fn(&HostRequests) -> bool;

#[test]
fn host_requests_are_surfaced() {
    let mut inst = new_instance();
    assert!(poll(&mut inst).is_empty());
    let cases: [(Action, RequestCheck); 5] = [
        (Action::RequestRestart, |r| r.restart),
        (Action::RequestProcess, |r| r.process),
        (Action::LatencyChanged, |r| r.latency_changed),
        (Action::ParamsRescan, |r| r.params_rescan),
        (Action::MarkStateDirty, |r| r.state_dirty),
    ];
    // Inactive: via params.flush on the main thread.
    for (action, check) in cases {
        inst.set_param(PARAM_ACTION, f64::from(action as u32));
        let req = poll(&mut inst);
        assert!(check(&req), "{action:?} -> {req:?}");
        assert!(poll(&mut inst).is_empty(), "requests are cleared once read");
    }
    // Active: via the audio thread (process), serviced on the next poll.
    inst.activate(SR, BLOCK as u32).unwrap();
    let mut p = inst.audio_processor().unwrap();
    let z = vec![0.0f32; BLOCK];
    for (action, check) in cases {
        inst.set_param(PARAM_ACTION, f64::from(action as u32));
        let _ = run(p.as_mut(), &z, &z, &[]);
        let req = poll(&mut inst);
        assert!(check(&req), "active {action:?} -> {req:?}");
    }
    drop(p);
    inst.deactivate();
}

#[test]
fn plugin_initiated_param_changes_reach_the_host() {
    let expected = vec![
        PluginParamChange::GestureBegin(PARAM_GAIN),
        PluginParamChange::Value(PARAM_GAIN, EMITTED_GAIN),
        PluginParamChange::GestureEnd(PARAM_GAIN),
    ];
    let mut inst = new_instance();
    // Inactive (flush output events).
    inst.set_param(PARAM_ACTION, f64::from(Action::EmitGainChange as u32));
    let _ = poll(&mut inst);
    assert_eq!(inst.take_param_changes(), expected);
    assert!(inst.take_param_changes().is_empty());

    // Active (process output events through the RT queue).
    inst.set_param(PARAM_GAIN, 1.0);
    inst.activate(SR, BLOCK as u32).unwrap();
    let mut p = inst.audio_processor().unwrap();
    let z = vec![0.0f32; BLOCK];
    let ev = [ParamEvent {
        sample_offset: 10,
        param_id: PARAM_ACTION,
        value: f64::from(Action::EmitGainChange as u32),
    }];
    let _ = run(p.as_mut(), &z, &z, &ev);
    let _ = poll(&mut inst);
    assert_eq!(inst.take_param_changes(), expected);
    assert_eq!(inst.param_value(PARAM_GAIN), Some(EMITTED_GAIN));
    drop(p);
    inst.deactivate();
}

#[test]
fn deactivate_waits_for_the_processor() {
    let mut inst = new_instance();
    inst.activate(SR, BLOCK as u32).unwrap();
    let p = inst.audio_processor().unwrap();
    // Processor still alive (e.g. still in a plan): deactivation is deferred.
    inst.deactivate();
    assert!(inst.is_active());
    // The processor is dropped off the audio thread (collector).
    std::thread::spawn(move || drop(p)).join().unwrap();
    let _ = poll(&mut inst);
    assert!(!inst.is_active());
}

#[cfg(windows)]
#[test]
fn editor_opens_and_closes_without_leaking_windows() {
    use rizz_core::plugin_api::EditorParent;
    use rizz_plugin_clap::editor::{is_window, pump_messages, request_close};

    let mut inst = new_instance();
    assert!(inst.has_editor());

    // Close via the API.
    inst.open_editor(EditorParent::floating("Drums — RizzDAW Test Plugin"))
        .unwrap();
    let hwnd = inst.editor_window_handle().expect("host window");
    assert!(is_window(hwnd));
    pump_messages();
    inst.close_editor();
    assert!(!inst.is_editor_open());
    assert!(!is_window(hwnd), "host window destroyed");

    // Close via the window's close button (WM_CLOSE) + poll.
    inst.open_editor(EditorParent::floating("Drums — RizzDAW Test Plugin"))
        .unwrap();
    let hwnd = inst.editor_window_handle().unwrap();
    request_close(hwnd);
    pump_messages();
    let _ = poll(&mut inst);
    assert!(!inst.is_editor_open());
    assert!(!is_window(hwnd));

    // Dropping the instance with an open editor cleans up too.
    inst.open_editor(EditorParent::floating("x")).unwrap();
    let hwnd = inst.editor_window_handle().unwrap();
    drop(inst);
    assert!(!is_window(hwnd));
}
