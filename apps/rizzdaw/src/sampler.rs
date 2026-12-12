//! Non-real-time sampler editor. All renders (including auditions) allocate;
//! send only prepared PCM to the audio side. Poll from the host UI update.

mod fit;
mod panel;
mod render;
mod source;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use source::{Audio, Source};

const PADS: usize = 16;
const STEPS: usize = 16;

/// Native-frame boundaries, including both trim handles. Slices are half-open.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    version: u8,
    source: Source,
    edges: Vec<usize>,
    selected: usize,
    pitched: bool,
    root: u8,
    pitch: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_bpm: Option<f64>,
    /// Sixteenth notes for the fitted region. Absent means natural playback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fit_steps: Option<u8>,
    reverse: bool,
    gain_db: f32,
    attack_ms: f32,
    release_ms: f32,
    sustain: bool,
    beat: bool,
    steps: [Option<u8>; STEPS],
}

impl Patch {
    fn new(source: Source) -> Self {
        Self {
            version: 1,
            edges: vec![0, source.frames()],
            source,
            selected: 0,
            pitched: false,
            root: 60,
            pitch: 0.0,
            source_bpm: None,
            fit_steps: None,
            reverse: false,
            gain_db: 0.0,
            attack_ms: 0.0,
            release_ms: 4.0,
            sustain: false,
            beat: false,
            steps: [None; STEPS],
        }
    }

    fn valid(&self) -> bool {
        self.version == 1
            && self.source.valid()
            && (2..=PADS + 1).contains(&self.edges.len())
            && self
                .edges
                .windows(2)
                .all(|e| e[0] < e[1] && e[1] <= self.source.frames())
            && self.selected < self.count()
            && self.root <= 112
            && (-24.0..=24.0).contains(&self.pitch)
            && self.fit_steps.is_none_or(|steps| (1..=64).contains(&steps))
            && self
                .source_bpm
                .is_none_or(|bpm| (20.0..=999.0).contains(&bpm))
            && (-60.0..=12.0).contains(&self.gain_db)
            && (0.0..=500.0).contains(&self.attack_ms)
            && (0.0..=500.0).contains(&self.release_ms)
            && self
                .steps
                .iter()
                .flatten()
                .all(|&p| usize::from(p) < self.pad_count())
    }

    fn count(&self) -> usize {
        self.edges.len() - 1
    }

    fn pad_count(&self) -> usize {
        if self.pitched { PADS } else { self.count() }
    }

    fn prune(&mut self) {
        self.selected = self.selected.min(self.count() - 1);
        let count = self.pad_count();
        for step in &mut self.steps {
            if step.is_some_and(|p| usize::from(p) >= count) {
                *step = None;
            }
        }
    }

    fn cuts(&mut self, inner: Vec<usize>) {
        self.edges.splice(1..self.count(), inner);
        self.prune();
    }

    fn divide(&mut self, n: usize) {
        let start = self.edges[0];
        let len = self.edges[self.count()] - start;
        let n = n.clamp(1, PADS).min(len);
        self.cuts((1..n).map(|i| start + i * len / n).collect());
    }

    fn move_edge(&mut self, i: usize, frame: usize) {
        let min = if i == 0 { 0 } else { self.edges[i - 1] + 1 };
        let max = self
            .edges
            .get(i + 1)
            .map_or(self.source.frames(), |v| v - 1);
        self.edges[i] = frame.clamp(min, max);
    }

    fn split(&mut self, frame: usize) {
        if let Err(i) = self.edges.binary_search(&frame)
            && i > 0
            && i <= self.count()
            && self.count() < PADS
        {
            self.edges.insert(i, frame);
            self.selected = i;
        }
    }
}

struct Request {
    path: PathBuf,
    verify: Option<Source>,
}

type Decoded = Result<(Source, Audio), String>;

/// UI-owned editor with one decoding worker and one replaceable pending request.
pub struct Sampler {
    patch: Patch,
    audio: Option<Audio>,
    fit: fit::Cache,
    worker: Option<Receiver<Decoded>>,
    discard: bool,
    pending: Option<Request>,
    revision: u64,
    message: String,
    triggers: Vec<(u8, u8)>,
    cursor: usize,
    dragging: Option<usize>,
    pad: u8,
    divisions: usize,
    sensitivity: f32,
    tools: panel::Tools,
}

