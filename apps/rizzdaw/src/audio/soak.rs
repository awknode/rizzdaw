//! Unattended measurement. The regular backend and live engine own playback;
//! all sampling, counters-to-JSON conversion and disk access stay off RT.
use super::*;
use rizz_audio_io::CallbackTiming;
use rizz_core::Ticks;
use rizz_engine::NoPlugins;
use rizz_media::{ImportOptions, import_blocking};
use rizz_persist::paths::{MediaLocation, resolve_media};
use serde_json::json;
use std::{ffi::OsString, path::PathBuf, sync::atomic::Ordering::Relaxed, thread};

type ResultOf<T> = Result<T, Box<dyn std::error::Error>>;

#[cfg(target_os = "linux")]
fn rss() -> ResultOf<u64> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    let kb = status
        .lines()
        .find_map(|s| s.strip_prefix("VmRSS:"))
        .and_then(|s| s.split_whitespace().next())
        .ok_or("No VmRSS")?;
    Ok(kb.parse::<u64>()? * 1024)
}

#[cfg(windows)]
fn rss() -> ResultOf<u64> {
    // PROCESS_MEMORY_COUNTERS (psapi.h): cb, PageFaultCount, then eight SIZE_Ts.
    #[repr(C)]
    struct Counters {
        size: u32,
        faults: u32,
        peak: usize,
        working: usize,
        rest: [usize; 6],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            out: *mut Counters,
            size: u32,
        ) -> i32;
    }
    let size = std::mem::size_of::<Counters>() as u32;
    let mut c = Counters {
        size,
        faults: 0,
        peak: 0,
        working: 0,
        rest: [0; 6],
    };
    // SAFETY: the pseudo-handle is valid for this call; c has the documented
    // C layout, matching size, and exclusive access until the function returns.
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(c.working as u64)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn rss() -> ResultOf<u64> {
    Err("Memory sampling requires Windows or Linux".into())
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
    let (mut device, mut null, mut report) = (String::from("default"), false, None);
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
    Ok(Options {
        project,
        report: report.ok_or("Missing --report")?,
        duration: Duration::from_secs_f64(minutes * 60.),
        rate,
        buffer,
        device,
        null,
    })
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
    let wait = Instant::now();
    while !audio.status().playing || !audio.io.try_measure(timing.clone()) {
        if wait.elapsed() > Duration::from_secs(5) {
            return Err("Playback startup timed out".into());
        }
        thread::sleep(Duration::from_millis(2));
    }
    let start = Instant::now();
    let baseline = audio.status().xrun_count;
    let mut previous = baseline;
    let mut xruns = Vec::new();
    let mut memory = Vec::new();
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
            || last_change.elapsed() > Duration::from_secs(3)
            // A default-device switch can complete in one poll, leaving a
            // running stream at the same rate but a different physical device.
            || audio.io.try_event().is_some()
            || (!o.null && !matches!(audio.io.state(), IoState::Running { .. }))
            || audio.replacements.try_recv().is_ok()
        {
            return Err("Soak interrupted: stream, format or engine changed".into());
        }
        if status.xrun_count != previous {
            xruns.push((
                elapsed.as_millis(),
                status.xrun_count.saturating_sub(previous),
            ));
            previous = status.xrun_count;
        }
        if elapsed >= next_sample || elapsed >= o.duration {
            memory.push((elapsed.as_millis(), rss()?));
            next_sample += Duration::from_secs(10);
        }
        if elapsed >= o.duration {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let elapsed = start.elapsed();
    drop(audio);
    let frames = timing.frames.load(Relaxed);
    if frames == 0 {
        return Err("No callbacks".into());
    }
    let bins: Vec<_> = timing
        .histogram_us
        .iter()
        .enumerate()
        .map(|(i, n)| (i, n.load(Relaxed)))
        .filter(|(_, n)| *n > 0)
        .collect();
    let report = json!({"project":o.project,"elapsed_s":elapsed.as_secs_f64(),"frames":frames,
        "requested":{"rate":o.rate,"buffer":o.buffer,"device":o.device},
        "actual":{"rate":rate,"buffer":timing.last_frames.load(Relaxed),"device":name,"channels":channels,"sample_format":sample},
        "callback_us":{"p50":timing.percentile_us(50),"p95":timing.percentile_us(95),"p99":timing.percentile_us(99),"max":timing.max_ns.load(Relaxed) as f64/1000.,"bins":bins},
        "engine_load_percent":timing.total_ns.load(Relaxed) as f64 * rate as f64 / frames as f64 / 1e7,
        "xrun_count":previous-baseline,"xruns_ms_delta":xruns,"memory_ms_rss_bytes":memory});
    let file = std::fs::File::create_new(o.report)?;
    serde_json::to_writer_pretty(&file, &report)?;
    file.sync_all()?;
    Ok(())
}

#[test]
fn bounded_measurements() {
    let options = |s: &str| parse(s.split_whitespace().map(OsString::from));
    assert!(options("file --report new --minutes NaN").is_err());
    assert!(options("file --report new --device wrong --null-audio").is_err());
    assert_eq!(
        options("file --report new --minutes 60")
            .unwrap()
            .duration
            .as_secs(),
        3600
    );
}
