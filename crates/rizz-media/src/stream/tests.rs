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