impl Default for Sampler {
    fn default() -> Self {
        let mut patch = Patch::new(Source::Demo);
        patch.divide(8);
        patch.beat = true;
        for (i, step) in patch.steps.iter_mut().step_by(2).enumerate() {
            *step = Some(i as u8);
        }
        Self {
            patch,
            audio: Some(Audio::demo()),
            fit: fit::Cache::default(),
            worker: None,
            discard: false,
            pending: None,
            revision: 0,
            message: String::new(),
            triggers: Vec::new(),
            cursor: 0,
            dragging: None,
            pad: 0,
            divisions: 8,
            sensitivity: 60.0,
            tools: panel::Tools::Cuts,
        }
    }
}

impl Sampler {
    pub fn source_path(&self) -> Option<&Path> {
        self.patch.source.path()
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn take_triggers(&mut self) -> Vec<(u8, u8)> {
        std::mem::take(&mut self.triggers)
    }
    pub fn save(&self) -> Value {
        serde_json::json!(self.patch)
    }

    fn install(&mut self, patch: Patch, audio: Option<Audio>) {
        self.triggers.clear();
        self.message.clear();
        self.cursor = patch.edges[patch.selected];
        self.dragging = None;
        self.pad = if patch.pitched {
            0
        } else {
            patch.selected as u8
        };
        self.patch = patch;
        self.audio = audio;
        self.fit.invalidate();
        self.revision = self.revision.wrapping_add(1);
    }

    /// Invalid recipes fail atomically. External sources start offline;
    /// `poll` enables rendering only after successful identity verification.
    pub fn restore(&mut self, data: &Value) -> Result<(), String> {
        let patch = Patch::deserialize(data).map_err(|e| format!("Invalid sampler data: {e}"))?;
        if !patch.valid() {
            return Err("Invalid sampler version, source or controls".into());
        }
        self.pending = None;
        self.discard = self.worker.is_some();
        if let Some(path) = patch.source.path() {
            let request = Request {
                path: path.to_owned(),
                verify: Some(patch.source.clone()),
            };
            self.install(patch, None);
            self.request(request);
        } else {
            self.install(patch, Some(Audio::demo()));
        }
        Ok(())
    }

    /// Replace on success only. Loading the same offline source retries verification.
    pub fn load(&mut self, path: PathBuf) {
        let verify = (self.audio.is_none() && self.source_path() == Some(path.as_path()))
            .then(|| self.patch.source.clone());
        self.request(Request { path, verify });
    }

    fn request(&mut self, request: Request) {
        self.message.clear();
        if self.worker.is_some() {
            self.pending = Some(request);
            return;
        }
        let (tx, rx) = mpsc::channel();
        let task = std::thread::Builder::new()
            .name("sampler-decode".into())
            .spawn(move || {
                let result = source::decode(&request.path, request.verify.as_ref())
                    .map_err(|e| format!("{e} · {}", request.path.display()));
                let _ = tx.send(result);
            });
        match task {
            Ok(_) => self.worker = Some(rx),
            Err(e) => self.message = format!("Cannot start sampler decoder: {e}"),
        }
    }

    pub fn poll(&mut self) {
        self.fit.poll();
        let Some(rx) = &self.worker else {
            return;
        };
        let result = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Sampler decoder stopped unexpectedly".into()),
            Ok(result) => result,
        };
        self.worker = None;
        let discard = std::mem::take(&mut self.discard);
        if let Some(next) = self.pending.take() {
            self.request(next);
            return;
        }
        if discard {
            return;
        }
        match result {
            Err(e) => self.message = e,
            Ok((source, audio)) => {
                let patch = if self.audio.is_none() && source == self.patch.source {
                    self.patch.clone()
                } else {
                    Patch::new(source)
                };
                self.install(patch, Some(audio));
            }
        }
    }
}
