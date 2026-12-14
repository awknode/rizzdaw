//! Isolated instrument prints and parameter queries for explicit GUI actions.
//! The child independently resolves the selection in the user cache.
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rizz_core::plugin_api::{PluginDescriptor, PluginFormatId};
use rizz_core::{ConstantTempoMap, TempoBpm, Ticks, TimeMap};
use rizz_plugin::{EntryStatus, FileKey, ScanCache};
pub use rizz_plugin_clap::{InstrumentChange as Change, MAX_INSTRUMENT_CHANGES as MAX_CHANGES};
use rizz_plugin_clap::{
    InstrumentPrint, InstrumentSequence, MAX_INSTRUMENT_PARAMETERS, MAX_INSTRUMENT_STATE_BYTES,
};
use rizzdaw_cli::Staging;
use serde::{Deserialize, Serialize};

pub const CHILD: &str = "--instrument-print";
const STALE: &str = "Instrument changed or missing. Rescan plugins and try again.";
const MAX_JOB: u64 = 256 * 1024;
const MAX_TABLE: u64 = 4 * 1024 * 1024;

/// A continuous global CLAP parameter discovered on the selected patch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameter {
    pub id: u32,
    pub name: String,
    pub min: f64,
    pub max: f64,
    /// Normalized to 0..=1; min and max are in plain units.
    pub current: f64,
}

pub(crate) fn candidates(cache: &ScanCache) -> impl Iterator<Item = (&FileKey, &PluginDescriptor)> {
    cache.entries.iter().flat_map(|entry| {
        let plugins = match &entry.status {
            EntryStatus::Ok { plugins } => plugins.as_slice(),
            EntryStatus::Failed { .. } => &[],
        };
        let key = &entry.key;
        plugins
            .iter()
            .filter(move |d| {
                d.format == PluginFormatId::Clap
                    && d.is_instrument
                    && d.features.iter().any(|f| f == "instrument")
                    && !d.id.trim().is_empty()
                    && d.id.len() <= 4096
                    && !d.id.contains('\0')
                    && key.path.is_absolute()
                    && key.path == d.path
                    && if d.id.starts_with("vst3:") {
                        rizz_plugin::is_vst3_binary(&key.path)
                            && d.features.iter().any(|f| f == "vst3")
                    } else {
                        key.path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("clap"))
                    }
                    && d.audio_ports.as_ref().is_some_and(|ports| {
                        ports.is_host_instrument()
                            || (!d.id.starts_with("vst3:")
                                && ports.inputs.is_empty()
                                && ports.outputs == [1])
                    })
            })
            .map(move |d| (key, d))
    })
}

/// A trusted selection and score for an explicit GUI print. The child checks
/// the selection against the local scan cache before loading native code.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub key: FileKey,
    pub id: String,
    pub notes: Vec<(u32, u32, u8, u8)>,
    pub ticks: u32,
    pub bpm: f64,
    pub rate: u32,
}

// Keep state bytes out of the JSON request. Only the explicit restore mode
// reads state.in; neither a project nor the job may specify a state path.
#[derive(Default, Serialize, Deserialize)]
enum Mode {
    #[default]
    Default,
    Capture,
    Restore(usize),
    Parameters(Option<usize>),
}

#[derive(Deserialize)]
struct Request(
    Job,
    PathBuf,
    #[serde(default)] Mode,
    #[serde(default)] Vec<Change>,
);

