//! Unattended measurement. The regular backend and live engine own playback;
//! all sampling, counters-to-JSON conversion and disk access stay off RT.
use super::*;
use rizz_audio_io::{CallbackTiming, FRAME_BIN_MAX};
use rizz_core::Ticks;
use rizz_engine::NoPlugins;
use rizz_media::{ImportOptions, import_blocking};
use rizz_persist::paths::{MediaLocation, resolve_media};
use serde_json::json;
use std::{ffi::OsString, path::PathBuf, sync::atomic::Ordering::Relaxed, thread};

type ResultOf<T> = Result<T, Box<dyn std::error::Error>>;

struct Sample {
    memory_bytes: u64,
    handles: u64,
}
#[cfg(target_os = "linux")]
const PROCESS_METRICS: (&str, &str, &str) = ("linux", "rss", "open_fds");
#[cfg(windows)]
const PROCESS_METRICS: (&str, &str, &str) = ("windows", "PrivateUsage", "process_handles");
#[cfg(not(any(windows, target_os = "linux")))]
const PROCESS_METRICS: (&str, &str, &str) = ("unsupported", "none", "none");

#[cfg(target_os = "linux")]
fn process_snapshot() -> ResultOf<Sample> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    let kb = status
        .lines()
        .find_map(|s| s.strip_prefix("VmRSS:"))
        .and_then(|s| s.split_whitespace().next())
        .ok_or("No VmRSS")?;
    // Exclude the directory descriptor opened by read_dir itself.
    let handles = std::fs::read_dir("/proc/self/fd")?
        .count()
        .saturating_sub(1);
    Ok(Sample {
        memory_bytes: kb.parse::<u64>()? * 1024,
        handles: handles as u64,
    })
}

#[cfg(windows)]
fn process_snapshot() -> ResultOf<Sample> {
    // PROCESS_MEMORY_COUNTERS_EX (psapi.h): cb, PageFaultCount, then nine SIZE_Ts.
    #[repr(C)]
    struct Counters {
        size: u32,
        faults: u32,
        peak: usize,
        working: usize,
        rest: [usize; 7],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            out: *mut Counters,
            size: u32,
        ) -> i32;
        fn GetProcessHandleCount(process: *mut std::ffi::c_void, count: *mut u32) -> i32;
    }
    let size = std::mem::size_of::<Counters>() as u32;
    let mut c = Counters {
        size,
        faults: 0,
        peak: 0,
        working: 0,
        rest: [0; 7],
    };
    let mut handles = 0u32;
    // SAFETY: the pseudo-handle is valid for these calls; c has the documented
    // C layout, matching size, and exclusive access until the function returns.
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size) } == 0
        || unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut handles) } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(Sample {
        memory_bytes: c.rest[6] as u64,
        handles: u64::from(handles),
    })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn process_snapshot() -> ResultOf<Sample> {
    Err("Process sampling requires Windows or Linux".into())
}
struct Options {
    project: PathBuf,
    report: PathBuf,
    duration: Duration,
    rate: u32,
    buffer: u32,
    device: String,
    null: bool,
}

fn parse(mut args: impl Iterator<Item = OsString>) -> ResultOf<Options> {
    let project = PathBuf::from(args.next().ok_or("Expected project after --soak")?);
    let (mut rate, mut buffer, mut minutes) = (48000, 256, 10.0_f64);
    let (mut device, mut null) = (String::from("default"), false);
    let (mut report, mut report_to) = (None, None);
    while let Some(flag) = args.next() {
        if flag == "--null-audio" {
            null = true;
            continue;
        }
        let v = args.next().ok_or("Missing soak option value")?;
        if flag == "--report" {
            report = Some(PathBuf::from(v));
            continue;
        }
        if flag == "--report-to" {
            report_to = Some(PathBuf::from(v));
            continue;
        }
        let v = v.to_str().ok_or("Invalid option value")?;
        match flag.to_str() {
            Some("--rate") => rate = v.parse()?,
            Some("--buffer") => buffer = v.parse()?,
            Some("--minutes") => minutes = v.parse()?,
            Some("--device") => device = v.into(),
            _ => return Err(format!("Invalid soak flag: {flag:?}").into()),
        }
    }
    if !(0.01..=1440.).contains(&minutes)
        || !matches!(rate, 44100 | 48000)
        || !(64..=2048).contains(&buffer)
        || (null && device != "default")
    {
        return Err("Use 0.01–1440 minutes, 44100/48000 Hz, 64–2048 frames, and one output".into());
    }
    let report = match (report, report_to) {
        (Some(_), Some(_)) => return Err("Use only one of --report or --report-to".into()),
        (Some(path), None) | (None, Some(path)) => path,
        (None, None) => return Err("Missing --report or --report-to".into()),
    };
    Ok(Options {
        project,
        report,
        duration: Duration::from_secs_f64(minutes * 60.),
        rate,
        buffer,
        device,
        null,
    })
}

#[derive(Clone, Copy)]
struct Counters {
    backend: u64,
    engine: u64,
    missed_plans: u64,
    master_clips: u64,
}

