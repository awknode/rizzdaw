//! Peak pyramid and `.rizzpeaks` tests (R-MEDIA-03, §5.4).

mod common;

use common::TempDir;
use rizz_fixtures::{dc, impulse, sine};
use rizz_media::peaks::{
    PEAKS_MAGIC, PeakCache, PeakPyramid, PeaksKey, PeaksOrigin, peaks_path, read_peaks, write_peaks,
};
use rizz_media::{DecodedBuffer, MediaError};

/// One stored LSB.
const LSB: f32 = 1.0 / 32767.0;

fn approx(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() <= LSB && (a.1 - b.1).abs() <= LSB
}

#[test]
fn dc_signal_single_level() {
    // 64*3 + 10 samples -> 4 pairs at level 0; ≤ 1024 so one level.
    let x = dc(0.5, 64 * 3 + 10);
    let p = PeakPyramid::build(&[&x]).unwrap();
    assert_eq!(p.num_levels(), 1);
    let l0 = p.level(0).unwrap();
    assert_eq!(l0.samples_per_pair(), 64);
    assert_eq!(l0.pairs(), 4);
    for i in 0..4 {
        assert!(approx(l0.min_max(0, i).unwrap(), (0.5, 0.5)), "pair {i}");
    }
    assert!(l0.min_max(0, 4).is_none());
    assert!(l0.min_max(1, 0).is_none());
}

#[test]
fn impulses_land_in_the_right_pairs() {
    // Stereo: +1.0 impulse at sample 130 (pair 2) on L, -0.75 at 63 (pair 0) on R.
    let l = impulse(64 * 5, 130, 1.0);
    let r = impulse(64 * 5, 63, -0.75);
    let p = PeakPyramid::build(&[&l, &r]).unwrap();
    let l0 = p.level(0).unwrap();
    assert_eq!(l0.pairs(), 5);
    assert_eq!(l0.raw(0, 2), Some((0, 32767)));
    assert_eq!(l0.raw(1, 0), Some((-24575, 0)));
    for i in [0, 1, 3, 4] {
        assert_eq!(l0.raw(0, i), Some((0, 0)), "L pair {i}");
    }
    for i in 1..5 {
        assert_eq!(l0.raw(1, i), Some((0, 0)), "R pair {i}");
    }
}

#[test]
fn multi_level_ramp() {
    // A rising ramp over 64*3000 samples: level 0 has 3000 pairs, then 1500, 750.
    let n = 64 * 3000;
    let x: Vec<f32> = (0..n).map(|i| -1.0 + 2.0 * i as f32 / n as f32).collect();
    let p = PeakPyramid::build(&[&x]).unwrap();
    let counts: Vec<usize> = p.levels().iter().map(|l| l.pairs()).collect();
    assert_eq!(counts, vec![3000, 1500, 750]);
    for (k, l) in p.levels().iter().enumerate() {
        let spp = 64usize << k;
        assert_eq!(l.samples_per_pair(), spp as u64);
        for j in [0, 1, l.pairs() / 2, l.pairs() - 1] {
            // Ramp: min is the first sample of the span, max the last.
            let want = (x[j * spp], x[(j + 1) * spp - 1]);
            assert!(
                approx(l.min_max(0, j).unwrap(), want),
                "level {k} pair {j}: {:?} vs {want:?}",
                l.min_max(0, j)
            );
        }
    }
}

#[test]
fn odd_pair_counts_and_sine_extremes() {
    // 64*2049 samples: 2049 -> 1025 -> 513 pairs (last pair of each level odd).
    let n = 64 * 2049;
    let x = sine(375.0, 0.8, 48_000, n); // 128-sample period: every pair spans half a cycle
    let p = PeakPyramid::build(&[&x]).unwrap();
    let counts: Vec<usize> = p.levels().iter().map(|l| l.pairs()).collect();
    assert_eq!(counts, vec![2049, 1025, 513]);
    // From level 1 up each pair spans whole cycles: min ≈ -0.8, max ≈ 0.8,
    // except the last pair, which only covers level-0 pair 2048 (a positive
    // half cycle) because the pair counts are odd.
    for l in &p.levels()[1..] {
        for j in 0..l.pairs() - 1 {
            let (lo, hi) = l.min_max(0, j).unwrap();
            assert!(
                (lo + 0.8).abs() < 1e-3 && (hi - 0.8).abs() < 1e-3,
                "{lo} {hi}"
            );
        }
        let (lo, hi) = l.min_max(0, l.pairs() - 1).unwrap();
        assert!(
            lo.abs() <= LSB && (hi - 0.8).abs() < 1e-3,
            "last: {lo} {hi}"
        );
    }
    // Level 0 pair 0 covers the positive half cycle.
    let (lo, hi) = p.level(0).unwrap().min_max(0, 0).unwrap();
    assert!(lo.abs() <= LSB && (hi - 0.8).abs() < 1e-3);
}

#[test]
fn level_selection_for_zoom() {
    let x = vec![0.0f32; 64 * 4096]; // 4096, 2048, 1024
    let p = PeakPyramid::build(&[&x]).unwrap();
    assert_eq!(p.num_levels(), 3);
    assert_eq!(p.level_for_samples_per_pixel(10.0), 0);
    assert_eq!(p.level_for_samples_per_pixel(64.0), 0);
    assert_eq!(p.level_for_samples_per_pixel(127.9), 0);
    assert_eq!(p.level_for_samples_per_pixel(128.0), 1);
    assert_eq!(p.level_for_samples_per_pixel(300.0), 2);
    assert_eq!(p.level_for_samples_per_pixel(1e9), 2);
}

