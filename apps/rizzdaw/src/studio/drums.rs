//! The only persistent part of the drum editor is the shared rack recipe.
//! In particular, opening a project or importing JSON never opens audio files.
mod drop_pad;
// The beat CLI includes this same source; run its rack regressions in Studio too.
#[cfg(test)]
mod generate;
mod grid;
mod panel;
mod rhythm;

use rizz_engine::rack::{Rack, load_sample};
use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    thread::{self, JoinHandle},
};

#[derive(Default)]
pub(super) struct Drums {
    pub(super) accepted_browser: Option<PathBuf>,
    pub(super) rack: Rack,
    pub(super) revision: u64,
    pub(super) protected: Option<String>,
    history: VecDeque<BeatUndo>,
    dragging: bool,
    row: usize,
    step: usize,
    sample: Option<Sample>,
    loading: Option<JoinHandle<Result<Sample, String>>>,
    load_error: Option<String>,
    pub(super) drop_target: Option<(egui::Rect, usize)>,
    pad_job: Option<drop_pad::Job>,
}

struct BeatUndo {
    rack: Rack,
    // Only a bank change needs to retain audio. Ordinary step edits cost no PCM.
    bank: Option<Option<Sample>>,
}

struct Sample {
    name: String,
    rate: u32,
    frames: Arc<[[f32; 2]]>,
}

fn validated(rack: Rack) -> Result<Rack, String> {
    rack.validate()?;
    Ok(rack)
}

