//! MediaCache and async import tests (R-MEDIA-01..03).

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::TempDir;
use rizz_core::MediaId;
use rizz_fixtures::{WavFormat, sine, write_wav};
use rizz_media::{
    ImportOptions, ImportState, MediaCache, MediaError, PeakCache, PeaksOrigin, hash_file, import,
    to_hex,
};

fn write_sine_wav(dir: &TempDir, name: &str, rate: u32, frames: usize) -> std::path::PathBuf {
    let path = dir.file(name);
    let s = sine(1000.0, 0.5, rate, frames);
    write_wav(&path, &[s.clone(), s], rate, WavFormat::Int16).unwrap();
    path
}

#[test]
fn cache_hit_does_not_rebuild() {
    let dir = TempDir::new("cache");
    let path = write_sine_wav(&dir, "a.wav", 44_100, 44_100);
    let cache = MediaCache::new();
    let id = MediaId::new();
    assert!(cache.get(id, 48_000).is_none());

    let a = cache.get_or_load(id, 48_000, &path).unwrap();
    let s1 = cache.stats();
    assert_eq!((s1.decodes, s1.builds, s1.hits), (1, 1, 0));
    assert_eq!(a.sample_rate(), 48_000);
    assert_eq!(a.frames(), 48_000);
    assert_eq!(a.num_channels(), 2);

    let b = cache.get_or_load(id, 48_000, &path).unwrap();
    let s2 = cache.stats();
    assert_eq!(
        (s2.decodes, s2.builds, s2.hits),
        (1, 1, 1),
        "second load is a hit"
    );
    assert!(Arc::ptr_eq(&a, &b), "the same immutable buffer is shared");
    assert!(Arc::ptr_eq(&a, &cache.get(id, 48_000).unwrap()));
    assert!(cache.contains(id, 48_000));

    // A different engine rate re-resamples from the held native decode only.
    let c = cache.get_or_resample(id, 96_000).unwrap();
    assert_eq!(c.frames(), 96_000);
    let s3 = cache.stats();
    assert_eq!((s3.decodes, s3.builds), (1, 2));
    // Native rate requested: no resampling, native buffer shared.
    let n = cache.get_or_load(id, 44_100, &path).unwrap();
    assert!(Arc::ptr_eq(&n, &cache.native(id).unwrap()));

    cache.retain_rate(48_000);
    assert!(!cache.contains(id, 96_000));
    assert!(cache.contains(id, 48_000));
    cache.evict(id);
    assert!(cache.get(id, 48_000).is_none());
    assert!(cache.get_or_resample(id, 48_000).is_err());
}

#[test]
fn concurrent_loads_are_coalesced() {
    let dir = TempDir::new("cache-mt");
    let path = write_sine_wav(&dir, "b.wav", 44_100, 22_050);
    let cache = Arc::new(MediaCache::new());
    let id = MediaId::new();
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let cache = cache.clone();
            let path = path.clone();
            std::thread::spawn(move || cache.get_or_load(id, 48_000, &path).unwrap())
        })
        .collect();
    let bufs: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert!(bufs.iter().all(|b| Arc::ptr_eq(b, &bufs[0])));
    let s = cache.stats();
    assert_eq!((s.decodes, s.builds, s.hits), (1, 1, 7));
}

#[test]
fn cache_load_error_is_not_cached() {
    let dir = TempDir::new("cache-err");
    let path = dir.file("bad.wav");
    std::fs::write(&path, b"definitely not audio").unwrap();
    let cache = MediaCache::new();
    let id = MediaId::new();
    assert!(cache.get_or_load(id, 48_000, &path).is_err());
    assert!(cache.get(id, 48_000).is_none());
}

