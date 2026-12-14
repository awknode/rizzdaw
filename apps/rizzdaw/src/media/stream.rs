//! Reopen/Locate only. The saved digest is mandatory; a failed scan is never
//! permission to play an unverified resident copy.
use super::*;
use rizz_media::import::VerifiedSnapshot;
use rizz_media::stream::{Fallback, PAGE_FRAMES, PagePool, Request, Selection, Source, scan};
use std::sync::{Mutex, Weak};

// Also serializes against a previous project's detached import. Don't hold
// this on the UI or during resident decode, playback or plan preparation.
static SCAN: Mutex<()> = Mutex::new(());

pub(super) fn reopen(
    path: &Path,
    media: &MediaRef,
    options: ImportOptions,
    cache: &MediaCache,
    budget: &Weak<Mutex<u128>>,
    reuse_peaks: bool,
) -> Result<Decoded, String> {
    let rate = options.engine_rate.ok_or("Missing engine rate")?;
    let expected = media
        .content_hash()
        .as_str()
        .parse()
        .map_err(|_| "Invalid saved digest")?;
    let guard = SCAN.lock().map_err(|_| "WAV scanner stopped")?;
    let current = || budget.strong_count() != 0;
    let reason = match scan(path, rate, Some(expected), |_| current()).map_err(|e| e.to_string())? {
        Selection::Paged { source, peaks } => {
            if source.frames() != media.length_frames()
                || source.channels() != usize::from(media.channels())
                || source.rate() != media.native_rate()
            {
                return Err("Verified WAV disagrees with saved audio format".into());
            }
            let mut warnings = Vec::new();
            if let Some(store) = options.peaks
                && let Err(e) = rizz_media::write_peaks(store.dir(), &source.hash(), &peaks)
            {
                warnings.push(format!("Cannot cache waveform: {e}"));
            }
            drop(peaks);
            let bins = if reuse_peaks {
                Vec::new()
            } else {
                atlas(&source, current).map_err(|e| e.to_string())?
            };
            return Ok(Decoded {
                media: media.clone().with_path_absolute(path.to_string_lossy()),
                name: path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                bins,
                warnings,
                generated: Unpublished(None),
                paged: Some(source),
            });
        }
        Selection::Resident(reason) => reason,
    };
    drop(guard);
    // Admission estimate for saved fallbacks across the project. Native
    // and engine-rate buffers may coexist; the decoder keeps <=2 channels.
    let native = u128::from(media.length_frames());
    let extra = if rate == media.native_rate() {
        0
    } else {
        (native * u128::from(rate)).div_ceil(u128::from(media.native_rate()))
    };
    let bytes_per_frame = 4 * u128::from(media.channels().min(2));
    let cost = (native + extra) * bytes_per_frame;
    let budget = budget.upgrade().ok_or("Project closed")?;
    let mut fallback_bytes = budget.lock().map_err(|_| "Resident decoder stopped")?;
    // Each fallback holds the project's budget lock through publication.
    // Only PCM stays charged; the snapshot is dropped before resampling,
    // so the temporary space can also cover the resampler's native copy.
    let remaining = (512u128 * 1024 * 1024)
        .checked_sub(*fallback_bytes + cost)
        .filter(|&free| extra == 0 || free >= native * bytes_per_frame)
        .ok_or_else(|| format!("Resident fallback ({reason:?}) exceeds 512 MiB reopen budget"))?;
    let snapshot = VerifiedSnapshot::capture(path, media, remaining as u64)
        .map_err(|e| format!("Resident fallback ({reason:?}, 512 MiB budget): {e}"))?;
    // Check ordinary WAV geometry before decode where a header is available.
    // Some formats supported by the resident decoder lack a Hound reader.
    if matches!(reason, Fallback::Resample | Fallback::Short)
        && let Ok(wav) = hound::WavReader::new(snapshot.bytes())
        && (wav.spec().sample_rate != media.native_rate()
            || wav.spec().channels != media.channels()
            || u64::from(wav.duration()) != media.length_frames())
    {
        return Err("Verified WAV disagrees with saved audio format".into());
    }

    let output = snapshot
        .import(ImportOptions {
            cache: None,
            ..options
        })
        .map_err(|e| e.to_string())?;
    let mut file = finish_decode(output, Some(media), cache, reuse_peaks)?;
    *fallback_bytes += cost;
    file.warnings
        .push(format!("{}: resident audio ({reason:?})", file.name));
    Ok(file)
}

// The desktop atlas needs exact 16-frame RMS as well as min/max. Re-read
// one verified page at a time rather than stretching 64-frame disk peaks.
fn atlas(
    source: &Source,
    current: impl Fn() -> bool,
) -> Result<Vec<PeakBin>, rizz_media::stream::Error> {
    use rizz_media::stream::Error;
    let (mut pool, mut reader) = PagePool::new(1, 1)?;
    let mut bins = Vec::new();
    bins.try_reserve_exact((source.frames() as usize).div_ceil(PeakAtlas::BASE_SPP as usize))
        .map_err(|_| Error::Invalid("waveform too large"))?;
    for frame in (0..source.frames()).step_by(PAGE_FRAMES) {
        if !current() {
            return Err(Error::Cancelled);
        }
        let page = match pool.request(source, frame as i64)? {
            Request::Ready(page) => page,
            Request::Queued(_) => {
                reader.step()?;
                pool.poll()?.ok_or(Error::Disconnected)?.result?
            }
            Request::Pending(_) => return Err(Error::Busy),
        };
        append_bins(&mut bins, page.frames(), page.channels(), |c| {
            page.channel(c)
        });
    }
    Ok(bins)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paged_fallback_charges_snapshot_only_while_importing() {
        let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let path = root.path().join("short.wav");
        let mut wav = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                sample_rate: 48000,
                channels: 1,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for _ in 0..512 {
            wav.write_sample(4096_i16).unwrap();
        }
        wav.finalize().unwrap();
        let id = MediaId::new();
        let media = MediaRef::new(
            id,
            path.to_string_lossy(),
            rizz_media::to_hex(&rizz_media::hash_file(&path).unwrap()),
            1,
            48000,
            512,
        )
        .unwrap();
        let cache = MediaCache::new();
        let encoded = u128::from(path.metadata().unwrap().len());
        let pcm = 512 * 4;
        let limit = 512u128 * 1024 * 1024;
        let initial = limit - pcm - encoded;
        let used = Arc::new(Mutex::new(initial + 1));
        let load = || {
            reopen(
                &path,
                &media,
                ImportOptions {
                    engine_rate: Some(48000),
                    ..Default::default()
                },
                &cache,
                &Arc::downgrade(&used),
                false,
            )
        };
        assert!(load().is_err());
        assert!(cache.native(id).is_none());
        assert_eq!(*used.lock().unwrap(), initial + 1);
        *used.lock().unwrap() = initial;
        load().unwrap();
        assert_eq!(*used.lock().unwrap(), initial + pcm);
        assert_eq!(cache.get(id, 48000).unwrap().frames(), 512);
    }
}