impl Counters {
    fn read(backend: &EngineStatus, engine: &EngineStatus) -> Self {
        let status = engine.snapshot();
        Self {
            backend: backend.snapshot().xrun_count,
            engine: status.xrun_count,
            missed_plans: status.missed_plan_count,
            master_clips: status.master_clip_count,
        }
    }

    fn since(self, start: Self) -> Self {
        Self {
            backend: self.backend.saturating_sub(start.backend),
            engine: self.engine.saturating_sub(start.engine),
            missed_plans: self.missed_plans.saturating_sub(start.missed_plans),
            master_clips: self.master_clips.saturating_sub(start.master_clips),
        }
    }

    // Compatibility with the combined status history. Sources can overlap;
    // this is a count of counter increments, not distinct audible dropouts.
    fn legacy_xruns(self) -> u64 {
        self.backend.saturating_add(self.engine)
    }
}

pub fn run(args: impl Iterator<Item = OsString>) -> ResultOf<()> {
    let o = parse(args)?;
    if o.report.try_exists()? {
        return Err("Report already exists".into());
    }
    let doc = crate::project::load(&o.project)?.document;
    let end = doc
        .tracks()
        .iter()
        .flat_map(|t| t.clips())
        .map(|c| c.end())
        .max()
        .filter(|t| t.0 > 0)
        .ok_or("Empty project")?;
    if crate::plugins::slots(&doc).any(|s| matches!(s.kind(), rizz_core::DeviceKind::Clap { .. })) {
        return Err("Soak accepts native projects only".into());
    }
    let settings = AudioSettings {
        device_id: None,
        device_name: (o.device != "default").then(|| o.device.clone()),
        sample_rate: Some(o.rate),
        buffer_size: Some(o.buffer),
    };
    let mut audio = Audio::new(o.null, &settings)?;
    audio.poll(&doc)?;
    let (name, channels, sample) = match audio.io.state() {
        IoState::Null if o.null => ("null".to_string(), 2, "F32".to_string()),
        IoState::Running {
            device_name,
            format,
            ..
        } => (
            device_name.clone(),
            format.channels,
            format!("{:?}", format.sample_format),
        ),
        s => return Err(format!("No running device: {s:?}").into()),
    };
    let rate = audio.rate();
    let ids = rizzdaw_cli::export_media_ids(&doc);
    for m in doc.media().values().filter(|m| ids.contains(&m.id())) {
        let path = match resolve_media(m, Some(&o.project)) {
            MediaLocation::Relative(p) | MediaLocation::Absolute(p) => p,
            MediaLocation::Missing => return Err(format!("Missing media {}", m.id()).into()),
        };
        let output = import_blocking(
            &path,
            &ImportOptions {
                media_id: Some(m.id()),
                engine_rate: Some(rate),
                peaks: None,
                cache: Some(audio.cache.clone()),
            },
        )?;
        if output.content_hash != *m.content_hash() {
            return Err(format!("Changed media {}", m.id()).into());
        }
    }
    let plan = compile(
        &doc,
        &MediaCacheProvider::new(audio.cache.clone()),
        &DspProcessorFactory::new(),
        &NoPlugins,
        audio.config,
    )
    .map_err(|e| format!("Compile: {:?}", e.errors))?;
    for w in &plan.report().warnings {
        eprintln!("{}", w.message);
    }
    audio
        .handle
        .submit_plan(Arc::new(plan))
        .map_err(|e| format!("Plan: {e:?}"))?;
    for cmd in [
        TransportCmd::SetLoop(Some((Ticks(0), end)), true),
        TransportCmd::Play,
    ] {
        audio
            .handle
            .transport(cmd)
            .map_err(|e| format!("Transport: {e:?}"))?;
    }
    let timing = Arc::new(CallbackTiming::default());
    let backend = audio.backend_status.clone();
    let engine = audio.handle.status().clone();
    let wait = Instant::now();
    let baseline = loop {
        if audio.status().playing
            && let Some(counters) = audio
                .io
                .try_measure_with_baseline(timing.clone(), || Counters::read(&backend, &engine))
        {
            break counters;
        }
        if wait.elapsed() > Duration::from_secs(5) {
            return Err("Playback startup timed out".into());
        }
        thread::sleep(Duration::from_millis(2));
    };
    let start = Instant::now();
    let mut previous = 0;
    let mut xruns = Vec::new();
    let mut metrics = Vec::new();
    let mut next_sample = Duration::ZERO;
    let mut last_frame = 0;
    let mut last_change = start;
    loop {
        audio.io.poll();
        while audio.handle.pop_meter().is_some() {}
        let status = audio.status();
        let elapsed = start.elapsed();
        let frames = timing.frames.load(Relaxed);
        if frames != last_frame {
            last_frame = frames;
            last_change = Instant::now();
        }
        if status.fault_reset
            || !status.playing
            || timing.interrupted()
            || last_change.elapsed() > Duration::from_secs(3)
            // A default-device switch can complete in one poll, leaving a
            // running stream at the same rate but a different physical device.
            || audio.io.try_event().is_some()
            || (!o.null && !matches!(audio.io.state(), IoState::Running { .. }))
            || audio.replacements.try_recv().is_ok()
        {
            return Err("Soak interrupted: stream, format or engine changed".into());
        }
        let count = Counters::read(&backend, &engine)
            .since(baseline)
            .legacy_xruns();
        if count > previous {
            xruns.push((elapsed.as_millis(), count - previous));
            previous = count;
        }
        if elapsed >= next_sample || elapsed >= o.duration {
            let sample = process_snapshot()?;
            metrics.push(json!({"elapsed_ms": elapsed.as_millis(),
                "memory_bytes": sample.memory_bytes, "handles": sample.handles}));
            next_sample += Duration::from_secs(10);
        }
        if elapsed >= o.duration {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let elapsed = start.elapsed();
    drop(audio);
    // Include any callback in flight during the final control poll.
    let delta = Counters::read(&backend, &engine).since(baseline);
    let count = delta.legacy_xruns();
    if count > previous {
        xruns.push((elapsed.as_millis(), count - previous));
    }
    let summary = timing.summary();
    if summary.interrupted
        || summary.rate != rate
        || summary.null != o.null
        || engine.snapshot().fault_reset
        || backend.snapshot().fault_reset
    {
        return Err("Soak interrupted: invalid final stream or engine state".into());
    }
    let load = summary.mean_load_percent().ok_or("No callbacks")?;
    let bins: Vec<_> = timing
        .histogram_us
        .iter()
        .enumerate()
        .map(|(i, n)| (i, n.load(Relaxed)))
        .filter(|(_, n)| *n > 0)
        .collect();
    let mut report = json!({"project":o.project,"elapsed_s":elapsed.as_secs_f64(),"frames":summary.frames,
        "requested":{"rate":o.rate,"buffer":o.buffer,"device":o.device},
        "actual":{"rate":rate,"buffer":timing.last_frames.load(Relaxed),"device":name,"channels":channels,"sample_format":sample,
            "null":summary.null,"format_generation":summary.generation,"fixed_buffer":summary.fixed_size()},
        "callback_frames":{"count":summary.callbacks,"skipped":summary.skipped,"bins":summary.bins,"min":summary.min,"max":summary.max,
            "overflow":summary.overflow,"max_exact_bin":FRAME_BIN_MAX},
        "callback_us":{"p50":timing.percentile_us(50),"p95":timing.percentile_us(95),"p99":timing.percentile_us(99),"max":timing.max_ns.load(Relaxed) as f64/1000.,"bins":bins},
        "engine_load_percent":load,"service_ns":summary.service_ns,"audio_duration_s":summary.frames as f64 / f64::from(rate),
        "counter_deltas":{"backend_xruns":delta.backend,"engine_xruns":delta.engine,
            "bridge_deadline_misses":summary.deadline_misses,"missed_plans":delta.missed_plans,"master_clips":delta.master_clips},
        "xrun_count_scope":"backend + engine counter increments; sources may overlap; not distinct dropouts",
        "xrun_count":count,"xruns_ms_delta":xruns,
        "process_metrics":{"platform":PROCESS_METRICS.0,"memory_metric":PROCESS_METRICS.1,
            "handle_metric":PROCESS_METRICS.2,"interval_ms":10000,"samples":metrics}});
    if let Some(resets) = timing.null_timer_resets() {
        report["null_timer_resets"] = json!({
            "scope": "measured render slots only; excludes skipped slots",
            "after_sleep": {"count": resets.after_sleep_count, "discarded_ns": resets.after_sleep_ns},
            "immediate": {"count": resets.immediate_count, "discarded_ns": resets.immediate_ns},
        });
    }
    if let Some(parent) = o.report.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::File::create_new(o.report)?;
    serde_json::to_writer_pretty(&file, &report)?;
    file.sync_all()?;
    Ok(())
}

#[test]
fn counter_deltas_exclude_startup_and_keep_sources_separate() {
    let backend = EngineStatus::new();
    let engine = EngineStatus::new();
    backend.add_xrun();
    engine.add_missed_plan();
    let baseline = Counters::read(&backend, &engine);
    backend.add_xrun();
    engine.add_xrun();
    engine.add_xrun();
    engine.add_master_clips(7);
    let delta = Counters::read(&backend, &engine).since(baseline);
    assert_eq!((delta.backend, delta.engine), (1, 2));
    assert_eq!(delta.legacy_xruns(), 3);
    assert_eq!((delta.missed_plans, delta.master_clips), (0, 7));
}

#[test]
fn bounded_measurements() {
    let options = |s: &str| parse(s.split_whitespace().map(OsString::from));
    assert!(options("file --report new --minutes NaN").is_err());
    assert!(options("file --report new --device wrong --null-audio").is_err());
    let run = options("file --report new --minutes 60").unwrap();
    assert_eq!(run.duration.as_secs(), 3600);
    let to = options("file --report-to docs/evidence/soak/run.json").unwrap();
    assert_eq!(to.report, PathBuf::from("docs/evidence/soak/run.json"));
    assert!(options("file --report a --report-to b").is_err());
}
