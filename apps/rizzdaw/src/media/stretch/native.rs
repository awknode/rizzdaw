//! Immutable handles on the UI; all pool operations (even hits) on the worker.
use super::{DecodedBuffer, MediaRef};
use rizz_media::stream::{Error, PagePool, Request, Source};
use std::sync::Arc;

pub(crate) enum Native {
    Resident(Arc<DecodedBuffer>),
    Paged(Source),
}

pub(super) fn check(active: &dyn Fn() -> bool) -> Result<(), String> {
    active()
        .then_some(())
        .ok_or_else(|| "Stretch cancelled.".into())
}

impl Native {
    pub(super) fn verify(&self, media: &MediaRef) -> Result<(), String> {
        let valid = match self {
            Self::Resident(buffer) => {
                buffer.sample_rate() == media.native_rate()
                    && buffer.frames() as u64 == media.length_frames()
                    && buffer.num_channels() == usize::from(media.channels().min(2))
            }
            Self::Paged(source) => {
                source.rate() == media.native_rate()
                    && source.frames() == media.length_frames()
                    && source.channels() == usize::from(media.channels())
                    && Some(source.hash()) == rizz_media::hash::from_hex(media.content_hash())
            }
        };
        valid
            .then_some(())
            .ok_or_else(|| "Source changed. Locate the original audio.".into())
    }

    /// Preserve the direct resident slice. For paged audio copy only available
    /// frames, once, and let `process` pad the logical length before reversal.
    pub(super) fn with_trim<T>(
        &self,
        offset: usize,
        frames: usize,
        active: &dyn Fn() -> bool,
        run: impl FnOnce(&DecodedBuffer, usize) -> Result<T, String>,
    ) -> Result<T, String> {
        check(active)?;
        let result = match self {
            Self::Resident(buffer) => run(buffer, offset)?,
            Self::Paged(source) => {
                let failure = |e: Error| format!("{}: {e}", source.path().display());
                let (mut pool, mut reader) = PagePool::new(1, 1).map_err(failure)?;
                let trim = read(source, offset, frames, &mut pool, &mut reader, active)
                    .map_err(failure)?;
                check(active)?;
                let result = run(&trim, 0)?;
                // Detect replacement during DSP/write without reading PCM twice.
                let last = (offset + trim.frames() - 1) as i64;
                if !matches!(
                    pool.request(source, last).map_err(failure)?,
                    Request::Ready(_)
                ) {
                    return Err("Lost the verified source page.".into());
                }
                result
            }
        };
        check(active)?;
        Ok(result)
    }
}

fn read(
    source: &Source,
    offset: usize,
    frames: usize,
    pool: &mut PagePool,
    reader: &mut rizz_media::stream::Reader,
    active: &dyn Fn() -> bool,
) -> Result<DecodedBuffer, Error> {
    let available = usize::try_from(source.frames())
        .map_err(|_| Error::Range)?
        .checked_sub(offset)
        .ok_or(Error::Range)?;
    let count = frames.min(available);
    if count == 0 {
        return Err(Error::Range);
    }
    let mut channels: Vec<_> = (0..source.channels())
        .map(|_| Vec::with_capacity(count))
        .collect();
    let mut copied = 0;
    while copied < count {
        if !active() {
            return Err(Error::Cancelled);
        }
        let frame = offset + copied;
        // Private cold slot, monotonically increasing pages, one outstanding job.
        let Request::Queued(key) = pool.request(source, frame as i64)? else {
            return Err(Error::Busy);
        };
        if !reader.step()? {
            return Err(Error::Disconnected);
        }
        if !active() {
            pool.invalidate();
        }
        let completion = pool.poll()?.ok_or(Error::Disconnected)?;
        if completion.key != key {
            return Err(Error::Changed);
        }
        let lease = completion.result?;
        let start = frame
            .checked_sub(lease.first_frame() as usize)
            .ok_or(Error::Range)?;
        let n = (count - copied).min(lease.frames().saturating_sub(start));
        if n == 0 {
            return Err(Error::Range);
        }
        for (ch, dst) in channels.iter_mut().enumerate() {
            dst.extend_from_slice(
                lease
                    .channel(ch)
                    .get(start..start + n)
                    .ok_or(Error::Range)?,
            );
        }
        copied += n;
    }
    DecodedBuffer::new(channels, source.rate()).ok_or(Error::Range)
}
