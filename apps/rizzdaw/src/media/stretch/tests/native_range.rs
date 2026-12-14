//! T-197 reference cases. The resident Edit is the oracle; the test worker
//! drives M1 directly, without a session, playback plan or audio device.
use super::super::{Edit, Native, write};
use rizz_core::{Clip, ClipId, Samples, TempoBpm, Ticks, TrackId};
use rizz_media::stream::{Error, Fallback, PagePool, Request, Selection, Source, scan};
use rizz_media::stretch::{Transform, estimate, process};
use rizz_media::{DecodedBuffer, ImportOptions, decode_file, hash_file, import_blocking};
use rizzdaw_cli::Staging;
use std::{fs, io::ErrorKind, path::Path, sync::Arc};

const RATE: u32 = 44_100;
const FRAMES: usize = 24_613; // Three pages and 37 frames.
const OFFSET: usize = 8_189;
const INPUT: usize = 9_187;

fn stereo() -> Staging {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    // Distinct, exactly representable frame numbers. Neither channel is silent.
    let left: Vec<_> = (1..=FRAMES).map(|i| i as f32 / 32_768.).collect();
    let right = left.iter().rev().map(|x| -x).collect();
    let file = fs::File::create_new(dir.path().join("source.wav")).unwrap();
    write(file, RATE, &[left, right]).unwrap();
    dir
}

fn paged(path: &Path, rate: u32) -> Source {
    let hash = hash_file(path).unwrap();
    let Selection::Paged { source, .. } = scan(path, rate, Some(hash), |_| true).unwrap() else {
        panic!("fixture must exercise the paged reader");
    };
    assert_eq!(source.hash(), hash);
    eprintln!("{rate} Hz fixture BLAKE3: {hash}");
    source
}

fn edit(path: &Path, offset: usize, input_ticks: i64, output_ticks: i64) -> Edit {
    let media = import_blocking(path, &ImportOptions::default())
        .unwrap()
        .media_ref()
        .unwrap();
    let clip = Clip::new(ClipId::new(), media.id(), Ticks(16), Ticks(input_ticks))
        .unwrap()
        .with_source_offset(Samples(offset as i64))
        .unwrap();
    Edit {
        track: TrackId::new(),
        ticket: None,
        publish: None,
        media: Arc::new(media),
        original: Arc::new(clip),
        tempo: TempoBpm::DEFAULT,
        length: Ticks(output_ticks),
        transform: Transform::default(),
    }
}

// One cold slot forces release between pages. Stop at physical EOF: process
// owns padding and reversal, while estimate must see only real samples.
fn read_trim(
    source: &Source,
    offset: usize,
    frames: usize,
    mut before_poll: impl FnMut(usize, &mut PagePool),
) -> Result<DecodedBuffer, Error> {
    let (mut pool, mut reader) = PagePool::new(1, 1)?;
    let available = (source.frames() as usize)
        .checked_sub(offset)
        .ok_or(Error::Range)?;
    let count = frames.min(available);
    if count == 0 {
        return Err(Error::Range);
    }
    let mut channels = vec![Vec::new(); source.channels()];
    let mut copied = 0;
    while copied < count {
        let frame = offset + copied;
        let Request::Queued(key) = pool.request(source, frame as i64)? else {
            panic!("each page must be read once");
        };
        assert!(reader.step()?);
        before_poll(key.page, &mut pool);
        let completion = pool.poll()?.unwrap();
        assert_eq!(completion.key, key);
        let lease = completion.result?;
        let start = frame - lease.first_frame() as usize;
        let n = (count - copied).min(lease.frames() - start);
        assert!(n > 0);
        for (index, dst) in channels.iter_mut().enumerate() {
            dst.extend_from_slice(&lease.channel(index)[start..start + n]);
        }
        copied += n;
    }
    assert_eq!(pool.stats().leases, 0);
    Ok(DecodedBuffer::new(channels, source.rate()).unwrap())
}

