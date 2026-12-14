use super::{Error, Fallback, PAGE_FRAMES, Selection, pyramid};
use blake3::Hash;
use std::fs::{self, File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

pub(super) const SCRATCH: usize = PAGE_FRAMES * 2 * 8;
pub(super) type Planes = [Vec<f32>; 2];
pub(super) fn planes() -> Planes {
    std::array::from_fn(|_| vec![0.; PAGE_FRAMES])
}

/// Scan once, hashing exactly the bytes used for page verification and native
/// peaks (including non-audio chunks and padding in the file hash). `progress`
/// returns false to cancel. Files of one page or less stay resident. A fallback
/// is *not* verification: use the normal import checks for those files.
pub fn scan(
    path: &Path,
    engine_rate: u32,
    expected: Option<Hash>,
    mut progress: impl FnMut(f32) -> bool,
) -> Result<Selection, Error> {
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() < 12 {
        return Ok(Selection::Resident(Fallback::Container));
    }
    let stamp = Stamp::new(meta)?;
    let mut hash = blake3::Hasher::new();
    let mut pos = 0u64;
    let mut take = |buf: &mut [u8]| -> Result<(), Error> {
        if !progress(pos as f32 / stamp.len as f32) {
            return Err(Error::Cancelled);
        }
        file.read_exact(buf)?;
        hash.update(buf);
        pos += buf.len() as u64;
        Ok(())
    };
    let mut header = [0; 12];
    take(&mut header)?;
    if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
        return Ok(Selection::Resident(Fallback::Container));
    }
    let size = |h: &[u8]| u64::from(u32::from_le_bytes([h[4], h[5], h[6], h[7]]));
    if size(&header) + 8 != stamp.len {
        return Err(Error::Invalid("RIFF length"));
    }
    let mut scratch = vec![0u8; SCRATCH];
    let mut remaining = stamp.len - 12;
    let mut format = None;
    let mut data = None;
    while remaining != 0 {
        if remaining < 8 {
            return Err(Error::Invalid("incomplete chunk header"));
        }
        let mut chunk = [0; 8];
        take(&mut chunk)?;
        remaining -= 8;
        let len = size(&chunk);
        let padded = len + len % 2;
        if padded > remaining {
            return Err(Error::Invalid("truncated chunk"));
        }
        let consumed = match &chunk[..4] {
            b"fmt " => {
                if format.is_some() {
                    return Err(Error::Invalid("multiple formats"));
                }
                let buf = &mut scratch[..len.min(40) as usize];
                take(buf)?;
                let fmt = match Format::parse(buf, len)? {
                    Ok(fmt) => fmt,
                    Err(why) => return Ok(Selection::Resident(why)),
                };
                if fmt.rate != engine_rate {
                    return Ok(Selection::Resident(Fallback::Resample));
                }
                format = Some(fmt);
                buf.len() as u64
            }
            b"data" => {
                if data.is_some() {
                    return Err(Error::Invalid("multiple data chunks"));
                }
                let fmt = format.ok_or(Error::Invalid("data before fmt"))?;
                if len == 0 || len % fmt.align as u64 != 0 {
                    return Err(Error::Invalid("empty or partial frame"));
                }
                let frames = len / fmt.align as u64;
                if frames <= PAGE_FRAMES as u64 {
                    return Ok(Selection::Resident(Fallback::Short));
                }
                let mut peaks = pyramid::Builder::new(fmt.channels, frames);
                let mut pages = Vec::with_capacity((frames as usize).div_ceil(PAGE_FRAMES));
                let mut pcm = planes();
                for start in (0..frames as usize).step_by(PAGE_FRAMES) {
                    let n = PAGE_FRAMES.min(frames as usize - start);
                    let buf = &mut scratch[..n * fmt.align];
                    take(buf)?;
                    pages.push(blake3::hash(buf));
                    fmt.decode(buf, &mut pcm)?;
                    peaks.push(&pcm, n);
                }
                data = Some((fmt, stamp.len - remaining, frames, pages, peaks));
                len
            }
            _ => 0,
        };
        // Include all auxiliary bytes without allocating for an unknown chunk.
        let mut skip = padded - consumed;
        while skip > 0 {
            let n = skip.min(SCRATCH as u64) as usize;
            take(&mut scratch[..n])?;
            skip -= n as u64;
        }
        remaining -= padded;
    }
    let (format, offset, frames, pages, peaks) = data.ok_or(Error::Invalid("missing data"))?;
    let hash = hash.finalize();
    if expected.is_some_and(|h| h != hash) {
        return Err(Error::Changed);
    }
    let peaks = peaks.finish(hash)?;
    if !progress(1.) {
        return Err(Error::Cancelled);
    }
    let source = Source(Arc::new(Index {
        changed: AtomicBool::new(false),
        path: path.to_owned(),
        stamp,
        format,
        offset,
        frames,
        pages,
        hash,
    }));
    source.validate()?;
    Ok(Selection::Paged { source, peaks })
}

