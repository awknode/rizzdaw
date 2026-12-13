//! Inspect only our recorder's float WAV layout. A crash may leave the last
//! checkpoint's lengths (or zero) and even half a frame at EOF. Rebuild a
//! separate copy of complete frames; never open the original for writing.

use std::fs::{self, File};
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use egui::{Button, ComboBox, Ui};
use hound::{SampleFormat, WavSpec, WavWriter};
use uuid::Uuid;

use super::{LIMIT, Saved, TakeStatus};
use crate::capture::{panel::clock, position};

const HEADER: usize = 68;

#[derive(Clone, PartialEq)]
struct Candidate {
    path: PathBuf,
    modified: SystemTime,
    len: u64,
    spec: WavSpec,
    frames: u32,
    interrupted: bool,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid or changed take")
}

impl Candidate {
    fn inspect(path: &Path) -> io::Result<(Self, File, [u8; HEADER])> {
        if !path.symlink_metadata()?.is_file() {
            return Err(invalid());
        }
        let mut file = File::open(path)?;
        let meta = file.metadata()?;
        let len = meta.len();
        if !meta.is_file() || !(HEADER as u64..=u64::from(u32::MAX)).contains(&len) {
            return Err(invalid());
        }
        let mut header = [0; HEADER];
        file.read_exact(&mut header)?;
        let channels = u16::from_le_bytes([header[22], header[23]]);
        let sample_rate = u32::from_le_bytes([header[24], header[25], header[26], header[27]]);
        if !matches!(channels, 1 | 2) || !(8000..=384000).contains(&sample_rate) {
            return Err(invalid());
        }
        let spec = WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        };
        // Match the complete writer header except the two mutable lengths.
        let mut template = Cursor::new([0u8; HEADER]);
        WavWriter::new(&mut template, spec)
            .and_then(WavWriter::finalize)
            .map_err(io::Error::other)?;
        let expected = template.into_inner();
        if header[..4] != expected[..4] || header[8..64] != expected[8..64] {
            return Err(invalid());
        }
        let bytes = len as u32 - HEADER as u32;
        let stride = 4 * u32::from(channels);
        let frames = bytes / stride;
        if frames == 0 {
            return Err(invalid());
        }
        let interrupted = header[4..8] != (len as u32 - 8).to_le_bytes()
            || header[64..] != bytes.to_le_bytes()
            || !bytes.is_multiple_of(stride);
        Ok((
            Self {
                path: path.to_owned(),
                modified: meta.modified()?,
                len,
                spec,
                frames,
                interrupted,
            },
            file,
            expected,
        ))
    }

    fn title(&self) -> String {
        let state = if self.interrupted {
            "Interrupted"
        } else {
            "WAV"
        };
        let duration = clock(u64::from(self.frames) * 1000 / u64::from(self.spec.sample_rate));
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        format!("{state} · {duration} · {name}")
    }

    fn recover(self, ticks: i64) -> io::Result<Saved> {
        let (current, mut input, mut header) = Self::inspect(&self.path)?;
        if current != self {
            return Err(invalid());
        }
        let path = self
            .path
            .with_file_name(format!("Recovered-{}.wav", Uuid::new_v4()));
        let mut output = File::create_new(&path)?;
        let write = (|| {
            let bytes = self.frames * 4 * u32::from(self.spec.channels);
            header[4..8].copy_from_slice(&(bytes + 60).to_le_bytes());
            header[64..].copy_from_slice(&bytes.to_le_bytes());
            output.write_all(&header)?;
            let mut buf = vec![0; 65536];
            let mut left = bytes as usize;
            while left > 0 {
                let n = left.min(buf.len());
                input.read_exact(&mut buf[..n])?;
                for &sample in buf[..n].as_chunks::<4>().0 {
                    let value = f32::from_le_bytes(sample);
                    if !value.is_finite() || value.abs() > 16. {
                        return Err(invalid());
                    }
                }
                output.write_all(&buf[..n])?;
                left -= n;
            }
            if input.metadata()?.modified()? != self.modified || input.metadata()?.len() != self.len
            {
                return Err(invalid());
            }
            output.sync_all()
        })();
        drop(output);
        if let Err(error) = write {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        Ok(Saved {
            path,
            ticks,
            frames: self.frames,
            spec: self.spec,
            pass: 1,
            passes: 1,
            part: Default::default(),
            status: if self.interrupted {
                TakeStatus::Partial
            } else {
                TakeStatus::Saved
            },
        })
    }
}

fn scan(folder: &Path) -> io::Result<Vec<Candidate>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let Some(id) = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("Take-"))
            .and_then(|s| s.strip_suffix(".wav"))
        else {
            continue;
        };
        if !Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == id) {
            continue;
        }
        if let Ok((candidate, _, _)) = Candidate::inspect(&path) {
            let index = files.partition_point(|other: &Candidate| {
                (other.interrupted, other.modified) > (candidate.interrupted, candidate.modified)
            });
            if index < LIMIT {
                files.insert(index, candidate);
                files.truncate(LIMIT);
            }
        }
    }
    Ok(files)
}

enum ResultRow {
    List(Vec<Candidate>),
    Copy(Saved),
}

#[derive(Default)]
pub(super) struct Browser {
    pub open: bool,
    files: Vec<Candidate>,
    selected: usize,
    job: Option<JoinHandle<io::Result<ResultRow>>>,
    error: Option<String>,
}

