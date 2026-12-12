//! One immutable buffer per job. No filesystem work on the callback or UI thread.
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};

pub(super) type Output = Result<(PathBuf, i64), String>;

pub(super) enum Source {
    Frames(Vec<[f32; 2]>),
    Instrument(crate::instrument::Job),
}

pub(super) fn spawn(
    folder: PathBuf,
    name: &str,
    source: Source,
    rate: u32,
    at: i64,
) -> Result<JoinHandle<Output>, String> {
    let path = folder.join(format!("{name} {}.wav", uuid::Uuid::new_v4()));
    thread::Builder::new()
        .name("studio-print".into())
        .spawn(move || {
            std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            let frames = match source {
                Source::Frames(data) => data,
                Source::Instrument(job) => job.render(&folder)?,
            };
            write(&path, &frames, rate).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok((path, at))
        })
        .map_err(|e| e.to_string())
}

struct Partial<'a>(&'a Path);
impl Drop for Partial<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0);
    }
}

pub(super) fn write(path: &Path, frames: &[[f32; 2]], rate: u32) -> Result<(), String> {
    if frames.is_empty() || rate == 0 {
        return Err("Empty or invalid pattern".into());
    }
    let file = File::create_new(path).map_err(|e| e.to_string())?;
    let cleanup = Partial(path);
    let mut out = BufWriter::new(file);
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::new(&mut out, spec).map_err(|e| e.to_string())?;
    for &sample in frames.iter().flatten() {
        if !sample.is_finite() {
            return Err("Non-finite instrument output".into());
        }
        writer.write_sample(sample).map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())?;
    out.into_inner()
        .map_err(|e| e.to_string())?
        .sync_all()
        .map_err(|e| e.to_string())?;
    std::mem::forget(cleanup);
    Ok(())
}

#[test]
fn exclusive_creation_and_owned_cleanup() {
    let path = std::env::temp_dir().join(format!("{}.wav", uuid::Uuid::new_v4()));
    assert!(write(&path, &[[f32::NAN, 1.]], 48000).is_err());
    assert!(!path.exists());
    write(&path, &[[0.5, -0.25]], 48000).unwrap();
    assert!(write(&path, &[[0.; 2]], 48000).is_err());
    let mut wav = hound::WavReader::open(&path).unwrap();
    assert_eq!(wav.spec().channels, 2);
    assert_eq!(wav.spec().sample_format, hound::SampleFormat::Float);
    assert_eq!(
        wav.samples::<f32>().map(Result::unwrap).collect::<Vec<_>>(),
        [0.5, -0.25]
    );
    drop(wav);
    std::fs::remove_file(path).unwrap();
}
