//! Shared non-RT supervisor for CLI and GUI exports (T-35). A fresh process
//! owns the offline CLAP instances. Only the parent can publish its WAV.

pub mod audition;
pub mod chains;
pub mod clip_gain;
pub mod forge;
#[path = "agent/edit/forge.rs"]
pub mod forge_edit;
pub mod listen;
#[path = "agent/edit/patch.rs"]
pub mod patch;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use rizz_core::{Document, MediaId};

pub mod wav;

/// Media required for WAV export, including the current backing WAV of each
/// live MIDI clip. Older revisions may still be in the pool for undo.
pub fn export_media_ids(doc: &Document) -> BTreeSet<MediaId> {
    doc.tracks()
        .iter()
        .flat_map(|track| track.clips())
        .map(|clip| clip.media())
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderArgs {
    pub project: PathBuf,
    pub output: PathBuf,
    pub block: usize,
    pub rate: Option<u32>,
    pub range_bars: Option<f64>,
    pub pcm24: bool,
    /// Caller-selected scan cache, never read from project fields.
    pub plugin_cache: Option<PathBuf>,
    /// Explicit consent to host locally scanned instruments for this render only.
    pub trust_instruments: bool,
}

const CANCELLED: u8 = 101;
const COMMITTING: u8 = 100;

/// Cancellation and publication compete for the same atomic. A successful
/// cancellation always means the destination will not be published.
#[derive(Default)]
pub struct Progress(AtomicU8);

impl Progress {
    pub fn percent(&self) -> u8 {
        self.0.load(Ordering::Relaxed).min(100)
    }

    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed) == CANCELLED
    }

    pub fn cancel(&self) -> bool {
        self.update(CANCELLED)
    }

    fn update(&self, value: u8) -> bool {
        self.0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
                (old < COMMITTING).then_some(value)
            })
            .is_ok()
    }
}

#[derive(Debug)]
pub struct Failure {
    pub code: u8,
    pub message: String,
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self {
            code: 4,
            message: error.to_string(),
        }
    }
}

pub struct Rendered {
    pub frames: u32,
    pub rate: u32,
    pub warnings: String,
}

/// Private staging, on the output filesystem for atomic no-replace linking.
pub struct Staging(PathBuf);

impl Staging {
    pub fn new(folder: &Path) -> io::Result<Self> {
        let dir = folder.join(format!(".rizz-export-{}", rizz_core::ProjectId::new()));
        // `mode` is unix-only; without the attribute Windows clippy flags the unused mut.
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&dir)?;
        Ok(Self(dir))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.0) {
            eprintln!("Cannot clean up {}: {e}", self.0.display());
        }
    }
}

impl RenderArgs {
    /// Blocking. Run on the CLI main thread or the app's export worker.
    pub fn render(&self, cli: &Path, progress: &Progress) -> Result<Rendered, Failure> {
        if self.output.symlink_metadata().is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Destination already exists. Choose a new WAV filename.",
            )
            .into());
        }
        let folder = self
            .output
            .parent()
            .ok_or_else(|| io::Error::other("Invalid destination"))?;
        let staging = Staging::new(folder)?;
        let wav = staging.path().join("mix.wav");
        let log = staging.path().join("render.log");
        let mut command = Command::new(cli);
        command
            .arg("render-worker")
            .arg("--block")
            .arg(self.block.to_string());
        if let Some(rate) = self.rate {
            command.arg("--rate").arg(rate.to_string());
        }
        if let Some(bars) = self.range_bars {
            command.arg("--range").arg(bars.to_string());
        }
        if self.trust_instruments {
            command.arg("--trust-instruments");
        }
        if let Some(cache) = &self.plugin_cache {
            command.arg("--plugin-cache").arg(cache);
        }
        if self.pcm24 {
            command.arg("--pcm24");
        }
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
        command
            .arg("--")
            .arg(&self.project)
            .arg(&wav)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(File::create_new(&log)?);
        let mut child = command.spawn().map_err(|e| {
            io::Error::other(format!(
                "Cannot start {}: {e}. Install rizzdaw-cli beside the app.",
                cli.display()
            ))
        })?;
        drop(command);
        let status = supervise(&mut child, &wav, progress)?;
        // Do not pipe plugin diagnostics into a blocking, undrained pipe.
        let warnings = render_warnings(File::open(log)?)?;
        if !status.success() {
            return Err(Failure {
                code: match status.code() {
                    Some(2) => 2,
                    Some(3) => 3,
                    _ => 4,
                },
                message: format!("Render worker stopped ({status})\n{warnings}"),
            });
        }
        // Even a plugin exiting with code zero must not publish a partial WAV.
        if fs::metadata(wav.with_extension("progress"))?.len() != 100 {
            return Err(io::Error::other("Incomplete render").into());
        }
        let reader = hound::WavReader::open(&wav).map_err(io::Error::other)?;
        let result = Rendered {
            frames: reader.duration(),
            rate: reader.spec().sample_rate,
            warnings,
        };
        drop(reader);
        if !progress.update(COMMITTING) {
            return Err(io::Error::other("Export cancelled").into());
        }
        // Atomic create-if-absent, including if the destination appeared after
        // preflight. Never fall back to a replacing rename or a partial copy.
        fs::hard_link(wav, &self.output).map_err(|e| {
            io::Error::other(format!(
                "Cannot publish WAV (requires a new file on a filesystem with hard links): {e}"
            ))
        })?;
        Ok(result)
    }
}