#[test]
fn unaligned_native_trim_rebased_to_zero_matches_resident_print() {
    let dir = stereo();
    let path = dir.path().join("source.wav");
    let whole = decode_file(&path).unwrap().buffer;
    let edit = edit(&path, OFFSET, 400, 600);
    // 120 BPM, 44.1 kHz: ticks 16, 416, 616 round to 368, 9555, 14149.
    // Rounding 400 ticks in isolation would give 9188 instead of 9187.
    assert_eq!(edit.range().unwrap(), (OFFSET, INPUT, 13_781));

    let source = paged(&path, RATE);
    let mut pages = Vec::new();
    let trim = read_trim(&source, OFFSET, INPUT, |p, _| pages.push(p)).unwrap();
    assert_eq!(pages, [0, 1, 2]);
    assert_eq!((trim.sample_rate(), trim.num_channels()), (RATE, 2));
    for ch in 0..2 {
        assert_eq!(trim.channel(ch), &whole.channel(ch)[8_189..17_376]);
    }
    let pcm = process(&trim, 0, INPUT, 13_781, &edit.transform).unwrap();
    let reference = edit
        .render(
            &Native::Resident(Arc::new(whole)),
            dir.path().to_owned(),
            &|| true,
        )
        .unwrap();
    let actual = edit
        .render(&Native::Paged(source), dir.path().to_owned(), &|| true)
        .unwrap();
    assert_eq!(hash_file(&reference).unwrap(), hash_file(&actual).unwrap());
    let printed = dir.path().join("range.wav");
    write(
        fs::File::create_new(&printed).unwrap(),
        trim.sample_rate(),
        &pcm,
    )
    .unwrap();
    assert_eq!(hash_file(&reference).unwrap(), hash_file(&printed).unwrap());
}

#[test]
fn partial_last_page_is_padded_before_reverse_but_eof_start_is_invalid() {
    let dir = stereo();
    let path = dir.path().join("source.wav");
    let whole = decode_file(&path).unwrap().buffer;
    let source = paged(&path, RATE);
    let trim = read_trim(&source, 24_573, INPUT, |_, _| {}).unwrap();
    assert_eq!(trim.frames(), 40);
    for reverse in [false, true] {
        let mut request = edit(&path, 24_573, 400, 400);
        request.transform.reverse = reverse;
        let pcm = process(&trim, 0, INPUT, INPUT, &request.transform).unwrap();
        assert_eq!(
            pcm,
            request
                .audio(&Native::Paged(source.clone()), &|| true)
                .unwrap()
        );
        assert_eq!(
            pcm,
            process(&whole, 24_573, INPUT, INPUT, &request.transform).unwrap()
        );
        for (ch, samples) in pcm.iter().enumerate() {
            let mut expected = whole.channel(ch)[24_573..].to_vec();
            expected.resize(INPUT, 0.);
            if reverse {
                expected.reverse();
            }
            assert_eq!(samples, &expected);
        }
    }
    assert!(edit(&path, FRAMES, 400, 400).range().is_err());
    assert!(matches!(
        read_trim(&source, FRAMES, INPUT, |_, _| {}),
        Err(Error::Range)
    ));
}

#[test]
fn input_and_output_limits_apply_before_clipping_to_physical_eof() {
    let dir = stereo();
    let path = dir.path().join("source.wav");
    // 400,000 ticks fits, 800,000 exceeds 16 million native frames. Both
    // ratios are allowed; neither operation should allocate a padded trim.
    for (input, output) in [(400_000, 800_000), (800_000, 400_000)] {
        assert!(edit(&path, OFFSET, input, output).range().is_err());
    }
}

#[test]
fn mismatched_device_rate_falls_back_and_keeps_native_trim() {
    let dir = stereo();
    let path = dir.path().join("source.wav");
    let expected = hash_file(&path).unwrap();
    assert!(matches!(
        scan(&path, 48_000, Some(expected), |_| true),
        Ok(Selection::Resident(Fallback::Resample))
    ));
    let options = ImportOptions {
        engine_rate: Some(48_000),
        ..Default::default()
    };
    let imported = import_blocking(&path, &options).unwrap();
    assert_eq!(imported.hash, expected);
    assert_eq!(imported.resampled.unwrap().sample_rate(), 48_000);
    let request = edit(&path, OFFSET, 400, 400);
    assert_eq!(request.range().unwrap(), (OFFSET, INPUT, INPUT));
    let pcm = request
        .audio(&Native::Resident(imported.native), &|| true)
        .unwrap();
    assert_eq!(pcm[0][0], 8_190. / 32_768.);
    assert_eq!(pcm[0].len(), INPUT);
}

