use super::*;
use rizz_engine::alloc_guard::{self, assert_no_alloc};

#[test]
fn offset_and_punch() {
    let prefs = Preferences {
        offset_ms: -50,
        bars: 2,
        ..Default::default()
    };
    let plan = Plan::new(&prefs, 48000, 120.0, 3840).unwrap();
    assert_eq!((plan.ticks, plan.skip, plan.frames), (3744, 0, 192000));
    let plan = Plan::new(&prefs, 48000, 120.0, 0).unwrap();
    assert_eq!((plan.ticks, plan.skip), (0, 2400));
    assert!(Plan::new(&prefs, 48000, f64::NAN, 0).is_err());
}

#[test]
fn manual_limit_and_time_gap_report_recoverable_files() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let plan = Plan::new(&Preferences::default(), 48000, 120., 0).unwrap();
    for gap in [false, true] {
        let live = Arc::new(Live::default());
        live.rate.store(48000, Relaxed);
        live.riff_limit.store(plan.frames, Relaxed);
        assert_eq!(live.riff_warning(), None);
        live.riff_limit.store(3, Relaxed);
        assert_eq!(live.riff_warning(), Some(1));
        let (disk, rx) = RingBuffer::new(8);
        let sink = FileSink::open(dir.path(), plan.spec, rx).unwrap();
        let path = sink.path.clone();
        let mut tap = Tap {
            live: live.clone(),
            disk,
            monitor: None,
            first: 0,
            stereo: false,
            skip: 0,
            remaining: 3,
            previous: None,
        };
        assert_no_alloc(|| tap.capture(&[1.0f32], 1, 0));
        assert!(!live.running.load(Relaxed));
        live.armed.store(true, Relaxed);
        assert_no_alloc(|| tap.capture(&[0.25f32; 2], 1, 100));
        assert!(live.running.load(Relaxed));
        assert_no_alloc(|| tap.capture(&[0.5f32; 2], 1, if gap { 200_000_000 } else { 41767 }));
        assert!(live.stop.load(Relaxed));
        assert_no_alloc(|| drop(tap));
        let error = sink
            .finish(0, completion_fault(&live, None), Ok(()))
            .unwrap_err();
        assert!(error.contains(if gap {
            "timestamp gap"
        } else {
            "RIFF size limit"
        }));
        assert!(error.contains(&path.display().to_string()));
        let reader = hound::WavReader::open(path).unwrap();
        assert_eq!(reader.duration(), if gap { 2 } else { 3 });
    }
}

#[test]
fn stereo_punch_monitor_and_overflow_preserve_prefix() {
    assert!(alloc_guard::is_installed());
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let prefs = Preferences {
        stereo: true,
        ..Default::default()
    };
    let plan = Plan::new(&prefs, 48000, 120.0, 0).unwrap();
    for overflow in [false, true] {
        let live = Arc::new(Live::default());
        live.armed.store(true, Relaxed);
        live.rate.store(48000, Relaxed);
        let (disk, rx) = RingBuffer::new(2);
        let (send, queue) = RingBuffer::new(8);
        let mut tap = Tap {
            live: live.clone(),
            disk,
            monitor: Some(send),
            first: 1,
            stereo: true,
            skip: 1,
            remaining: if overflow { 8 } else { 2 },
            previous: None,
        };
        let (mut monitor, retired) = Monitor::new(queue, live.clone(), 1);
        let mut output = [1.0f32; 4];
        let sink = FileSink::open(&dir, plan.spec, rx).unwrap();
        let path = sink.path.clone();
        assert_no_alloc(|| {
            tap.capture(&[0.0f32, 4.0, -4.0], 3, 100);
            device::render(&mut monitor, &mut output, 2);
            tap.capture(
                &[0.0f32, 0.5, -0.25, 0.0, f32::NAN, 1.25, 0.0, 0.9, 0.8],
                3,
                20933,
            );
            tap.capture(&[0i16; 6], 3, 83433);
        });
        assert_no_alloc(|| {
            if overflow {
                drop(tap);
                drop(monitor);
            } else {
                drop(monitor);
                drop(tap);
            }
        });
        assert_eq!(retired.slots(), 1);
        assert_eq!(live.monitor_underruns.load(Relaxed), 1);
        assert_eq!(live.first_capture_ns.load(Relaxed), 100);
        assert_eq!(output, [0.125, -0.125, 0.0, 0.0]);
        assert_eq!(live.frames.load(Relaxed), 2);
        assert_eq!(live.overflow.load(Relaxed), overflow);
        assert!(live.stop.load(Relaxed));
        let result = sink.finish(0, overflow.then(|| "overflow".into()), Ok(()));
        assert_eq!(result.is_err(), overflow);
        let bytes = fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        let expected: Vec<u8> = [0.5f32, -0.25, 0.0, 1.25]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        assert!(bytes.ends_with(&expected));
        let reader = hound::WavReader::open(&path).unwrap();
        assert_eq!(reader.duration(), 2);
        assert_eq!(reader.spec(), plan.spec);
    }
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    fs::remove_dir_all(dir).unwrap();
}