pub(crate) fn import(path: &Path) -> Result<Rack, String> {
    const LIMIT: u64 = 64 * 1024;
    if !path.is_file() {
        return Err("Choose a rack JSON file".into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("Rack JSON exceeds 64 KiB".into());
    }
    validated(serde_json::from_slice(&bytes).map_err(|e| e.to_string())?)
}

impl super::Studio {
    pub(crate) fn load_kit(&mut self, session: &crate::Session, path: &Path) -> Result<(), String> {
        if session.read_only()
            || self.epoch != Some(session.studio_epoch())
            || self.protected.is_some()
            || self.exclusive()
            || self.drums.protected.is_some()
            || self.drums.dragging
            || self.drums.loading.is_some()
            || self.drums.pad_job.is_some()
        {
            return Err("Finish the current edit and use a writable project to import kits".into());
        }
        let rack = import(path)?;
        self.switch(Some(super::Tab::Drums));
        let before = std::mem::replace(&mut self.drums.rack, rack);
        self.drums.edited(before, false, false);
        self.status = "Kit imported · Undo beat to restore · Slice audio is separate".into();
        Ok(())
    }
}

impl Drums {
    pub(super) fn replace_slices(
        &mut self,
        rack: Rack,
        frames: Vec<[f32; 2]>,
        rate: u32,
    ) -> Result<(), String> {
        if self.protected.is_some() || self.loading.is_some() || self.pad_job.is_some() {
            return Err("Drum rack protected or loading".into());
        }
        self.replace_bank(
            Sample {
                name: "Sampler slices".into(),
                frames: frames.into(),
                rate,
            },
            None,
        );
        self.rack = rack;
        self.revision = self.revision.wrapping_add(1);
        self.clamp_selection();
        Ok(())
    }

    pub(super) fn restore(&mut self, value: &serde_json::Value) {
        match serde_json::from_value(value.clone())
            .map_err(|e| e.to_string())
            .and_then(validated)
        {
            Ok(rack) => self.rack = rack,
            Err(e) => self.protected = Some(e),
        }
    }

    fn export(&self, path: &Path) -> Result<(), String> {
        self.rack.validate()?;
        let bytes = if self.rack.version == 1 {
            serde_json::to_vec_pretty(&self.rack)
        } else {
            serde_json::to_vec(&self.rack)
        }
        .map_err(|e| e.to_string())?;
        File::create_new(path)
            .and_then(|mut file| file.write_all(&bytes))
            .map_err(|e| format!("Choose a new file name · {e}"))
    }

    pub(super) fn load(&mut self, path: PathBuf, rate: u32) {
        self.load_error = None;
        match thread::Builder::new()
            .name("drum-slices".into())
            .spawn(move || {
                Ok(Sample {
                    frames: load_sample(&path, rate)?.into(),
                    name: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    rate,
                })
            }) {
            Ok(job) => self.loading = Some(job),
            Err(e) => self.load_error = Some(e.to_string()),
        }
    }

    pub(super) fn poll(&mut self) {
        self.poll_pad();
        if self.loading.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(job) = self.loading.take()
        {
            match job
                .join()
                .unwrap_or_else(|_| Err("Audio worker failed".into()))
            {
                Ok(sample) => self.replace_bank(sample, None),
                Err(e) => self.load_error = Some(e),
            }
        }
    }

    fn sample(&self, rate: u32) -> Option<&[[f32; 2]]> {
        self.sample
            .as_ref()
            .filter(|s| s.rate == rate)
            .map(|s| s.frames.as_ref())
    }

    pub(super) fn update_sample(&self, rate: u32) -> Result<Option<Arc<[[f32; 2]]>>, String> {
        if self.pad_job.is_some() {
            return Err("Wait for the pad to finish loading".into());
        }
        self.rack.validate()?;
        if !(0..self.rack.pads.len()).any(|i| self.rack.active(i)) {
            return Err("Turn on a step or choose a groove first".into());
        }
        if !self
            .rack
            .pads
            .iter()
            .enumerate()
            .any(|(i, p)| p.sound.starts_with("slice:") && self.rack.active(i))
        {
            return Ok(None);
        }
        if self.loading.is_some() || self.load_error.is_some() {
            return Err("Finish loading slice audio before updating".into());
        }
        let sample = self
            .sample
            .as_ref()
            .filter(|s| s.rate == rate)
            .ok_or("Load slice audio at the clip's original rate, or print a new track")?;
        Ok(Some(sample.frames.clone()))
    }

    pub(super) fn render(&self, bpm: f64, rate: u32) -> Result<Vec<[f32; 2]>, String> {
        if self.pad_job.is_some() {
            return Err("Wait for the pad to finish loading".into());
        }
        if let Some(reason) = &self.protected {
            return Err(reason.clone());
        }
        if !(0..self.rack.pads.len()).any(|i| self.rack.active(i)) {
            return Err("Turn on a step or choose a groove first".into());
        }
        self.rack.render(bpm, rate, self.sample(rate))
    }

    fn replace_bank(&mut self, sample: Sample, assignment: Option<(usize, usize)>) {
        let previous = self.sample.replace(sample);
        self.remember(BeatUndo {
            rack: self.rack.clone(),
            bank: Some(previous),
        });
        if let Some((row, slot)) = assignment {
            self.rack.pads[row].sound = format!("slice:{}", slot + 1);
            self.revision = self.revision.wrapping_add(1);
        }
        self.dragging = false;
        self.load_error = None;
    }

    fn remember(&mut self, entry: BeatUndo) {
        self.history.push_back(entry);
        // Cap retained bank audio independently of the 64-edit limit. Drop
        // entire old entries so Undo never pairs a recipe with a newer bank.
        let mut frames = 0;
        let keep = self
            .history
            .iter()
            .rev()
            .take(64)
            .take_while(|e| {
                if let Some(Some(sample)) = &e.bank {
                    frames += sample.frames.len();
                }
                frames <= 12_000_000
            })
            .count();
        self.history.drain(..self.history.len() - keep);
    }

    // One undo for a whole slider drag, not one undo per repaint.
    fn edited(&mut self, before: Rack, dragging: bool, undo: bool) {
        if undo && let Some(previous) = self.history.pop_back() {
            self.rack = previous.rack;
            if let Some(bank) = previous.bank {
                self.sample = bank;
                self.load_error = None;
            }
        }
        self.clamp_selection();
        if self.rack != before {
            if !undo && !self.dragging {
                self.remember(BeatUndo {
                    rack: before,
                    bank: None,
                });
            }
            self.revision = self.revision.wrapping_add(1);
            self.dragging = dragging;
        } else if !dragging {
            self.dragging = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_is_bounded_validated_and_never_overwrites_or_reloads_slice_audio() {
        let path = std::env::temp_dir().join(format!("{}.json", uuid::Uuid::new_v4()));
        let mut drums = Drums::default();
        drums.rack.pads[0].sound = "slice:1".into();
        drums.load(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow/break.wav"),
            48000,
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while drums.loading.is_some() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
            drums.poll();
        }
        assert!(drums.render(120., 48000).is_ok());
        assert!(drums.render(120., 44100).is_err());
        drums.export(&path).unwrap();
        assert!(Drums::default().export(&path).is_err());
        let rack = import(&path).unwrap();
        assert_eq!(rack, drums.rack);
        let mut restored = Drums::default();
        restored.restore(&serde_json::json!(rack));
        assert!(restored.render(120., 48000).is_err());
        drums.rack.swing = 61;
        std::fs::write(&path, serde_json::to_vec(&drums.rack).unwrap()).unwrap();
        assert!(import(&path).is_err());
        std::fs::write(&path, vec![b' '; 65537]).unwrap();
        assert!(import(&path).unwrap_err().contains("64 KiB"));
        std::fs::remove_file(&path).unwrap();
    }
}
