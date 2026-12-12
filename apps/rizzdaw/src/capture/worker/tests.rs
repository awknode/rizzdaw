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
        live.running.store(true, Relaxed);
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
        };
        let mut monitor = Monitor {
            queue,
            live: live.clone(),
        };
        let mut output = [1.0f32; 4];
        let sink = FileSink::open(&dir, plan.spec, rx).unwrap();
        let path = sink.path.clone();
        assert_no_alloc(|| {
            tap.capture(&[0.0f32, 4.0, -4.0], 3);
            device::render(&mut monitor, &mut output, 2);
            tap.capture(&[0.0f32, 0.5, -0.25, 0.0, f32::NAN, 1.25, 0.0, 0.9, 0.8], 3);
            tap.capture(&[0i16; 6], 3);
        });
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
