//! Decoding tests (R-MEDIA-01): every WAV variant, FLAC round trip, channel
//! policy, and corrupt-file errors.

mod common;

use common::TempDir;
use rizz_fixtures::{WavFormat, dc, flac_bytes, noise, sine, wav_bytes, write_flac, write_wav};
use rizz_media::{
    DecodeLimit, MediaError, MediaWarning, decode_file, decode_file_bounded,
    decode_file_bounded_verified,
};

/// Max allowed decode error for a format. Integer fixtures are quantized with
/// full scale 2^(b-1)-1 while the decoder divides by 2^(b-1), so allow two
/// LSBs (rounding plus scale convention).
fn tolerance(format: WavFormat) -> f32 {
    match format.int_full_scale() {
        Some(full) => (2.0 / full) as f32,
        None => 1e-7,
    }
}

fn assert_close(a: &[f32], b: &[f32], tol: f32, what: &str) {
    assert_eq!(a.len(), b.len(), "{what}: length");
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        assert!(
            (x - y).abs() <= tol,
            "{what}: sample {i}: {x} vs {y} (tol {tol})"
        );
    }
}

#[test]
fn decodes_every_wav_variant() {
    let dir = TempDir::new("wav");
    let left = sine(440.0, 0.8, 44_100, 10_000);
    let right = noise(42, 0.5, 10_000);
    for format in WavFormat::ALL {
        let path = dir.file(&format!("{format:?}.wav"));
        write_wav(&path, &[left.clone(), right.clone()], 44_100, format).unwrap();
        let d = decode_file(&path).unwrap_or_else(|e| panic!("{format:?}: {e}"));
        assert_eq!(d.native_rate(), 44_100, "{format:?}");
        assert_eq!(d.source_channels, 2);
        assert_eq!(d.buffer.num_channels(), 2);
        assert!(d.warnings.is_empty(), "{format:?}: {:?}", d.warnings);
        let tol = tolerance(format);
        assert_close(d.buffer.channel(0), &left, tol, &format!("{format:?} L"));
        assert_close(d.buffer.channel(1), &right, tol, &format!("{format:?} R"));
    }
}

#[test]
fn wav_full_scale_and_mono() {
    let dir = TempDir::new("wav-mono");
    // Integer full scale (2^(b-1) - 1) decodes to within one LSB of ±1.0.
    let sig = vec![1.0f32, -1.0, 0.5, 0.0];
    for format in WavFormat::ALL {
        let path = dir.file(&format!("m-{format:?}.wav"));
        write_wav(&path, std::slice::from_ref(&sig), 48_000, format).unwrap();
        let d = decode_file(&path).unwrap();
        assert_eq!(d.buffer.num_channels(), 1);
        assert_eq!(d.native_rate(), 48_000);
        assert_close(
            d.buffer.channel(0),
            &sig,
            tolerance(format),
            &format!("{format:?}"),
        );
    }
}

#[test]
fn flac_round_trip_16_and_24_bit() {
    let dir = TempDir::new("flac");
    // Several 4096-frame blocks plus a partial block; stereo.
    let frames = 4096 * 3 + 123;
    let left = sine(1000.0, 0.7, 48_000, frames);
    let right = noise(7, 0.9, frames);
    for bits in [16u16, 24] {
        let path = dir.file(&format!("t{bits}.flac"));
        write_flac(&path, &[left.clone(), right.clone()], 48_000, bits).unwrap();
        let d = decode_file(&path).unwrap_or_else(|e| panic!("{bits}-bit: {e}"));
        assert_eq!(d.native_rate(), 48_000);
        assert_eq!(d.buffer.num_channels(), 2);
        assert!(d.warnings.is_empty(), "{:?}", d.warnings);
        let tol = 2.0 / ((1u32 << (bits - 1)) - 1) as f32;
        assert_close(d.buffer.channel(0), &left, tol, "flac L");
        assert_close(d.buffer.channel(1), &right, tol, "flac R");
    }
}