// Revalidate the binding as well as hashing every page read. A cached lease
// always refers to immutable bytes from the verified snapshot.
#[derive(PartialEq)]
struct Stamp {
    len: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
    #[cfg(unix)]
    unix: (u64, u64, i64, i64),
}

impl Stamp {
    fn new(m: Metadata) -> Result<Self, Error> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            len: m.len(),
            modified: m.modified()?,
            created: m.created().ok(),
            #[cfg(unix)]
            unix: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
        })
    }
}

/// Cheap handle to a verified input; retains no decoded samples or file handle.
#[derive(Clone)]
pub struct Source(Arc<Index>);

struct Index {
    // One-way latch per scan, shared across pools and every clone. A fresh
    // scan creates a new binding, even if it produces the same content hash.
    changed: AtomicBool,
    path: PathBuf,
    stamp: Stamp,
    hash: Hash,
    format: Format,
    offset: u64,
    frames: u64,
    pages: Vec<Hash>,
}

impl Source {
    pub fn hash(&self) -> Hash {
        self.0.hash
    }
    pub fn rate(&self) -> u32 {
        self.0.format.rate
    }
    pub fn channels(&self) -> usize {
        self.0.format.channels
    }
    pub fn frames(&self) -> u64 {
        self.0.frames
    }
    pub fn path(&self) -> &Path {
        &self.0.path
    }
    pub fn index_bytes(&self) -> usize {
        self.0.pages.capacity() * size_of::<Hash>()
    }

    /// Has a reader already detected a change to this scan? Shared by all
    /// clones. This only reads the latch; it does not check the filesystem.
    pub fn is_invalidated(&self) -> bool {
        self.0.changed.load(Ordering::Acquire)
    }

    // Simulate a filesystem that cannot distinguish changed bytes by metadata.
    #[cfg(test)]
    pub(super) fn simulate_matching_stamp(&mut self) {
        let stamp = Stamp::new(fs::metadata(self.path()).unwrap()).unwrap();
        Arc::get_mut(&mut self.0).unwrap().stamp = stamp;
    }