fn read_state(path: &Path) -> Result<Vec<u8>, String> {
    let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > MAX_INSTRUMENT_STATE_BYTES as u64 {
        return Err("Invalid instrument state file".into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(meta.len() + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != meta.len() {
        return Err("Instrument state file changed".into());
    }
    Ok(bytes)
}

fn write_state(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_INSTRUMENT_STATE_BYTES {
        return Err("Instrument state exceeds 8 MiB".into());
    }
    let mut out = create(dir, name)?;
    out.write_all(bytes)
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())
}

fn read_text(path: &Path, limit: u64) -> Result<String, String> {
    let mut text = String::new();
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(limit + 1)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() as u64 > limit {
        return Err("Instrument file exceeds size limit".into());
    }
    Ok(text)
}

fn create(dir: &Path, name: &str) -> Result<BufWriter<File>, String> {
    File::create_new(dir.join(name))
        .map(BufWriter::new)
        .map_err(|e| e.to_string())
}

impl Job {
    fn verified(&self, cache: &ScanCache) -> Result<PathBuf, String> {
        if self.id.starts_with("vst3:") && cache.trusted_instrument(&self.id)? != &self.key {
            return Err(STALE.into());
        }
        let (key, descriptor) = candidates(cache)
            .find(|(k, d)| **k == self.key && d.id == self.id)
            .ok_or(STALE)?;
        let path = key.path.canonicalize().map_err(|_| STALE)?;
        if !path.is_file()
            || descriptor.path.canonicalize().map_err(|_| STALE)? != path
            || FileKey::from_file(&key.path).map_err(|_| STALE)? != *key
        {
            return Err(STALE.into());
        }
        Ok(path)
    }

    // Runs on the existing Studio print worker. Use files, not pipes: a
    // stalled plugin cannot fill a pipe and prevent timeout/reaping.
    pub(crate) fn render(&self, folder: &Path) -> Result<Vec<[f32; 2]>, String> {
        self.render_with_automation(folder, &[])
    }

    /// Blocking worker call. Print defaults with optional parameter steps
    /// (tick before pattern end, CLAP ID, normalized value). No state required.
    ///
    /// # Errors
    /// Fails on invalid steps, unsupported IDs or isolated print errors.
    pub fn render_with_automation(
        &self,
        folder: &Path,
        changes: &[Change],
    ) -> Result<Vec<[f32; 2]>, String> {
        let stage = Staging::new(folder).map_err(|e| e.to_string())?;
        self.run(stage.path(), Mode::Default, changes)?;
        self.read_frames(&stage.path().join("audio.f32"))
    }

    /// Blocking worker call. Inspect defaults or trusted state for this exact
    /// selection, without activating or rendering. The score is ignored.
    ///
    /// # Errors
    /// Returns an error on failed verification, restore or invalid metadata.
    pub fn parameters(
        &self,
        folder: &Path,
        state: Option<&[u8]>,
    ) -> Result<Vec<Parameter>, String> {
        let stage = Staging::new(folder).map_err(|e| e.to_string())?;
        let dir = stage.path();
        if let Some(bytes) = state {
            write_state(dir, "state.in", bytes)?;
        }
        let selection = Self {
            key: self.key.clone(),
            id: self.id.clone(),
            notes: Vec::new(),
            ticks: 0,
            bpm: 0.0,
            rate: 0,
        };
        selection.run(dir, Mode::Parameters(state.map(<[u8]>::len)), &[])?;
        let path = dir.join("parameters.json");
        if !path
            .symlink_metadata()
            .map_err(|e| e.to_string())?
            .is_file()
        {
            return Err("Invalid instrument parameter file".into());
        }
        let params: Vec<Parameter> =
            serde_json::from_str(&read_text(&path, MAX_TABLE)?).map_err(|e| e.to_string())?;
        let mut seen = std::collections::BTreeSet::new();
        if params.len() > MAX_INSTRUMENT_PARAMETERS as usize
            || params.iter().any(|p| {
                p.id == u32::MAX
                    || !seen.insert(p.id)
                    || p.name.is_empty()
                    || p.name.chars().count() > 128
                    || p.min >= p.max
                    || !(p.max - p.min).is_finite()
                    || !(0.0..=1.0).contains(&p.current)
            })
        {
            return Err("Invalid instrument parameters".into());
        }
        Ok(params)
    }

    /// Blocking GUI worker API. `folder` is the app's local Prints folder.
    /// Supply only trusted state for this exact selection, or `None` to
    /// capture defaults. Never restore state implicitly from a project.
    ///
    /// # Errors
    /// Returns an error if verification, isolated printing or state transfer fails.
    pub fn render_with_state(
        &self,
        folder: &Path,
        state: Option<&[u8]>,
    ) -> Result<InstrumentPrint, String> {
        self.render_with_state_and_automation(folder, state, &[])
    }

    /// Like [`Self::render_with_state`], with parameter steps applied to the
    /// selected patch. Captured state may reflect the final parameter values.
    ///
    /// # Errors
    /// Also fails on invalid steps or unsupported parameter IDs.
    pub fn render_with_state_and_automation(
        &self,
        folder: &Path,
        state: Option<&[u8]>,
        changes: &[Change],
    ) -> Result<InstrumentPrint, String> {
        let stage = Staging::new(folder).map_err(|e| e.to_string())?;
        let dir = stage.path();
        let mode = if let Some(bytes) = state {
            write_state(dir, "state.in", bytes)?;
            Mode::Restore(bytes.len())
        } else {
            Mode::Capture
        };
        self.run(dir, mode, changes)?;
        let frames = self.read_frames(&dir.join("audio.f32"))?;
        let state = read_state(&dir.join("state.out"))?;
        Ok(InstrumentPrint { frames, state })
    }

    fn run(&self, dir: &Path, mode: Mode, changes: &[Change]) -> Result<(), String> {
        if changes.len() > MAX_CHANGES
            || changes.iter().any(|&(tick, id, value)| {
                tick >= self.ticks || id == u32::MAX || !(0.0..=1.0).contains(&value)
            })
        {
            return Err("Invalid instrument automation".into());
        }
        let canonical = self.key.path.canonicalize().map_err(|_| STALE)?;
        let data =
            serde_json::to_vec(&(self, canonical, mode, changes)).map_err(|e| e.to_string())?;
        if data.len() as u64 > MAX_JOB {
            return Err("Instrument request too large".into());
        }
        let mut request = create(dir, "job.json")?;
        request
            .write_all(&data)
            .and_then(|_| request.flush())
            .map_err(|e| e.to_string())?;
        drop(request);
        let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .arg(CHILD)
            .arg(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not launch instrument print: {e}"))?;
        let deadline = Instant::now() + Duration::from_secs(40);
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(status)) => {
                    return Err(read_text(&dir.join("error.txt"), 2048)
                        .unwrap_or_else(|_| format!("Instrument process failed ({status})")));
                }
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("Instrument stopped responding".into());
                }
            }
        }
        Ok(())
    }

    fn read_frames(&self, path: &Path) -> Result<Vec<[f32; 2]>, String> {
        let tempo = TempoBpm::new(self.bpm).map_err(|e| e.to_string())?;
        let map = ConstantTempoMap::new(tempo, self.rate).map_err(|e| e.to_string())?;
        let min = map.ticks_to_samples(Ticks(i64::from(self.ticks))).get() as u64;
        let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
        let n = meta.len() / 8;
        if !meta.is_file()
            || meta.len() % 8 != 0
            || n == 0
            || n > 36_000_000
            || n < min
            || n - min > u64::from(self.rate) * 10
        {
            return Err("Invalid instrument print length".into());
        }
        let mut input = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
        let mut frames = Vec::new();
        frames
            .try_reserve_exact(n as usize)
            .map_err(|_| "Instrument print too large")?;
        for _ in 0..n {
            let mut pair = [0.; 2];
            for sample in &mut pair {
                let mut bytes = [0; 4];
                input.read_exact(&mut bytes).map_err(|e| e.to_string())?;
                *sample = f32::from_le_bytes(bytes);
            }
            frames.push(pair);
        }
        Ok(frames)
    }
}