#[test]
fn browser_bounds_keep_exact_stereo_prefix_and_leave_full_decode_intact() {
    let dir = TempDir::new("bounded-stereo");
    let path = dir.file("browser.wav");
    let channels = [sine(440., 0.75, 48_000, 4800), noise(9, 0.5, 4800)];
    write_wav(&path, &channels, 48_000, WavFormat::Float32).unwrap();
    for (max_frames, frames, truncated) in
        [(1000, 1000, true), (4800, 4800, true), (4801, 4800, false)]
    {
        let mut updates = Vec::new();
        let decoded = decode_file_bounded(
            &path,
            DecodeLimit {
                max_frames,
                max_packets: 64,
            },
            &mut |progress| {
                updates.push(progress);
                true
            },
        )
        .unwrap();
        assert_eq!(decoded.truncated, truncated);
        assert_eq!(decoded.expected_frames, Some(4800));
        assert_eq!(decoded.audio.native_rate(), 48_000);
        assert_eq!(decoded.audio.buffer.frames(), frames);
        for (i, expected) in channels.iter().enumerate() {
            assert_eq!(decoded.audio.buffer.channel(i), &expected[..frames]);
        }
        assert_eq!(updates.last(), Some(&1.));
        assert!(updates.is_sorted());
        if frames == 1000 {
            assert_eq!(updates[updates.len() - 2], 1000. / 4800.);
        }
    }
    assert_eq!(decode_file(&path).unwrap().buffer.frames(), 4800);
}

#[test]
fn browser_packet_limit_cancellation_and_invalid_budgets_are_distinct() {
    let dir = TempDir::new("bounded-packets");
    let path = dir.file("packets.flac");
    write_flac(&path, &[noise(7, 0.5, 48_000)], 48_000, 16).unwrap();
    let limit = DecodeLimit {
        max_frames: 48_001,
        max_packets: 1,
    };
    let first = decode_file_bounded(&path, limit, &mut |_| true).unwrap();
    assert!(first.truncated);
    let n = first.audio.buffer.frames();
    assert!((1..48_000).contains(&n));
    let full = decode_file(&path).unwrap();
    assert_eq!(first.audio.buffer.channel(0), &full.buffer.channel(0)[..n]);
    let mut calls = 0;
    assert!(matches!(
        decode_file_bounded(&path, limit, &mut |_| {
            calls += 1;
            false
        }),
        Err(MediaError::Cancelled)
    ));
    assert_eq!(calls, 1);
    for bad in [
        DecodeLimit {
            max_frames: 0,
            ..limit
        },
        DecodeLimit {
            max_packets: 0,
            ..limit
        },
    ] {
        assert!(matches!(
            decode_file_bounded(&path, bad, &mut |_| true),
            Err(MediaError::Unsupported(_))
        ));
    }
}

#[test]
fn verified_prefix_aba_hash_and_pcm_come_from_the_same_snapshot() {
    let dir = TempDir::new("verified-aba");
    let path = dir.file("preview.wav");
    let a = wav_bytes(&[dc(0.25, 4800)], 48_000, WavFormat::Float32).unwrap();
    let b = wav_bytes(&[dc(-0.75, 4800)], 48_000, WavFormat::Float32).unwrap();
    assert_eq!(a.len(), b.len());
    let limit = DecodeLimit {
        max_frames: 4801,
        max_packets: 64,
    };
    for replace_path in [true, false] {
        std::fs::write(&path, &a).unwrap();
        let before = rizz_media::hash_file(&path).unwrap();
        let mut updates = Vec::new();
        let mut restored = false;
        let (prefix, identity) =
            decode_file_bounded_verified(&path, limit, b.len() as u64, &mut |p| {
                if updates.is_empty() {
                    // Substitute B before the worker opens the source.
                    std::fs::write(&path, &b).unwrap();
                } else if !restored && p >= 0.5 {
                    // Restore A after capture, before declaration parsing/decoding.
                    // Also cover in-place updates: pinning a handle alone is insufficient.
                    if replace_path {
                        std::fs::rename(&path, dir.file("moved.wav")).unwrap();
                    }
                    std::fs::write(&path, &a).unwrap();
                    restored = true;
                }
                updates.push(p);
                true
            })
            .unwrap();
        assert!(restored && updates.is_sorted());
        assert_eq!(updates.last(), Some(&1.));
        assert_eq!(rizz_media::hash_file(&path).unwrap(), before);
        assert_ne!(identity, Some(before));
        assert_eq!(identity, Some(blake3::hash(&b)));
        assert!(!prefix.truncated);
        assert_eq!(prefix.audio.buffer.channel(0), dc(-0.75, 4800).as_slice());
    }
}