    pub(super) fn same_binding(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn changed(&self) -> Error {
        self.0.changed.store(true, Ordering::Release);
        Error::Changed
    }

    fn check_stamp(&self, metadata: Metadata) -> Result<(), Error> {
        if Stamp::new(metadata)? != self.0.stamp {
            return Err(self.changed());
        }
        if self.is_invalidated() {
            return Err(Error::Changed);
        }
        Ok(())
    }

    pub(super) fn validate(&self) -> Result<(), Error> {
        if self.is_invalidated() {
            return Err(Error::Changed);
        }
        self.check_stamp(fs::metadata(self.path())?)
    }

    pub(super) fn read(
        &self,
        page: usize,
        scratch: &mut [u8],
        dst: &mut Planes,
    ) -> Result<usize, Error> {
        let index = &self.0;
        let digest = index.pages.get(page).ok_or(Error::Range)?;
        let start = (page * PAGE_FRAMES) as u64;
        let frames = (index.frames - start).min(PAGE_FRAMES as u64) as usize;
        let mut file = File::open(&index.path)?;
        self.check_stamp(file.metadata()?)?;
        file.seek(SeekFrom::Start(
            index.offset + start * index.format.align as u64,
        ))?;
        let raw = &mut scratch[..frames * index.format.align];
        if let Err(err) = file.read_exact(raw) {
            if err.kind() == std::io::ErrorKind::UnexpectedEof {
                self.0.changed.store(true, Ordering::Release);
            }
            return Err(err.into());
        }
        if blake3::hash(raw) != *digest {
            return Err(self.changed());
        }
        index.format.decode(raw, dst)?;
        Ok(frames)
    }
}

#[derive(Clone, Copy)]
struct Format {
    rate: u32,
    channels: usize,
    align: usize,
    float: bool,
}

impl Format {
    // The caller provides the first min(chunk_len, 40) bytes of fmt.
    fn parse(bytes: &[u8], len: u64) -> Result<Result<Self, Fallback>, Error> {
        if len < 16 || len == 17 {
            return Err(Error::Invalid("short fmt"));
        }
        let word = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        let dword = |i| u32::from(word(i)) | (u32::from(word(i + 2)) << 16);
        let mut tag = word(0);
        let channels = usize::from(word(2));
        let rate = dword(4);
        let align = usize::from(word(12));
        let bits = word(14);
        if channels == 0 || rate == 0 {
            return Err(Error::Invalid("zero channels or rate"));
        }
        if channels > 2 {
            return Ok(Err(Fallback::Channels));
        }
        if len >= 18 && u64::from(word(16)) + 18 > len {
            return Err(Error::Invalid("fmt extension"));
        }
        if tag == 0xfffe {
            if len < 40 || word(16) < 22 {
                return Err(Error::Invalid("short extensible fmt"));
            }
            // Full-width samples with the canonical PCM/IEEE subtype suffix.
            if word(18) != bits
                || bytes[26..40] != [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]
            {
                return Ok(Err(Fallback::Encoding));
            }
            if !matches!((channels, dword(20)), (_, 0) | (1, 1 | 4) | (2, 3)) {
                return Ok(Err(Fallback::Channels));
            }
            tag = word(24);
        }
        if !matches!((tag, bits), (1, 16 | 24 | 32) | (3, 32 | 64)) {
            return Ok(Err(Fallback::Encoding));
        }
        if align != channels * usize::from(bits / 8)
            || rate.checked_mul(align as u32) != Some(dword(8))
        {
            return Err(Error::Invalid("block alignment or byte rate"));
        }
        Ok(Ok(Self {
            rate,
            channels,
            align,
            float: tag == 3,
        }))
    }

    fn decode(self, raw: &[u8], dst: &mut Planes) -> Result<(), Error> {
        let width = self.align / self.channels;
        for (i, frame) in raw.chunks_exact(self.align).enumerate() {
            for (plane, sample) in dst.iter_mut().zip(frame.chunks_exact(width)) {
                let value = match (self.float, sample) {
                    (false, &[a, b]) => f32::from(i16::from_le_bytes([a, b])) / 32768.,
                    (false, &[a, b, c]) => i32::from_le_bytes([0, a, b, c]) as f32 / 2147483648.,
                    (false, &[a, b, c, d]) => i32::from_le_bytes([a, b, c, d]) as f32 / 2147483648.,
                    (true, &[a, b, c, d]) => f32::from_le_bytes([a, b, c, d]),
                    (true, &[a, b, c, d, e, f, g, h]) => {
                        f64::from_le_bytes([a, b, c, d, e, f, g, h]) as f32
                    }
                    _ => return Err(Error::Invalid("sample format")),
                };
                if !value.is_finite() {
                    return Err(Error::Invalid("non-finite sample"));
                }
                plane[i] = value;
            }
        }
        Ok(())
    }
}
