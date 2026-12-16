//! Non-real-time sampler editor. All renders (including auditions) allocate;
//! send only prepared PCM to the audio side. Poll from the host UI update.

mod fit;
mod layers;
pub(crate) use fit::{fit_loop, tonal};
mod panel;
mod render;
mod source;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use layers::{Bank, Layer, Zone};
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
    /// Free duration as a percentage of the original (untuned) selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stretch: Option<u16>,
    reverse: bool,
    gain_db: f32,
    attack_ms: f32,
    release_ms: f32,
    sustain: bool,
    beat: bool,
    steps: [Option<u8>; STEPS],
    #[serde(default, skip_serializing_if = "Zone::plain")]
    zone: Zone,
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
            stretch: None,
            reverse: false,
            gain_db: 0.0,
            attack_ms: 0.0,
            release_ms: 4.0,
            sustain: false,
            beat: false,
            steps: [None; STEPS],
            zone: Zone::default(),
        }
    }

    fn valid(&self) -> bool {
        self.version == 1
            && self.source.valid()
            && self.zone.valid()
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
                .stretch
                .is_none_or(|pct| self.fit_steps.is_none() && (25..=400).contains(&pct))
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
    browser: bool,
    path: PathBuf,
    target: Target,
}

struct Delivery {
    loaded: Loaded,
    browser_path: Option<PathBuf>,
}

enum Target {
    Sample,
    Restore(Bank),
    Clip(std::ops::Range<usize>),
    Add(Option<ClipSource>),
}

pub(crate) struct ClipSource {
    pub range: std::ops::Range<usize>,
    pub hash: String,
    pub rate: u32,
}

struct Loaded {
    layers: Vec<Layer>,
    active: usize,
    append: bool,
}

impl Target {
    fn decode(self, path: &Path) -> Result<Loaded, String> {
        if let Target::Restore(bank) = self {
            return bank.decode();
        }
        let (source, audio) = source::decode(path, None)?;
        let append = matches!(self, Target::Add(_));
        let range = match self {
            Target::Clip(range) => Some(range),
            Target::Add(Some(clip)) => {
                if !matches!(&source, Source::File {hash, rate, ..} if *hash == clip.hash && *rate == clip.rate)
                {
                    return Err("Timeline audio changed · reload the project media".into());
                }
                Some(clip.range)
            }
            _ => None,
        };
        let mut patch = Patch::new(source);
        patch.pitched = append;
        if let Some(range) = range {
            let end = range.end.min(patch.source.frames());
            if range.start >= end {
                return Err("Clip has no audio in the requested range".into());
            }
            patch.edges = vec![range.start, end];
            patch.release_ms = 0.;
        }
        Ok(Loaded {
            layers: vec![Layer {
                patch,
                audio: Some(audio),
            }],
            active: 0,
            append,
        })
    }
}

type Decoded = Result<(Source, Audio), String>;

/// UI-owned editor with one decoding worker and one replaceable pending request.
pub struct Sampler {
    patch: Patch,
    audio: Option<Audio>,
    fit: fit::Cache,
    worker: Option<Receiver<Result<Delivery, String>>>,
    pub(crate) accepted_browser: Option<PathBuf>,
    others: Vec<Layer>,
    active: usize,
    keys: bool,
    octave: u8,
    velocity: u8,
    rotation: std::cell::RefCell<render::Rotation>,
    drum_request: bool,
    pub(crate) timeline_drop: Option<rizz_core::ClipId>,
    clip_offline: bool,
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
            accepted_browser: None,
            others: Vec::new(),
            active: 0,
            keys: false,
            octave: 5,
            velocity: 110,
            rotation: Default::default(),
            drum_request: false,
            timeline_drop: None,
            clip_offline: false,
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
    pub(crate) fn loading(&self) -> bool {
        self.worker.is_some()
    }

    pub fn source_path(&self) -> Option<&Path> {
        if self.clip_offline {
            return None;
        }
        self.patch.source.path()
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn take_triggers(&mut self) -> Vec<(u8, u8)> {
        std::mem::take(&mut self.triggers)
    }
    pub fn save(&self) -> Value {
        if self.others.is_empty() {
            serde_json::json!(self.patch)
        } else {
            serde_json::json!(self.bank())
        }
    }

    fn install(&mut self, patch: Patch, audio: Option<Audio>) {
        self.others.clear();
        self.active = 0;
        self.rotation.get_mut().clear();
        self.drum_request = false;
        self.clip_offline = false;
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
        let bank = Bank::parse(data)?;
        self.pending = None;
        self.discard = self.worker.is_some();
        if let Some(path) = bank.layers.iter().find_map(|p| p.source.path()) {
            let request = Request {
                browser: false,
                path: path.to_owned(),
                target: Target::Restore(bank.clone()),
            };
            self.install_layers(bank.offline());
            self.request(request);
        } else {
            self.install_layers(bank.decode()?);
        }
        Ok(())
    }

    /// Replace on success only. Loading the same offline source retries verification.
    pub fn load(&mut self, path: PathBuf) {
        self.load_from(path, false);
    }

    pub(crate) fn load_from(&mut self, path: PathBuf, browser: bool) {
        let target = if self.audio.is_none()
            && !self.clip_offline
            && self
                .bank()
                .layers
                .iter()
                .any(|p| p.source.path() == Some(path.as_path()))
        {
            Target::Restore(self.bank())
        } else {
            Target::Sample
        };
        self.request(Request {
            path,
            target,
            browser,
        });
    }

    /// Follow a verified arrangement source. Keep the whole decoded sample so
    /// either trim handle can be extended again in native frames.
    pub fn load_clip(&mut self, path: PathBuf, start_frame: usize, length_frames: usize) {
        self.audio = None;
        self.fit.invalidate();
        self.triggers.clear();
        self.dragging = None;
        self.request(Request {
            browser: false,
            path,
            target: Target::Clip(start_frame..start_frame.saturating_add(length_frames)),
        });
    }

    /// Includes a clip queued behind a superseded decode.
    pub fn clip_pending(&self) -> bool {
        self.clip_offline && self.worker.is_some()
    }

    fn request(&mut self, request: Request) {
        self.message.clear();
        self.clip_offline = matches!(request.target, Target::Clip(_));
        if self.clip_offline {
            self.message = format!("Loading clip · {}", request.path.display());
        }
        if self.worker.is_some() {
            self.pending = Some(request);
            return;
        }
        let (tx, rx) = mpsc::channel();
        let task = std::thread::Builder::new()
            .name("sampler-decode".into())
            .spawn(move || {
                let result = request
                    .target
                    .decode(&request.path)
                    .map_err(|e| format!("{e} · {}", request.path.display()));
                let _ = tx.send(result.map(|loaded| Delivery {
                    loaded,
                    browser_path: request.browser.then_some(request.path),
                }));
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
            Ok(delivery) => {
                // Only complete sample loads carry a browser path, never append jobs.
                self.install_layers(delivery.loaded);
                self.accepted_browser = delivery.browser_path;
            }
        }
    }
}