#[test]
fn mono_estimate_uses_only_the_selected_beats() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("beats.wav");
    let mut beats = vec![0.; OFFSET + 96_000];
    for beat in beats[OFFSET..].chunks_mut(24_000) {
        beat[..240].fill(0.5);
    }
    write(fs::File::create_new(&path).unwrap(), 48_000, &[beats]).unwrap();
    let whole = decode_file(&path).unwrap().buffer;
    let trim = read_trim(&paged(&path, 48_000), OFFSET, 96_000, |_, _| {}).unwrap();
    assert_eq!(trim.num_channels(), 1);
    let result = estimate(&trim, 0, 96_000);
    assert_eq!(result.bpm, Some(120.));
    assert_eq!(result, estimate(&whole, OFFSET, 96_000));
    let request = edit(&path, OFFSET, 3840, 3840);
    assert_eq!(
        result,
        request
            .estimate(&Native::Paged(paged(&path, 48_000)), &|| true)
            .unwrap()
    );
}

#[test]
fn missing_file_discards_partial_trim() {
    let dir = stereo();
    let path = dir.path().join("source.wav");
    let source = paged(&path, RATE);
    let result = read_trim(&source, OFFSET, INPUT, |page, _| {
        if page == 1 {
            fs::remove_file(&path).unwrap();
        }
    });
    assert!(matches!(result, Err(Error::Io(e)) if e.kind() == ErrorKind::NotFound));
}

#[test]
fn replaced_file_rejects_pending_page_and_reopen_with_saved_hash() {
    let dir = stereo();
    let path = dir.path().join("source.wav");
    let source = paged(&path, RATE);
    let result = read_trim(&source, OFFSET, INPUT, |page, _| {
        if page == 1 {
            // Valid, different length so detection never depends on clock granularity.
            write(
                fs::File::create(&path).unwrap(),
                RATE,
                &[vec![0.25; FRAMES + 1]],
            )
            .unwrap();
        }
    });
    assert!(matches!(result, Err(Error::Changed)));
    assert!(matches!(
        scan(&path, RATE, Some(source.hash()), |_| true),
        Err(Error::Changed)
    ));
}

#[test]
fn cancellation_after_final_read_prevents_publication() {
    let dir = stereo();
    let source = paged(&dir.path().join("source.wav"), RATE);
    let result = read_trim(&source, OFFSET, INPUT, |page, pool| {
        if page == 2 {
            pool.invalidate();
        }
    });
    assert!(matches!(result, Err(Error::Cancelled)));
    assert_eq!(
        read_trim(&source, OFFSET, INPUT, |_, _| {})
            .unwrap()
            .frames(),
        INPUT
    );
}

#[test]
fn worker_checks_cancellation_and_revalidates_after_processing() {
    use std::cell::Cell;
    let dir = stereo();
    let path = dir.path().join("source.wav");
    let source = Native::Paged(paged(&path, RATE));
    let request = edit(&path, OFFSET, 400, 600);
    let checks = Cell::new(0);
    let active = || {
        checks.set(checks.get() + 1);
        checks.get() < 4
    };
    let folder = dir.path().join("Prints");
    assert!(request.render(&source, folder.clone(), &active).is_err());
    assert!(!folder.exists());

    // Change the file after the last sample was copied. The final ready-page
    // check must discard even a completely processed result.
    let result = request.transform(&source, &|| true, |pcm| {
        assert_eq!(pcm[0].len(), 13_781);
        fs::remove_file(&path).unwrap();
        Ok(pcm)
    });
    assert!(result.is_err());
    assert!(request.estimate(&source, &|| true).is_err());
}

#[test]
fn same_shape_different_hash_is_not_a_valid_paged_binding() {
    let dir = stereo();
    let path = dir.path().join("source.wav");
    let request = edit(&path, OFFSET, 400, 600);
    write(
        fs::File::create(&path).unwrap(),
        RATE,
        &[vec![0.25; FRAMES], vec![0.5; FRAMES]],
    )
    .unwrap();
    let replacement = Native::Paged(paged(&path, RATE));
    assert!(request.audio(&replacement, &|| true).is_err());
    assert!(request.estimate(&replacement, &|| true).is_err());
}