fn key_for(hash: blake3::Hash, b: &DecodedBuffer) -> PeaksKey {
    PeaksKey {
        hash,
        channels: b.num_channels() as u16,
        frames: Some(b.frames() as u64),
    }
}

fn stereo_buffer() -> DecodedBuffer {
    DecodedBuffer::new(
        vec![
            sine(100.0, 0.9, 48_000, 64 * 1500 + 7),
            dc(-0.3, 64 * 1500 + 7),
        ],
        48_000,
    )
    .unwrap()
}

#[test]
fn rizzpeaks_round_trip_and_layout() {
    let dir = TempDir::new("peaks-rt");
    let b = stereo_buffer();
    let p = PeakPyramid::from_buffer(&b);
    let hash = blake3::hash(b"source file bytes");
    let path = write_peaks(dir.path(), &hash, &p).unwrap();
    assert_eq!(
        path,
        dir.path().join(format!("{}.rizzpeaks", hash.to_hex()))
    );
    assert_eq!(path, peaks_path(dir.path(), &hash));

    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[0..8], PEAKS_MAGIC);
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 1);
    assert_eq!(&bytes[12..44], hash.as_bytes());
    assert_eq!(u16::from_le_bytes(bytes[44..46].try_into().unwrap()), 2);
    assert_eq!(u32::from_le_bytes(bytes[46..50].try_into().unwrap()), 64);
    assert_eq!(u32::from_le_bytes(bytes[50..54].try_into().unwrap()), 2);

    let back = read_peaks(dir.path(), &key_for(hash, &b)).unwrap();
    assert_eq!(back, p);
}

#[test]
fn rizzpeaks_rejects_any_mismatch() {
    let dir = TempDir::new("peaks-bad");
    let b = stereo_buffer();
    let p = PeakPyramid::from_buffer(&b);
    let hash = blake3::hash(b"a");
    write_peaks(dir.path(), &hash, &p).unwrap();
    let good = std::fs::read(peaks_path(dir.path(), &hash)).unwrap();
    let key = key_for(hash, &b);
    assert!(PeakPyramid::from_bytes(&good, &key).is_ok());

    let invalid = |bytes: &[u8], key: &PeaksKey| {
        matches!(
            PeakPyramid::from_bytes(bytes, key),
            Err(MediaError::PeaksInvalid(_))
        )
    };
    // Different source hash.
    let other = PeaksKey {
        hash: blake3::hash(b"b"),
        ..key
    };
    assert!(invalid(&good, &other));
    // Different channel count.
    assert!(invalid(&good, &PeaksKey { channels: 1, ..key }));
    // Different source length (level count/size mismatch).
    assert!(invalid(
        &good,
        &PeaksKey {
            frames: Some(64 * 5000),
            ..key
        }
    ));
    // Corrupted header fields.
    for (offset, what) in [(0, "magic"), (8, "version"), (46, "base"), (50, "levels")] {
        let mut bad = good.clone();
        bad[offset] ^= 0x01;
        assert!(invalid(&bad, &key), "{what}");
    }
    // Truncated and extended files.
    assert!(invalid(&good[..good.len() - 1], &key));
    assert!(invalid(&good[..30], &key));
    let mut longer = good.clone();
    longer.push(0);
    assert!(invalid(&longer, &key));
}

#[test]
fn peak_cache_hit_avoids_recomputation_and_mismatch_regenerates() {
    let dir = TempDir::new("peaks-cache");
    let b = stereo_buffer();
    let hash = blake3::hash(b"file");
    let cache = PeakCache::new(dir.path().join("cache").join("peaks"));

    let (p1, o1) = cache.get_or_build(&hash, &b);
    assert_eq!(o1, PeaksOrigin::Built);
    assert_eq!(cache.build_count(), 1);
    assert!(peaks_path(cache.dir(), &hash).exists());

    let (p2, o2) = cache.get_or_build(&hash, &b);
    assert_eq!(o2, PeaksOrigin::Disk);
    assert_eq!(cache.build_count(), 1, "second load must not rebuild");
    assert_eq!(cache.disk_hit_count(), 1);
    assert_eq!(*p1, *p2);

    // A fresh cache instance (e.g. next app session) also reuses the file.
    let cache2 = PeakCache::new(cache.dir());
    let (_, o3) = cache2.get_or_build(&hash, &b);
    assert_eq!(o3, PeaksOrigin::Disk);
    assert_eq!(cache2.build_count(), 0);

    // Corrupt the stored hash: the file is invalidated and regenerated.
    let path = peaks_path(cache.dir(), &hash);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[12] ^= 0xFF;
    std::fs::write(&path, &bytes).unwrap();
    let (p4, o4) = cache.get_or_build(&hash, &b);
    assert_eq!(o4, PeaksOrigin::Built);
    assert_eq!(cache.build_count(), 2);
    assert_eq!(*p4, *p1);
    // ...and the rewritten file is valid again.
    assert!(read_peaks(cache.dir(), &key_for(hash, &b)).is_ok());
}
