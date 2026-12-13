//! One immutable buffer per job. No filesystem work on the callback or UI thread.
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};

use crate::instrument::{Change, Job};
use rizz_plugin::FileKey;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(super) const PATCH: &str = "clap_patch";
const LIMIT: usize = 256 * 1024;
const PROTECTED: &str = "Unknown or invalid CLAP patch · Original data retained";

// Borrow strings from the extension. Never construct a plugin path from it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Patch<'a> {
    version: u8,
    pub id: &'a str,
    path: &'a str,
    size: u64,
    mtime_ns: u64,
    hex: &'a str,
}

impl<'a> Patch<'a> {
    pub fn saved(data: Option<&'a Value>) -> Result<Option<Self>, &'static str> {
        let Some(value) = data.and_then(|v| v.get(PATCH)) else {
            return Ok(None);
        };
        let patch = Self::deserialize(value).map_err(|_| PROTECTED)?;
        if patch.version != 1
            || !(1..=4096).contains(&patch.id.len())
            || !(1..=32768).contains(&patch.path.len())
            || patch.hex.len() > LIMIT * 2
            || !patch.hex.len().is_multiple_of(2)
            || !patch.hex.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(PROTECTED);
        }
        Ok(Some(patch))
    }

    pub fn matches(&self, key: &FileKey, id: &str) -> bool {
        self.id == id
            && key.path.to_str() == Some(self.path)
            && self.size == key.size
            && self.mtime_ns == key.mtime_ns
    }

    pub fn recall(&self, key: &FileKey, id: &str) -> Result<Mode, String> {
        self.bytes(key, id).map(Mode::Recall)
    }

    pub fn bytes(&self, key: &FileKey, id: &str) -> Result<Vec<u8>, String> {
        if !self.matches(key, id) {
            return Err("Saved patch does not match the scanned instrument".into());
        }
        let bytes = self
            .hex
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| {
                let digit = |b: u8| (b as char).to_digit(16).unwrap_or_default() as u8;
                digit(pair[0]) << 4 | digit(pair[1])
            })
            .collect();
        Ok(bytes)
    }
}

fn encode(job: &Job, bytes: &[u8]) -> Result<Value, String> {
    use std::fmt::Write;
    if bytes.len() > LIMIT {
        return Err("Patch exceeds 256 KiB · Try printing the default patch instead".into());
    }
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut hex, "{byte:02x}").map_err(|e| e.to_string())?;
    }
    let patch = Patch {
        version: 1,
        id: &job.id,
        path: job
            .key
            .path
            .to_str()
            .filter(|s| s.len() <= 32768)
            .ok_or("Unsupported instrument path")?,
        size: job.key.size,
        mtime_ns: job.key.mtime_ns,
        hex: &hex,
    };
    serde_json::to_value(patch).map_err(|e| e.to_string())
}

#[derive(Clone)]
pub(super) struct Printed(
    pub PathBuf,
    pub i64,
    pub Option<Value>,
    pub Option<rizz_engine::rack::Rack>,
);

impl From<(PathBuf, i64)> for Printed {
    fn from((path, at): (PathBuf, i64)) -> Self {
        Self(path, at, None, None)
    }
}

pub(super) type Output = Result<Printed, String>;

pub(super) enum Mode {
    Default,
    Remember,
    Recall(Vec<u8>),
    Automated(Option<Vec<u8>>, Vec<Change>),
}

pub(super) enum Source {
    Frames(Vec<[f32; 2]>),
    Beat(Vec<[f32; 2]>, rizz_engine::rack::Rack),
    Instrument(Job, Mode),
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
            let mut beat = None;
            let (frames, patch) = match source {
                Source::Frames(data) => (data, None),
                Source::Beat(data, rack) => {
                    beat = Some(rack);
                    (data, None)
                }
                Source::Instrument(job, Mode::Default) => (job.render(&folder)?, None),
                Source::Instrument(job, Mode::Remember) => {
                    let print = job.render_with_state(&folder, None)?;
                    (print.frames, Some(encode(&job, &print.state)?))
                }
                Source::Instrument(job, Mode::Recall(bytes)) => {
                    let print = job.render_with_state(&folder, Some(&bytes))?;
                    (print.frames, None)
                }
                Source::Instrument(job, Mode::Automated(state, steps)) => {
                    let frames = match state {
                        Some(bytes) => {
                            job.render_with_state_and_automation(&folder, Some(&bytes), &steps)?
                                .frames
                        }
                        None => job.render_with_automation(&folder, &steps)?,
                    };
                    (frames, None)
                }
            };
            write(&path, &frames, rate).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(Printed(path, at, patch, beat))
        })
        .map_err(|e| e.to_string())
}

struct Partial<'a>(&'a Path);
impl Drop for Partial<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0);
    }
}