impl Browser {
    fn start(&mut self, task: impl FnOnce() -> io::Result<ResultRow> + Send + 'static) {
        self.error = None;
        match std::thread::Builder::new()
            .name("take-recovery".into())
            .spawn(task)
        {
            Ok(handle) => self.job = Some(handle),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn poll(&mut self) -> Option<Saved> {
        if !self.job.as_ref()?.is_finished() {
            return None;
        }
        match self
            .job
            .take()?
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("Recovery worker failed")))
        {
            Ok(ResultRow::List(files)) => self.files = files,
            Ok(ResultRow::Copy(saved)) => {
                *self = Self::default();
                return Some(saved);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        None
    }

    pub fn ui(&mut self, ui: &mut Ui, folder: &Path, at: i64) {
        if !self.open {
            if !ui
                .button("Recover takes…")
                .on_hover_text("Browse local recordings from all sessions")
                .clicked()
            {
                return;
            }
            self.open = true;
            let folder = folder.to_owned();
            self.start(move || scan(&folder).map(ResultRow::List));
        }
        ui.horizontal(|ui| {
            ui.strong("RECOVERY");
            if ui
                .add_enabled(self.job.is_none(), Button::new("Back to session"))
                .clicked()
            {
                *self = Self::default();
            }
        });
        if self.job.is_some() {
            ui.label(if self.files.is_empty() {
                "Checking local takes…"
            } else {
                "Saving recovered copy…"
            });
            ui.ctx().request_repaint_after(Duration::from_millis(50));
            return;
        }
        if let Some(error) = &self.error {
            ui.colored_label(rizz_ui::theme::WARNING, error);
        }
        let Some(current) = self.files.get(self.selected) else {
            ui.label("No readable recorder WAVs found.");
            return;
        };
        ui.small("All projects · up to 64 recent WAVs · unfinished headers first");
        ComboBox::from_id_salt("recover-take")
            .selected_text(current.title())
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                for (i, file) in self.files.iter().enumerate() {
                    ui.selectable_value(&mut self.selected, i, file.title())
                        .on_hover_text(file.path.display().to_string());
                }
            });
        let file = &self.files[self.selected];
        let minutes = file.modified.elapsed().unwrap_or_default().as_secs() / 60;
        ui.small(format!(
            "{} Hz · {} ch · {minutes} min ago",
            file.spec.sample_rate, file.spec.channels
        ));
        ui.small(format!(
            "Original position unknown. Review a copy at {} before adding it.",
            position(at)
        ));
        if ui.button("Save copy for review").clicked() {
            let source = file.clone();
            self.start(move || source.recover(at.max(0)).map(ResultRow::Copy));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::{Recorder, review::read};
    use rizzdaw_cli::Staging;

    fn original(folder: &Path) -> PathBuf {
        let path = folder.join(format!("Take-{}.wav", Uuid::new_v4()));
        let mut writer = WavWriter::create(
            &path,
            WavSpec {
                sample_rate: 48000,
                channels: 2,
                bits_per_sample: 32,
                sample_format: SampleFormat::Float,
            },
        )
        .unwrap();
        writer.write_sample(0.25_f32).unwrap();
        writer.write_sample(-0.25_f32).unwrap();
        writer.finalize().unwrap();
        path
    }

    #[test]
    fn stale_checkpoint_recovers_only_complete_stereo_frames_and_waits_for_user() {
        let dir = Staging::new(&std::env::temp_dir()).unwrap();
        let path = original(dir.path());
        let mut bytes = fs::read(&path).unwrap();
        for v in [-0.5_f32, 0.7, 0.3] {
            bytes.extend(v.to_le_bytes());
        }
        fs::write(&path, &bytes).unwrap();
        original(dir.path());
        let mut files = scan(dir.path()).unwrap();
        assert_eq!(files.len(), 2);
        let source = files.remove(0);
        assert_eq!(source.path, path);
        assert!(source.interrupted);
        let mut recorder = Recorder::default();
        recorder
            .review
            .browser
            .start(move || source.recover(7680).map(ResultRow::Copy));
        let start = std::time::Instant::now();
        while recorder.review.browser.job.is_some() {
            assert!(start.elapsed().as_secs() < 5);
            recorder.poll();
            std::thread::yield_now();
        }
        assert!(recorder.take_finished().is_none());
        let copy = &recorder.review.entries[0].saved;
        assert_ne!(copy.path, path);
        assert_eq!(copy.status, TakeStatus::Partial);
        assert_eq!(read(copy).unwrap(), [[0.25, -0.25], [-0.5, 0.7]]);
        assert_eq!(recorder.review.deliver().unwrap().1, 7680);
        assert_eq!(fs::read(path).unwrap(), bytes);
        assert_eq!(scan(dir.path()).unwrap().len(), 2);
    }

    #[test]
    fn ignores_foreign_files_and_rejects_changed_or_corrupt_samples() {
        let dir = Staging::new(&std::env::temp_dir()).unwrap();
        let path = original(dir.path());
        fs::copy(&path, dir.path().join("music.wav")).unwrap();
        fs::write(
            dir.path().join(format!("Take-{}.wav", Uuid::new_v4())),
            [0; 100],
        )
        .unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            &path,
            dir.path().join(format!("Take-{}.wav", Uuid::new_v4())),
        )
        .unwrap();
        let mut files = scan(dir.path()).unwrap();
        assert_eq!(files.len(), 1);
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend(f32::NAN.to_le_bytes());
        bytes.extend(0f32.to_le_bytes());
        fs::write(&path, &bytes).unwrap();
        assert!(files.remove(0).recover(0).is_err());
        assert!(scan(dir.path()).unwrap().remove(0).recover(0).is_err());
        assert_eq!(fs::read(path).unwrap(), bytes);
        assert!(!fs::read_dir(dir.path()).unwrap().any(|e| {
            e.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("Recovered-")
        }));
    }
}
