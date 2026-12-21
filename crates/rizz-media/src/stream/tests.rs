use super::*;
use crate::{PeakPyramid, decode_file, hash_file};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new(bytes: &[u8]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "rizz-stream-{}-{}.wav",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, bytes).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn wav(frames: usize, channels: u16, tag: u16, bits: u16) -> Vec<u8> {
    let align = channels * (bits / 8);
    let len = frames as u32 * u32::from(align);
    let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
    bytes.extend(tag.to_le_bytes());
    bytes.extend(channels.to_le_bytes());
    bytes.extend(48000u32.to_le_bytes());
    bytes.extend((48000 * u32::from(align)).to_le_bytes());
    bytes.extend(align.to_le_bytes());
    bytes.extend(bits.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(len.to_le_bytes());
    for n in 0..frames * usize::from(channels) {
        let sample = (n as i32).wrapping_mul(0x126789ab) ^ i32::MIN;
        match (tag, bits) {
            (3, 32) => bytes.extend((sample as f32 / 1.9e9).to_le_bytes()),
            (3, 64) => bytes.extend((f64::from(sample) / 1.9e9).to_le_bytes()),
            _ => bytes.extend(&sample.to_le_bytes()[4 - usize::from(bits / 8)..]),
        }
    }
    if len % 2 == 1 {
        bytes.push(0);
    }
    let size = bytes.len() as u32 - 8;
    bytes[4..8].copy_from_slice(&size.to_le_bytes());
    bytes
}

#[test]
fn partial_float_print_matches_resident_with_one_slot() {
    let file = Fixture::new(&wav(8192 * 9 + 37, 2, 3, 32));
    let resident = decode_file(&file.0).unwrap().buffer;
    let Selection::Paged { source, peaks } = scan(&file.0, 48000, None, |_| true).unwrap() else {
        panic!("long float print should stream");
    };
    assert_eq!(source.hash(), hash_file(&file.0).unwrap());
    assert_eq!(peaks, PeakPyramid::from_buffer(&resident));
    let (mut pool, mut reader) = PagePool::new(1, 1).unwrap();
    for start in (0..resident.frames()).step_by(8192) {
        let Request::Queued(key) = pool.request(&source, start as i64).unwrap() else {
            panic!("expected a new page");
        };
        assert!(reader.step().unwrap());
        let completion = pool.poll().unwrap().unwrap();
        assert_eq!(completion.key, key);
        let lease = completion.result.unwrap();
        let end = (start + 8192).min(resident.frames());
        for c in 0..2 {
            assert_eq!(lease.channel(c), &resident.channel(c)[start..end]);
        }
    }
    assert_eq!(pool.stats().pcm_bytes, 65536);
    assert_eq!(pool.stats().evictions, 9);
}

fn source(file: &Fixture) -> Source {
    match scan(&file.0, 48000, None, |_| true).unwrap() {
        Selection::Paged { source, .. } => source,
        Selection::Resident(reason) => panic!("unexpected fallback: {reason:?}"),
    }
}

fn fetch(pool: &mut PagePool, reader: &mut Reader, source: &Source, frame: i64) -> Lease {
    match pool.request(source, frame).unwrap() {
        Request::Ready(lease) => lease,
        Request::Queued(_) => {
            assert!(reader.step().unwrap());
            pool.poll().unwrap().unwrap().result.unwrap()
        }
        Request::Pending(_) => panic!("unexpected pending request"),
    }
}

#[test]
fn native_samples_and_peaks_match_for_all_widths_and_channel_counts() {
    for channels in [1, 2] {
        for (tag, bits) in [(1, 16), (1, 24), (1, 32), (3, 32), (3, 64)] {
            let file = Fixture::new(&wav(17001, channels, tag, bits));
            let resident = decode_file(&file.0).unwrap().buffer;
            let hash = hash_file(&file.0).unwrap();
            let Selection::Paged { source, peaks } =
                scan(&file.0, 48000, Some(hash), |_| true).unwrap()
            else {
                panic!()
            };
            assert_eq!(source.frames(), 17001);
            assert_eq!(source.channels(), usize::from(channels));
            assert_eq!(source.rate(), 48000);
            assert_eq!(peaks, PeakPyramid::from_buffer(&resident));
            let (mut pool, mut reader) = PagePool::new(2, 2).unwrap();
            for i in [16999, 8191, 8192] {
                let lease = fetch(&mut pool, &mut reader, &source, i);
                let start = lease.first_frame() as usize;
                let end = (start + 8192).min(17001);
                assert!(lease.channel(channels as usize).is_empty());
                for (c, plane) in [lease.stereo().0, lease.stereo().1].iter().enumerate() {
                    let native = &resident.channel(c.min(channels as usize - 1))[start..end];
                    assert_eq!(plane.len(), native.len());
                    for (a, b) in plane.iter().zip(native) {
                        assert_eq!(
                            a.to_bits(),
                            b.to_bits(),
                            "tag={tag} bits={bits}: {a} vs {b}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn extensible_print_and_padded_chunks_hash_the_entire_file() {
    let mut bytes = wav(8500, 2, 3, 32);
    bytes[16..20].copy_from_slice(&40u32.to_le_bytes());
    bytes[20..22].copy_from_slice(&0xfffeu16.to_le_bytes());
    bytes.splice(
        36..36,
        [
            22, 0, 32, 0, 3, 0, 0, 0, 3, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113,
        ],
    );
    bytes.splice(12..12, *b"JUNK\x03\0\0\0abc\0");
    bytes.extend(b"JUNK\x01\0\0\0z\0");
    let size = bytes.len() as u32 - 8;
    bytes[4..8].copy_from_slice(&size.to_le_bytes());
    let file = Fixture::new(&bytes);
    let s = source(&file);
    assert_eq!(s.hash(), blake3::hash(&bytes));
    let (mut pool, mut reader) = PagePool::new(1, 1).unwrap();
    let lease = fetch(&mut pool, &mut reader, &s, 8499);
    let resident = decode_file(&file.0).unwrap().buffer;
    assert_eq!(lease.channel(1), &resident.channel(1)[8192..]);
    bytes[58] ^= 1; // damaged subtype GUID
    let file = Fixture::new(&bytes);
    assert!(matches!(
        scan(&file.0, 48000, None, |_| true),
        Ok(Selection::Resident(Fallback::Encoding))
    ));
}

#[test]
fn selector_and_invalid_inputs_are_explicit() {
    for (bytes, rate, reason) in [
        (wav(8192, 1, 1, 16), 48000, Fallback::Short),
        (wav(8193, 1, 1, 16), 44100, Fallback::Resample),
        (wav(8193, 3, 1, 16), 48000, Fallback::Channels),
        (wav(8193, 1, 7, 16), 48000, Fallback::Encoding),
        (b"fLaCabcdefghijk".to_vec(), 48000, Fallback::Container),
    ] {
        let file = Fixture::new(&bytes);
        assert!(
            matches!(scan(&file.0,rate,None, |_| true), Ok(Selection::Resident(r)) if r==reason)
        );
    }
    let mut bytes = wav(8193, 1, 3, 32);
    for (at, bad) in [
        (4, u32::MAX),
        (24, 0),
        (28, 0),
        (32, 0x0020_0001),
        (40, u32::MAX),
        (40, 32769),
        (44, f32::NAN.to_bits()),
    ] {
        let mut damaged = bytes.clone();
        damaged[at..at + 4].copy_from_slice(&bad.to_le_bytes());
        let file = Fixture::new(&damaged);
        assert!(
            matches!(scan(&file.0, 48000, None, |_| true), Err(Error::Invalid(_))),
            "{at}"
        );
    }
    let file = Fixture::new(&bytes);
    assert!(matches!(
        scan(&file.0, 48000, None, |p| p < 0.5),
        Err(Error::Cancelled)
    ));
    assert!(matches!(
        scan(&file.0, 48000, Some(blake3::hash(b"different")), |_| true),
        Err(Error::Changed)
    ));
    bytes.pop();
    let file = Fixture::new(&bytes);
    assert!(matches!(
        scan(&file.0, 48000, None, |_| true),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn stalled_worker_cannot_overfill_either_queue() {
    for (pages, depth) in [(0, 0), (1, 0), (2, 3), (257, 1)] {
        assert!(matches!(PagePool::new(pages, depth), Err(Error::Capacity)));
    }
    let file = Fixture::new(&wav(30000, 1, 1, 16));
    let s = source(&file);
    let (mut pool, mut reader) = PagePool::new(3, 2).unwrap();
    for i in [-1, i64::MIN, 30000, i64::MAX] {
        assert!(matches!(pool.request(&s, i), Err(Error::Range)));
        assert!(matches!(pool.prefetch(&s, i, None), Err(Error::Range)));
    }
    assert!(matches!(
        pool.prefetch(&s, 123, Some(-1)),
        Err(Error::Range)
    ));
    assert!(!reader.step().unwrap());
    assert_eq!(pool.prefetch(&s, 10, Some(12)).unwrap(), 2);
    for _ in 0..32 {
        assert!(pool.poll().unwrap().is_none());
        assert!(matches!(pool.request(&s, 100), Ok(Request::Pending(_))));
        assert!(matches!(pool.request(&s, 20000), Err(Error::Full)));
    }
    assert!(reader.step().unwrap());
    assert!(reader.step().unwrap());
    assert!(matches!(pool.request(&s, 20000), Err(Error::Full)));
    assert_eq!(pool.stats().pressure, 33);
    assert_eq!(pool.stats().high_water, 2);
    for i in 0..2 {
        assert_eq!(pool.poll().unwrap().unwrap().result.unwrap().key().page, i);
    }
    assert_eq!(pool.stats().outstanding, 0);
    assert_eq!(fetch(&mut pool, &mut reader, &s, 20000).key().page, 2);
}

#[test]
fn leases_pin_across_files_and_eviction() {
    let file = Fixture::new(&wav(30000, 2, 1, 24));
    let other = Fixture::new(&wav(30000, 1, 3, 32));
    let (a, b) = (source(&file), source(&other));
    let (mut pool, mut reader) = PagePool::new(2, 2).unwrap();
    let early = fetch(&mut pool, &mut reader, &a, 1);
    let shared = fetch(&mut pool, &mut reader, &a, 8191);
    assert_eq!(early.channel(0).as_ptr(), shared.channel(0).as_ptr());
    let late = fetch(&mut pool, &mut reader, &a, 19999);
    assert_eq!(pool.stats().pinned_pages, 2);
    assert_eq!(pool.stats().leases, 3);
    assert!(matches!(pool.request(&b, 0), Err(Error::Busy)));
    drop(early);
    assert!(matches!(pool.request(&b, 0), Err(Error::Busy)));
    let released = late.channel(0).as_ptr();
    drop(late);
    let different = fetch(&mut pool, &mut reader, &b, 1);
    assert_eq!(different.channel(0).as_ptr(), released);
    assert_eq!(different.key().hash, b.hash());
    assert!(different.channel(1).is_empty());
    assert_eq!(pool.stats().evictions, 1);
    assert_eq!(pool.stats().pcm_bytes, 131072);
    assert_eq!(
        shared.channel(0),
        &decode_file(&file.0).unwrap().buffer.channel(0)[..8192]
    );
}

#[test]
fn invalidate_before_read_and_after_completion_reclaims_both_slots() {
    let file = Fixture::new(&wav(30000, 2, 1, 16));
    let s = source(&file);
    let (mut pool, mut reader) = PagePool::new(3, 3).unwrap();
    let held = fetch(&mut pool, &mut reader, &s, 0);
    pool.request(&s, 8192).unwrap();
    pool.request(&s, 16384).unwrap();
    assert!(reader.step().unwrap());
    pool.invalidate();
    assert!(reader.step().unwrap());
    for _ in 0..2 {
        assert!(matches!(
            pool.poll().unwrap().unwrap().result,
            Err(Error::Cancelled)
        ));
    }
    assert_eq!(pool.stats().cancelled, 2);
    let fresh = fetch(&mut pool, &mut reader, &s, 0);
    assert_ne!(held.key().generation, fresh.key().generation);
    assert_ne!(held.channel(0).as_ptr(), fresh.channel(0).as_ptr());
    assert_eq!(pool.stats().outstanding, 0);
}

#[test]
fn replacement_after_read_truncate_before_read_and_missing_file() {
    use std::time::{Duration, UNIX_EPOCH};

    // After step() the bytes have already passed their digest check. poll()
    // can detect a replacement only by its stamp. Give these same-size files
    // distinct mtimes even on coarse clocks and filesystems that reuse birth
    // times. Matching-stamp digest failures are exercised separately below.
    let stamp = |file: &Fixture, seconds| {
        fs::File::options()
            .write(true)
            .open(&file.0)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
        fs::metadata(&file.0).unwrap().modified().unwrap()
    };
    let mut bytes = wav(30000, 1, 1, 16);
    let file = Fixture::new(&bytes);
    let original_time = stamp(&file, 1_600_000_000);
    let s = source(&file);
    let (mut pool, mut reader) = PagePool::new(2, 2).unwrap();
    drop(fetch(&mut pool, &mut reader, &s, 0));
    pool.request(&s, 8192).unwrap();
    reader.step().unwrap();
    bytes[44] ^= 1;
    let replacement = Fixture::new(&bytes);
    fs::remove_file(&file.0).unwrap();
    fs::rename(&replacement.0, &file.0).unwrap();
    assert_ne!(original_time, stamp(&file, 1_600_086_400));
    assert!(matches!(
        pool.poll().unwrap().unwrap().result,
        Err(Error::Changed)
    ));
    assert!(matches!(pool.request(&s, 0), Err(Error::Changed)));
    assert!(matches!(
        scan(&file.0, 48000, Some(s.hash()), |_| true),
        Err(Error::Changed)
    ));
    pool.invalidate();
    let relink = source(&file);
    pool.request(&relink, 8192).unwrap();
    fs::write(&file.0, &bytes[..45]).unwrap();
    reader.step().unwrap();
    assert!(matches!(
        pool.poll().unwrap().unwrap().result,
        Err(Error::Changed)
    ));
    let other = Fixture::new(&bytes);
    let good = source(&other);
    pool.request(&good, 0).unwrap();
    fs::remove_file(&other.0).unwrap();
    reader.step().unwrap();
    assert!(matches!(
        pool.poll().unwrap().unwrap().result,
        Err(Error::Io(_))
    ));
    assert_eq!(pool.stats().failures, 3);
    assert_eq!(pool.stats().outstanding, 0);
    let restored = Fixture::new(&bytes);
    assert_eq!(
        fetch(&mut pool, &mut reader, &source(&restored), 0)
            .key()
            .hash,
        good.hash()
    );
    drop(reader);
    assert!(matches!(
        pool.request(&source(&restored), 8192),
        Err(Error::Disconnected)
    ));
    assert!(matches!(pool.poll(), Err(Error::Disconnected)));
}

#[test]
fn threaded_prefetch_two_offsets_and_loop_head_then_shutdown() {
    let file = Fixture::new(&wav(50000, 2, 3, 32));
    let s = source(&file);
    let (mut pool, reader) = PagePool::new(5, 5).unwrap();
    let worker = std::thread::spawn(move || reader.run());
    assert_eq!(pool.prefetch(&s, 8193, Some(0)).unwrap(), 3);
    assert_eq!(pool.prefetch(&s, 33000, Some(0)).unwrap(), 2);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let mut pages = Vec::new();
    while pool.stats().outstanding != 0 {
        if let Some(done) = pool.poll().unwrap() {
            pages.push(done.result.unwrap().key().page);
        } else {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
    }
    assert_eq!(pages, [1, 0, 2, 4, 5]);
    assert_eq!(pool.prefetch(&s, 8193, Some(0)).unwrap(), 0);
    drop(pool);
    worker.join().unwrap();
}

#[test]
fn binding_replacement_of_coalesced_waiter_blocks_publication() {
    let bytes = wav(9000, 1, 1, 16);
    let first = Fixture::new(&bytes);
    let second = Fixture::new(&bytes);
    let (a, b) = (source(&first), source(&second));
    let (mut pool, mut reader) = PagePool::new(1, 1).unwrap();
    let Request::Queued(key) = pool.request(&a, 0).unwrap() else {
        panic!()
    };
    assert!(matches!(pool.request(&b, 0), Ok(Request::Pending(k)) if k == key));
    reader.step().unwrap();
    fs::write(&second.0, &bytes[..44]).unwrap();
    let completion = pool.poll().unwrap().unwrap();
    assert_eq!(completion.key, key);
    assert!(matches!(completion.result, Err(Error::Changed)));
    assert!(matches!(pool.request(&b, 0), Err(Error::Changed)));
    assert_eq!(fetch(&mut pool, &mut reader, &a, 0).key(), key);
}

#[test]
fn binding_waiters_are_bounded_even_after_disk_completion() {
    let file = Fixture::new(&wav(9000, 1, 1, 16));
    let scans: Vec<_> = (0..9).map(|_| source(&file)).collect();
    let (mut pool, mut reader) = PagePool::new(1, 1).unwrap();
    pool.request(&scans[0], 0).unwrap();
    reader.step().unwrap();
    for s in &scans[1..8] {
        assert!(matches!(pool.request(s, 0), Ok(Request::Pending(_))));
    }
    assert!(matches!(
        pool.request(&scans[0].clone(), 0),
        Ok(Request::Pending(_))
    ));
    assert!(matches!(pool.request(&scans[8], 0), Err(Error::Full)));
    assert_eq!(pool.stats().pressure, 1);
    assert_eq!(pool.stats().outstanding, 1);
    let lease = pool.poll().unwrap().unwrap().result.unwrap();
    let retry = fetch(&mut pool, &mut reader, &scans[8], 0);
    assert_eq!(lease.channel(0).as_ptr(), retry.channel(0).as_ptr());
}

#[test]
fn binding_digest_failure_rejects_ready_and_returned_pages_until_rescan() {
    let mut bytes = wav(30000, 1, 1, 16);
    let file = Fixture::new(&bytes);
    let mut s = source(&file);
    let (mut pool, mut reader) = PagePool::new(4, 4).unwrap();
    drop(fetch(&mut pool, &mut reader, &s, 0));
    bytes[44 + 2 * 8192] ^= 1;
    fs::write(&file.0, &bytes).unwrap();
    s.simulate_matching_stamp();
    let alias = s.clone();
    for frame in [16384, 8192, 24576] {
        pool.request(&s, frame).unwrap();
    }
    reader.step().unwrap(); // successful read awaiting publication
    reader.step().unwrap(); // bad digest detected on another page
    assert!(matches!(pool.request(&alias, 0), Err(Error::Changed)));
    reader.step().unwrap(); // queued work also fails
    for _ in 0..3 {
        assert!(matches!(
            pool.poll().unwrap().unwrap().result,
            Err(Error::Changed)
        ));
    }
    assert_eq!(pool.stats().outstanding, 0);
    pool.invalidate();
    assert!(matches!(pool.request(&s, 0), Err(Error::Changed)));
    let fresh = source(&file);
    assert_eq!(
        fetch(&mut pool, &mut reader, &fresh, 0).key().hash,
        fresh.hash()
    );
}

#[test]
fn short_read_and_wrong_bytes_fail_even_with_matching_metadata() {
    let mut bytes = wav(9000, 1, 1, 16);
    let file = Fixture::new(&bytes);
    let mut s = source(&file);
    let (mut pool, mut reader) = PagePool::new(1, 1).unwrap();
    bytes[44] ^= 1;
    fs::write(&file.0, &bytes).unwrap();
    s.simulate_matching_stamp();
    pool.request(&s, 0).unwrap();
    reader.step().unwrap();
    assert!(matches!(
        pool.poll().unwrap().unwrap().result,
        Err(Error::Changed)
    ));
    let mut s = source(&file);
    fs::write(&file.0, &bytes[..100]).unwrap();
    s.simulate_matching_stamp();
    pool.request(&s, 0).unwrap();
    reader.step().unwrap();
    assert!(
        matches!(pool.poll().unwrap().unwrap().result, Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof)
    );
    assert_eq!(pool.stats().failures, 2);
}

#[test]
fn working_set_and_block_windows() {
    use std::time::Instant;
    for frames in [40960, 409600] {
        let file = Fixture::new(&wav(frames, 2, 3, 32));
        let start = Instant::now();
        let resident = decode_file(&file.0).unwrap().buffer;
        let hash = hash_file(&file.0).unwrap();
        let baseline = PeakPyramid::from_buffer(&resident);
        let resident_time = start.elapsed();
        let start = Instant::now();
        let Selection::Paged { source, peaks } =
            scan(&file.0, 48000, Some(hash), |_| true).unwrap()
        else {
            panic!()
        };
        let scan_time = start.elapsed();
        assert_eq!(baseline, peaks);
        let peak_bytes: usize = peaks.levels().iter().map(|l| size_of_val(l.data())).sum();
        eprintln!(
            "{frames} frames {hash} resident={resident_time:?} scan={scan_time:?} peak_bytes={peak_bytes} index_bytes={}",
            source.index_bytes()
        );
        for block in [64, 256, 480, 512, 4096] {
            let (mut pool, mut reader) = PagePool::new(3, 3).unwrap();
            let start = Instant::now();
            for begin in (0..frames).step_by(block) {
                let mut pos = begin;
                let end = (begin + block).min(frames);
                while pos < end {
                    let page = fetch(&mut pool, &mut reader, &source, pos as i64);
                    let offset = pos - page.first_frame() as usize;
                    let n = (end - pos).min(page.frames() - offset);
                    assert!(n > 0);
                    for c in 0..2 {
                        assert_eq!(
                            &page.channel(c)[offset..offset + n],
                            &resident.channel(c)[pos..pos + n]
                        );
                    }
                    pos += n;
                }
            }
            let stats = pool.stats();
            assert_eq!(stats.pcm_bytes, 196608);
            assert_eq!(stats.evictions, (frames / 8192 - 3) as u64);
            assert_eq!((stats.pressure, stats.failures, stats.leases), (0, 0, 0));
            eprintln!(
                "block={block} checked_replay={:?} high_water={}",
                start.elapsed(),
                stats.high_water
            );
        }
    }
}