pub(crate) fn write(path: &Path, frames: &[[f32; 2]], rate: u32) -> Result<(), String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AppOptions, AppPaths, Session,
        studio::{Studio, Tab},
    };
    use egui_kittest::{Harness, kittest::Queryable};
    use rizz_plugin::{CacheEntry, EntryStatus, ScanCache};
    use rizz_ui::model::UiModel;
    use serde_json::json;

    fn selection() -> Job {
        Job {
            key: FileKey {
                path: std::env::temp_dir().join("Test Pulse.clap"),
                size: 42,
                mtime_ns: 1_777_777_777_777_777_777,
            },
            id: "org.rizzdaw.test-pulse".into(),
            notes: vec![(1, 3, 60, 127)],
            ticks: 4,
            bpm: 120.,
            rate: 48000,
        }
    }

    #[test]
    fn patch_bounds_and_exact_identity() {
        let job = selection();
        let state = vec![0xab; 256 * 1024];
        let mut draft = json!({PATCH: encode(&job, &state).unwrap()});
        let patch = Patch::saved(Some(&draft)).unwrap().unwrap();
        assert!(
            matches!(patch.recall(&job.key, &job.id), Ok(Mode::Recall(bytes)) if bytes == state)
        );
        assert!(patch.recall(&job.key, "other").is_err());
        let mut key = job.key.clone();
        key.mtime_ns += 1;
        assert!(patch.recall(&key, &job.id).is_err());
        key = job.key.clone();
        key.size += 1;
        assert!(patch.recall(&key, &job.id).is_err());
        key = job.key.clone();
        key.path.set_file_name("other.clap");
        assert!(patch.recall(&key, &job.id).is_err());
        assert!(encode(&job, &vec![0; 256 * 1024 + 1]).is_err());
        for bad in ["a".into(), "zz".into(), "00".repeat(256 * 1024 + 1)] {
            draft[PATCH]["hex"] = json!(bad);
            assert!(Patch::saved(Some(&draft)).is_err());
        }
    }

    #[test]
    fn patch_reopens_in_studio_and_clears_without_loading() {
        let stage = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let mut s = Session::new(&AppOptions {
            paths: Some(AppPaths::under(stage.path())),
            null_audio: true,
            ..Default::default()
        })
        .unwrap();
        let mut studio = Studio::default();
        studio.poll(&mut s);
        let job = selection();
        let value = encode(&job, b"RZP1\x40").unwrap();
        studio.update_patch(&mut s, Some(value.clone())).unwrap();
        let mut draft = s.studio_data().unwrap().clone();
        draft["extra"] = json!([1, 2]);
        s.set_studio_data(draft.clone()).unwrap();
        let path = stage.path().join("patch.rizz");
        let wait = |s: &mut Session| {
            let start = std::time::Instant::now();
            while s.busy() {
                s.tick().unwrap();
                assert!(start.elapsed().as_secs() < 10);
                thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        s.save_as(&path).unwrap();
        wait(&mut s);
        s.open(&path).unwrap();
        wait(&mut s);
        studio.poll(&mut s);
        assert_eq!(s.studio_data(), Some(&draft));
        assert!(!studio.busy() && !s.is_dirty());

        let mut cache = ScanCache::new();
        let plugin = serde_json::from_value(json!({
            "format":"clap", "id":job.id, "name":"Pulse", "vendor":"Test", "version":"1",
            "path":job.key.path, "features":["instrument"], "is_instrument":true, "is_effect":false,
            "audio_ports":{"inputs":[], "outputs":[2]}
        }))
        .unwrap();
        cache.upsert(CacheEntry {
            key: job.key,
            status: EntryStatus::Ok {
                plugins: vec![plugin],
            },
        });
        s.plugins.host.adopt_cache(cache);
        studio.switch(Some(Tab::Midi));
        let mut h = Harness::builder()
            .with_context_setup(rizz_ui::theme::install)
            .with_size(egui::vec2(1280., 720.))
            .build_ui_state(
                |ui, (studio, s): &mut (Studio, Session)| {
                    studio.poll(s);
                    studio.ui(ui, s);
                },
                (studio, s),
            );
        h.run_steps(4);
        h.get_by_label("Print CLAP…").click();
        h.run_steps(4);
        h.get_by_label("Print using saved patch");
        h.get_by_label("Discover saved patch parameters…");
        assert!(h.state().0.discovery.is_none());
        h.get_by_label("Clear saved patch").click();
        h.run_steps(4);
        draft.as_object_mut().unwrap().remove(PATCH);
        assert_eq!(h.state().1.studio_data(), Some(&draft));
        assert!(h.state().1.is_dirty());
        h.get_by_label("Print CLAP…").click();
        h.run_steps(4);
        h.get_by_label("Print and remember patch");
        h.get_by_label("Print Pulse · Test");
        h.get_by_label("Discover parameters · Pulse…");

        let (studio, s) = h.state_mut();
        draft[PATCH] = value.clone();
        draft[PATCH]["future"] = json!(true);
        s.set_studio_data(draft.clone()).unwrap();
        assert!(studio.update_patch(s, None).is_err());
        assert!(studio.update_patch(s, Some(value.clone())).is_err());
        assert_eq!(s.studio_data(), Some(&draft));
        s.new_confirmed().unwrap();
        studio.finished(s, Ok(Printed(path, 0, Some(value), None)), false);
        assert!(s.studio_data().is_none());
    }
}