#[test]
fn verified_prefix_streams_over_budget_and_withholds_limited_identities() {
    let dir = TempDir::new("verified-bounds");
    let path = dir.file("preview.wav");
    let bytes = wav_bytes(&[dc(0.25, 4800)], 48_000, WavFormat::Float32).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let len = bytes.len() as u64;
    let limit = DecodeLimit {
        max_frames: 4801,
        max_packets: 64,
    };
    for (budget, frames, packets, truncated) in [
        (0, 4801, 64, false),
        (len - 1, 4801, 64, false),
        (len - 1, 1000, 64, true),
        (len, 4800, 64, true),
        (len, 4801, 1, true),
    ] {
        let bounds = DecodeLimit {
            max_frames: frames,
            max_packets: packets,
        };
        let (prefix, identity) =
            decode_file_bounded_verified(&path, bounds, budget, &mut |_| true).unwrap();
        assert_eq!(identity, None);
        assert_eq!(prefix.truncated, truncated);
        let reference = decode_file_bounded(&path, bounds, &mut |_| true).unwrap();
        assert_eq!(prefix.audio.buffer, reference.audio.buffer);
    }
    std::fs::write(&path, &bytes[..bytes.len() - 64]).unwrap();
    assert!(matches!(
        decode_file_bounded_verified(&path, limit, len, &mut |_| true),
        Err(MediaError::Corrupt(_))
    ));
}

#[test]
fn verified_prefix_cancels_before_open_during_capture_and_during_decode() {
    let dir = TempDir::new("verified-cancel");
    let path = dir.file("preview.wav");
    let limit = DecodeLimit {
        max_frames: 96_001,
        max_packets: 1024,
    };
    assert!(matches!(
        decode_file_bounded_verified(&path, limit, 0, &mut |_| false),
        Err(MediaError::Cancelled)
    ));
    write_wav(&path, &[dc(0.25, 96_000)], 48_000, WavFormat::Float32).unwrap();
    for (budget, threshold) in [(1_000_000, 0.), (1_000_000, 0.5), (0, 0.)] {
        let mut last = 0.;
        let result = decode_file_bounded_verified(&path, limit, budget, &mut |p| {
            last = p;
            p <= threshold
        });
        assert!(matches!(result, Err(MediaError::Cancelled)));
        assert!(last > threshold && last < 1.);
        if budget > 0 && threshold == 0. {
            assert!(last < 0.5, "cancellation must interrupt snapshot capture");
        }
    }
}