/// Internal GUI executable subcommand. A request cannot supply the cache
/// location or a final WAV path. All files are exclusively created.
pub fn run_child(dir: &Path) -> Result<(), String> {
    let local = crate::AppPaths::system()?.local;
    let dir = dir.canonicalize().map_err(|e| e.to_string())?;
    let prints = local
        .join("Prints")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if dir.parent() != Some(prints.as_path())
        || !dir
            .file_name()
            .is_some_and(|s| s.to_string_lossy().starts_with(".rizz-export-"))
    {
        return Err("Invalid instrument staging folder".into());
    }
    let result = render_child(&dir, &local.join("plugins/clap-cache.json"));
    if let Err(error) = &result
        && let Ok(mut out) = create(&dir, "error.txt")
    {
        let _ = out.write_all(error.chars().take(512).collect::<String>().as_bytes());
    }
    result
}

fn render_child(dir: &Path, cache_path: &Path) -> Result<(), String> {
    let Request(job, snapshot, mode, changes) =
        serde_json::from_str(&read_text(&dir.join("job.json"), MAX_JOB)?)
            .map_err(|e| e.to_string())?;
    let cache = ScanCache::from_json(&read_text(cache_path, 16 * 1024 * 1024)?, cache_path)
        .map_err(|_| STALE)?;
    let path = job.verified(&cache)?;
    if path != snapshot {
        return Err(STALE.into());
    }
    let state = match mode {
        Mode::Restore(len) | Mode::Parameters(Some(len)) => {
            let bytes = read_state(&dir.join("state.in"))?;
            if bytes.len() != len {
                return Err("Instrument state length mismatch".into());
            }
            Some(bytes)
        }
        _ => None,
    };
    let sequence = InstrumentSequence {
        notes: &job.notes,
        length_ticks: job.ticks,
        bpm: job.bpm,
        rate: job.rate,
        changes: &changes,
    };
    let frames = match mode {
        Mode::Parameters(_) => {
            if !changes.is_empty() {
                return Err("Unexpected automation in parameter query".into());
            }
            let params = rizz_plugin_clap::instrument_parameters(&path, &job.id, state.as_deref())?
                .into_iter()
                .map(|p| Parameter {
                    id: p.id,
                    name: p.name,
                    min: p.min,
                    max: p.max,
                    current: p.current,
                })
                .collect::<Vec<_>>();
            let mut out = create(dir, "parameters.json")?;
            serde_json::to_writer(&mut out, &params).map_err(|e| e.to_string())?;
            return out.flush().map_err(|e| e.to_string());
        }
        Mode::Default => sequence.render(&path, &job.id)?,
        Mode::Capture | Mode::Restore(_) => {
            let print = sequence.render_with_state(&path, &job.id, state.as_deref())?;
            write_state(dir, "state.out", &print.state)?;
            print.frames
        }
    };
    let mut out = create(dir, "audio.f32")?;
    for sample in frames.iter().flatten() {
        out.write_all(&sample.to_le_bytes())
            .map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())
}