// Keep initial warnings and the worker's final summary/error. Never interpret
// plugin stderr as a status signal, or read an unbounded log into memory.
fn render_warnings(mut log: File) -> io::Result<String> {
    const LIMIT: usize = 16 * 1024;
    const GAP: &str = "\n[diagnostics truncated]\n";
    const HALF: usize = LIMIT / 2;
    let mut bytes = Vec::new();
    let truncated = log.metadata()?.len() > LIMIT as u64;
    if truncated {
        (&mut log).take(HALF as u64).read_to_end(&mut bytes)?;
        log.seek(SeekFrom::End(-(HALF as i64)))?;
        log.take(HALF as u64).read_to_end(&mut bytes)?;
    } else {
        log.take(LIMIT as u64).read_to_end(&mut bytes)?;
    }
    let text = String::from_utf8_lossy(&bytes);
    // Lossy conversion itself can expand arbitrary native diagnostics.
    if text.len() < LIMIT || (text.len() == LIMIT && !truncated) {
        return Ok(text.trim().to_owned());
    }
    let keep = (LIMIT - GAP.len()) / 2;
    let head = &text[..text.floor_char_boundary(keep)];
    let tail = &text[text.ceil_char_boundary(text.len() - keep)..];
    Ok(format!("{}{GAP}{}", head.trim_start(), tail.trim_end()))
}

#[cfg(test)]
#[test]
fn render_warnings_keep_final_paging_decision_after_noisy_diagnostics() {
    let staging = Staging::new(&std::env::temp_dir()).unwrap();
    let path = staging.path().join("render.log");
    let mut log = b"initial warning\n".to_vec();
    log.extend([0xff; 32 * 1024]);
    log.extend(b"\npaged export: resident fallback (sources: 1)\n");
    fs::write(&path, log).unwrap();
    let warnings = render_warnings(File::open(path).unwrap()).unwrap();
    assert!(warnings.starts_with("initial warning"));
    assert!(warnings.ends_with("paged export: resident fallback (sources: 1)"));
    assert!(warnings.len() <= 16 * 1024);
}

fn supervise(
    child: &mut std::process::Child,
    wav: &Path,
    progress: &Progress,
) -> io::Result<std::process::ExitStatus> {
    let status = wav.with_extension("progress");
    let mut cancelling = None;
    loop {
        match child.try_wait() {
            Ok(Some(exit)) => return Ok(exit),
            Ok(None) => (),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
        if progress.cancelled() {
            let start = cancelling.get_or_insert_with(|| {
                let _ = File::create_new(wav.with_extension("cancel"));
                Instant::now()
            });
            // Allow ordinary plugin teardown; also bound cancellation when a
            // native plugin hangs or the worker is still decoding media.
            if start.elapsed() > Duration::from_millis(500) {
                let _ = child.kill();
                return child.wait();
            }
        } else if let Ok(meta) = fs::metadata(&status) {
            progress.update(meta.len().min(99) as u8);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