#[test]
fn loop_preview_rejects_truncated_wav_but_a_six_second_prefix_still_plays() {
    use rizz_media::decode::{Preview, decode_preview};
    let dir = TempDir::new("loop-completion");
    let path = dir.file("cycle.wav");
    let cancel = std::sync::atomic::AtomicBool::default();
    let input = [sine(440., 0.25, 8000, 64_000), dc(-0.25, 64_000)];
    for format in [WavFormat::Float32, WavFormat::Int16] {
        let mut bytes = wav_bytes(&input, 8000, format).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let full = decode_preview(&path, Preview::Loop, &cancel).unwrap();
        assert_eq!(full.buffer.frames(), 64_000);
        assert_eq!(full.buffer.num_channels(), 2);
        // Many complete packets remain. The RIFF data declaration still
        // describes eight seconds, even if the demuxer reports a clean EOF.
        bytes.truncate(bytes.len() - 16_384);
        std::fs::write(&path, bytes).unwrap();
        assert!(
            matches!(decode_preview(&path, Preview::Loop, &cancel), Err(MediaError::Corrupt(e)) if e.contains("truncated PCM loop"))
        );
        let bounds = DecodeLimit {
            max_frames: 100_000,
            max_packets: 1024,
        };
        assert!(matches!(
            decode_file_bounded(&path, bounds, &mut |_| true),
            Err(MediaError::Corrupt(_))
        ));
        let prefix = decode_preview(&path, Preview::OneShot, &cancel).unwrap();
        for ch in 0..2 {
            assert_eq!(
                prefix.buffer.channel(ch),
                &full.buffer.channel(ch)[..48_000]
            );
        }
    }
}

#[test]
fn loop_preview_checks_flac_streaminfo_only_when_the_total_is_known() {
    use rizz_media::decode::{Preview, decode_preview};
    let dir = TempDir::new("loop-streaminfo");
    let path = dir.file("cycle.flac");
    let cancel = std::sync::atomic::AtomicBool::default();
    let mut bytes = flac_bytes(&[dc(0.25, 32_768)], 8000, 16).unwrap();
    let longer = flac_bytes(&[dc(0.25, 36_864)], 8000, 16).unwrap();
    // Both fixtures contain whole 4096-frame blocks. Preserve the longer
    // header but end on the exact boundary after eight valid blocks.
    std::fs::write(&path, &longer[..bytes.len()]).unwrap();
    assert!(decode_preview(&path, Preview::Loop, &cancel).is_err());
    let bounds = DecodeLimit {
        max_frames: 100_000,
        max_packets: 1024,
    };
    let short = decode_file_bounded(&path, bounds, &mut |_| true).unwrap();
    assert_eq!(short.audio.buffer.frames(), 32_768);
    assert!(
        short.truncated,
        "a complete packet is not a complete source"
    );
    let verified =
        || decode_file_bounded_verified(&path, bounds, 1_000_000, &mut |_| true).unwrap();
    assert_eq!(verified().1, None);
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(verified().1, Some(blake3::hash(&bytes)));
    // Zero in the 36-bit STREAMINFO total means unknown, not empty.
    bytes[21] &= 0xf0;
    bytes[22..26].fill(0);
    std::fs::write(&path, bytes).unwrap();
    let (unknown, identity) = verified();
    assert_eq!(unknown.audio.buffer.frames(), 32_768);
    assert_eq!(identity, None);
    let complete = decode_preview(&path, Preview::Loop, &cancel).unwrap();
    assert_eq!(complete.buffer.frames(), 32_768);
    assert_eq!(
        decode_file_bounded(&path, bounds, &mut |_| true)
            .unwrap()
            .audio
            .buffer,
        complete.buffer
    );
}

#[test]
fn preview_flac_caps_real_frames_at_packet_boundaries_without_limiting_import() {
    use rizz_media::decode::{Preview, decode_preview};
    use std::sync::atomic::AtomicBool;
    let dir = TempDir::new("preview-flac");
    let path = dir.file("long.flac");
    let cancel = AtomicBool::default();
    // Neither six nor 24 seconds coincides with a 4096-frame block at 8 kHz.
    for frames in [192_000, 192_001] {
        let left = sine(220., 0.5, 8000, frames);
        let right = noise(7, 0.25, frames);
        write_flac(&path, &[left, right], 8000, 16).unwrap();
        let shot = decode_preview(&path, Preview::OneShot, &cancel).unwrap();
        let full = decode_file(&path).unwrap();
        assert_eq!(full.buffer.frames(), frames);
        assert_eq!(shot.native_rate(), 8000);
        assert_eq!(shot.buffer.frames(), 48_000);
        for ch in 0..2 {
            assert_eq!(shot.buffer.channel(ch), &full.buffer.channel(ch)[..48_000]);
        }
        let cycle = decode_preview(&path, Preview::Loop, &cancel);
        if frames == 192_000 {
            assert_eq!(cycle.unwrap().buffer, full.buffer);
        } else {
            assert!(matches!(cycle, Err(MediaError::Unsupported(e)) if e.contains("24 seconds")));
        }
        std::fs::remove_file(&path).unwrap();
    }
    assert!(matches!(
        decode_preview(&path, Preview::OneShot, &AtomicBool::new(true)),
        Err(MediaError::Cancelled)
    ));
}

