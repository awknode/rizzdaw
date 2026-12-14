//! Reopen/Locate only. The saved digest is mandatory; a failed scan is never
//! permission to play an unverified resident copy.
use super::*;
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
    let cost = (native + extra) * 4 * u128::from(media.channels().min(2));
    let budget = budget.upgrade().ok_or("Project closed")?;
    let mut fallback_bytes = budget.lock().map_err(|_| "Resident decoder stopped")?;
    if *fallback_bytes + cost > 512 * 1024 * 1024 {
        return Err(format!(
            "Resident fallback ({reason:?}) exceeds 512 MiB reopen budget"
        ));
    }
    // Resident selection can return after just the format header. Verify
    // the entire candidate before allocating PCM, even on the first open
    // or Locate when there is no previously registered waveform.
    if rizz_media::hash_file(path).map_err(|e| e.to_string())? != expected {
        return Err("Content hash changed. Locate the original file.".into());
    }
    // Check ordinary WAV geometry before decode where a header is available.
    // Some formats supported by the resident decoder lack a Hound reader.
    if matches!(reason, Fallback::Resample | Fallback::Short)
        && let Ok(wav) = hound::WavReader::open(path)
        && (wav.spec().sample_rate != media.native_rate()
            || wav.spec().channels != media.channels()
            || u64::from(wav.duration()) != media.length_frames())
    {
        return Err("Verified WAV disagrees with saved audio format".into());
    }

    // The shared importer checks the digest again. Stage its Arc handles
    // privately until the decoded native format also matches the estimate.
    let staged = MediaCache::new();
    let mut file = decode_resident(
        path,
        Some(media),
        ImportOptions {
            cache: None,
            ..options
        },
        &staged,
        reuse_peaks,
    )?;
    if file.media.native_rate() != media.native_rate()
        || file.media.length_frames() != media.length_frames()
        || file.media.channels() != media.channels()
    {
        return Err("Verified audio disagrees with saved audio format".into());
    }
    let native = staged.native(media.id()).ok_or("Missing native decode")?;
    let ready = staged
        .get(media.id(), rate)
        .ok_or("Missing playback decode")?;
    cache.insert_native(media.id(), native);
    cache.insert(media.id(), ready);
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