#[test]
fn import_reaches_full_progress_and_publishes() {
    let dir = TempDir::new("import");
    // ~3 s stereo so progress is observable.
    let path = write_sine_wav(&dir, "song.wav", 44_100, 44_100 * 3);
    let cache = Arc::new(MediaCache::new());
    let peaks = Arc::new(PeakCache::new(dir.path().join("peaks")));
    let id = MediaId::new();
    let handle = import(
        &path,
        ImportOptions {
            media_id: Some(id),
            engine_rate: Some(48_000),
            peaks: Some(peaks.clone()),
            cache: Some(cache.clone()),
        },
    );

    // Poll like the UI does; progress never decreases.
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut last = 0.0f32;
    while !handle.is_finished() {
        let p = handle.progress();
        assert!((0.0..=1.0).contains(&p));
        assert!(p >= last, "progress went backwards: {p} < {last}");
        last = p;
        assert!(matches!(
            handle.state(),
            ImportState::Running(_) | ImportState::Done
        ));
        assert!(Instant::now() < deadline, "import timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(handle.progress(), 1.0);
    assert_eq!(handle.state(), ImportState::Done);

    let out = handle.clone().wait().unwrap();
    assert!(handle.try_take().is_none(), "result is taken once");
    assert_eq!(out.media_id, id);
    assert_eq!(out.native_rate(), 44_100);
    assert_eq!(out.length_frames(), 44_100 * 3);
    assert_eq!(out.source_channels, 2);
    assert_eq!(out.content_hash, to_hex(&hash_file(&path).unwrap()));
    let r = out.resampled.as_ref().unwrap();
    assert_eq!(r.sample_rate(), 48_000);
    assert_eq!(r.frames(), 48_000 * 3);
    assert_eq!(out.peaks_origin, Some(PeaksOrigin::Built));
    assert_eq!(out.peaks.as_ref().unwrap().channels(), 2);
    assert!(out.warnings.is_empty());

    // Published in the cache: the plan compiler can fetch it without work.
    assert!(Arc::ptr_eq(&cache.get(id, 48_000).unwrap(), r));
    assert_eq!(cache.stats().decodes, 0);

    // MediaRef for the document.
    let m = out.media_ref().unwrap();
    assert_eq!(m.id(), id);
    assert_eq!(m.channels(), 2);
    assert_eq!(m.native_rate(), 44_100);
    assert_eq!(m.length_frames(), 44_100 * 3);
    assert_eq!(m.content_hash(), &out.content_hash);

    // Re-import: peaks come from disk.
    let again = import(
        &path,
        ImportOptions {
            peaks: Some(peaks.clone()),
            ..ImportOptions::default()
        },
    )
    .wait()
    .unwrap();
    assert_eq!(again.peaks_origin, Some(PeaksOrigin::Disk));
    assert_eq!(peaks.build_count(), 1);
    assert!(again.resampled.is_none());
}

#[test]
fn import_of_corrupt_file_reports_name_and_reason() {
    let dir = TempDir::new("import-bad");
    let path = dir.file("broken take.wav");
    std::fs::write(&path, vec![0x5Au8; 10_000]).unwrap();
    let cache = Arc::new(MediaCache::new());
    let id = MediaId::new();
    let handle = import(
        &path,
        ImportOptions {
            media_id: Some(id),
            engine_rate: Some(48_000),
            cache: Some(cache.clone()),
            ..ImportOptions::default()
        },
    );
    let err = handle.clone().wait().unwrap_err();
    assert_eq!(handle.state(), ImportState::Failed);
    assert!(handle.progress() < 1.0);
    assert_eq!(err.file_name, "broken take.wav");
    assert!(matches!(
        err.reason,
        MediaError::Unsupported(_) | MediaError::Corrupt(_)
    ));
    let msg = err.to_string();
    assert!(msg.contains("broken take.wav"), "{msg}");
    // Nothing published.
    assert!(cache.get(id, 48_000).is_none());

    // Missing file.
    let err = import(dir.file("nope.flac"), ImportOptions::default())
        .wait()
        .unwrap_err();
    assert!(matches!(err.reason, MediaError::Io(_)));
}

#[test]
fn import_can_be_cancelled() {
    let dir = TempDir::new("import-cancel");
    let path = write_sine_wav(&dir, "long.wav", 44_100, 44_100 * 20);
    let handle = import(
        &path,
        ImportOptions {
            engine_rate: Some(96_000),
            ..ImportOptions::default()
        },
    );
    handle.cancel();
    match handle.wait() {
        Err(e) => assert!(matches!(e.reason, MediaError::Cancelled)),
        // The worker may legitimately finish before observing the flag.
        Ok(out) => assert_eq!(out.length_frames(), 44_100 * 20),
    }
}