#[test]
fn flac_mono_short() {
    let dir = TempDir::new("flac-mono");
    let sig = dc(0.25, 100);
    let path = dir.file("m.flac");
    std::fs::write(
        &path,
        flac_bytes(std::slice::from_ref(&sig), 22_050, 16).unwrap(),
    )
    .unwrap();
    let d = decode_file(&path).unwrap();
    assert_eq!(d.native_rate(), 22_050);
    assert_eq!(d.buffer.num_channels(), 1);
    assert_close(d.buffer.channel(0), &sig, 2.0 / 32767.0, "mono flac");
}

#[test]
fn more_than_two_channels_keeps_first_two_with_warning() {
    let dir = TempDir::new("multich");
    let chans: Vec<Vec<f32>> = (0..4).map(|c| dc(0.1 * (c + 1) as f32, 256)).collect();
    let path = dir.file("quad.wav");
    write_wav(&path, &chans, 48_000, WavFormat::Float32).unwrap();
    let d = decode_file(&path).unwrap();
    assert_eq!(d.source_channels, 4);
    assert_eq!(d.buffer.num_channels(), 2);
    assert_close(d.buffer.channel(0), &chans[0], 1e-7, "ch0");
    assert_close(d.buffer.channel(1), &chans[1], 1e-7, "ch1");
    assert_eq!(
        d.warnings,
        vec![MediaWarning::ChannelsDropped { source_channels: 4 }]
    );
}

#[test]
fn corrupt_files_are_errors() {
    let dir = TempDir::new("corrupt");

    // Random bytes: not a recognised format.
    let garbage = dir.file("garbage.wav");
    let bytes: Vec<u8> = noise(1, 1.0, 4096)
        .iter()
        .map(|x| (x * 127.0) as i8 as u8)
        .collect();
    std::fs::write(&garbage, bytes).unwrap();
    let e = decode_file(&garbage).unwrap_err();
    assert!(
        matches!(e, MediaError::Unsupported(_) | MediaError::Corrupt(_)),
        "{e:?}"
    );

    // A WAV header cut off in the middle of the fmt chunk.
    let full = wav_bytes(&[dc(0.5, 64)], 48_000, WavFormat::Int16).unwrap();
    let truncated = dir.file("truncated.wav");
    std::fs::write(&truncated, &full[..20]).unwrap();
    let e = decode_file(&truncated).unwrap_err();
    assert!(
        matches!(e, MediaError::Unsupported(_) | MediaError::Corrupt(_)),
        "{e:?}"
    );

    // Empty file.
    let empty = dir.file("empty.flac");
    std::fs::write(&empty, b"").unwrap();
    assert!(decode_file(&empty).is_err());

    // FLAC with a damaged STREAMINFO (zero sample rate / garbage after magic).
    let mut flac = flac_bytes(&[dc(0.5, 5000)], 44_100, 16).unwrap();
    for b in &mut flac[8..42] {
        *b = 0xFF;
    }
    let bad_flac = dir.file("bad.flac");
    std::fs::write(&bad_flac, &flac).unwrap();
    assert!(decode_file(&bad_flac).is_err());

    // Missing file: I/O error.
    let e = decode_file(&dir.file("does-not-exist.wav")).unwrap_err();
    assert!(matches!(e, MediaError::Io(_)), "{e:?}");
    // The message is user-presentable.
    assert!(e.to_string().contains("could not be read"));
}
