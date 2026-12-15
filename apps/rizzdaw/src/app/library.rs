//! Folder indexing and preview decoding run independently of UI and engine.
mod actions;
mod audition;
mod index;
mod racks;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::capture::Audition;
use crate::{midi::MidiStudio, studio::pattern};
use rizz_ui::app_shell::docks::{LibraryView, SoundKind, Wave};

type Job<T> = Box<dyn FnOnce(&AtomicBool) -> Result<T, String> + Send>;
type StylePreview =
    Arc<dyn Fn(crate::Starter, &AtomicBool) -> Result<Vec<[f32; 2]>, String> + Send + Sync>;

impl crate::RizzApp {
    /// Share the native first-run preview worker with the browser. The
    /// renderer runs on the same cancellable queue as other auditions.
    pub fn set_style_preview(
        &mut self,
        render: impl Fn(crate::Starter, &AtomicBool) -> Result<Vec<[f32; 2]>, String>
        + Send
        + Sync
        + 'static,
    ) {
        self.files.style_preview = Some(Arc::new(render));
    }
}

/// One worker and at most one pending replacement. Even a completed result
/// is stale if a stop/replacement was requested before the UI collected it.
struct Latest<T> {
    running: Option<JoinHandle<Result<T, String>>>,
    cancelled: Arc<AtomicBool>,
    pending: Option<Job<T>>,
}

impl<T: Send + 'static> Latest<T> {
    fn new() -> Self {
        Self {
            running: None,
            cancelled: Arc::default(),
            pending: None,
        }
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.cancelled.store(true, Relaxed);
    }

    fn request(&mut self, job: Job<T>) {
        self.cancel();
        self.pending = Some(job);
    }

    fn poll(&mut self) -> Option<Result<T, String>> {
        if self.running.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(worker) = self.running.take()
        {
            let result = worker
                .join()
                .unwrap_or_else(|_| Err("Sample worker failed".into()));
            if !self.cancelled.load(Relaxed) {
                return Some(result);
            }
        }
        if self.running.is_none()
            && let Some(work) = self.pending.take()
        {
            self.cancelled = Arc::default();
            let cancel = self.cancelled.clone();
            match std::thread::Builder::new()
                .name("sample-library".into())
                .spawn(move || work(&cancel))
            {
                Ok(handle) => self.running = Some(handle),
                Err(error) => return Some(Err(error.to_string())),
            }
        }
        None
    }
}

impl<T> Drop for Latest<T> {
    fn drop(&mut self) {
        self.cancelled.store(true, Relaxed);
    }
}

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SECONDS: usize = 6;
// Allow modest overs on floating-point sources; existing sample preview gain
// halves this to full scale. Rendered mixes and sinc ringing get more headroom.
const SOURCE_LIMIT: f32 = 2.;
const OUTPUT_LIMIT: f32 = 4.;
struct Audio {
    frames: Vec<[f32; 2]>,
    rate: u32,
    repeat: bool,
    wave: Wave,
}

impl Audio {
    fn new(frames: Vec<[f32; 2]>, rate: u32, repeat: bool, title: String) -> Result<Self, String> {
        // Validate while reducing on the worker. f32::max alone can hide NaNs.
        let peaks = frames
            .chunks(frames.len().div_ceil(160).max(1))
            .map(|chunk| {
                chunk.iter().flatten().try_fold(0f32, |peak, v| {
                    if !v.is_finite() || v.abs() > OUTPUT_LIMIT {
                        return Err("Invalid preview output");
                    }
                    Ok(peak.max(v.abs()))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let wave = Wave {
            title,
            peaks,
            frames: frames.len(),
            seconds: frames.len() as f32 / rate as f32,
        };
        Ok(Self {
            frames,
            rate,
            repeat,
            wave,
        })
    }
}

#[derive(Default, Clone, Copy)]
enum Tuning {
    #[default]
    Unknown,
    Unpitched,
    Shift(i8),
}

#[derive(Default)]
struct Recipe {
    style: Option<(&'static str, Option<StylePreview>)>,
    effect: Option<(SoundKind, u8)>,
    preset: Option<(&'static str, u8)>,
    title: String,
    midi: bool,
    rack: bool,
    looped: bool,
    sync_from: Option<f64>,
    tuning: Tuning,
    tempo: f64,
}

fn decode(path: &Path, cancel: &AtomicBool, recipe: Recipe) -> Result<Audio, String> {
    if let Some((id, render)) = recipe.style {
        let style = crate::Starter::lookup(id).ok_or("Unknown style")?;
        let render = render.ok_or("Style preview requires the desktop companion CLI")?;
        return Audio::new(render(style, cancel)?, 48000, false, recipe.title);
    }
    if let Some((kind, key)) = recipe.effect {
        if let SoundKind::Forge(name) = kind {
            return audition::forge(name, key, recipe.tempo, cancel);
        }
        if matches!(kind, SoundKind::MusicRack(_) | SoundKind::DrumKit(_)) {
            return racks::preview(kind, key, recipe.tempo, recipe.title, cancel);
        }
        return audition::effect(kind, key, recipe.tempo, recipe.title, cancel);
    }
    if let Some((name, key)) = recipe.preset {
        let tone = crate::midi::Tone::named(name).ok_or("Unknown Inspire preset")?;
        let frames = crate::midi::synth::audition(tone, key, 100, 24000, recipe.tempo);
        return Audio::new(frames, 24000, false, recipe.title);
    }
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err("Preview requires a regular file up to 8 MiB".into());
    }
    if recipe.rack {
        let rate = 24000;
        let frames = crate::studio::read_kit(path)?.render(recipe.tempo, rate, None)?;
        return Audio::new(frames, rate, false, recipe.title);
    }
    if recipe.midi {
        let mut roll = MidiStudio::default();
        roll.import_path(path)?;
        let rate = 24000;
        let frames = roll.render(recipe.tempo, rate)?;
        return Audio::new(frames, rate, false, recipe.title);
    }
    use rizz_media::decode::{Preview, decode_preview};
    let mode = if recipe.looped {
        Preview::Loop
    } else {
        Preview::OneShot
    };
    let audio = decode_preview(path, mode, cancel).map_err(|e| e.to_string())?;
    let rate = audio.native_rate();
    let left = audio.buffer.channel(0);
    let right = if audio.buffer.num_channels() > 1 {
        audio.buffer.channel(1)
    } else {
        left
    };
    if cancel.load(Relaxed) {
        return Err("Preview cancelled".into());
    }
    let mut frames = Vec::with_capacity(left.len());
    for (l, r) in left.chunks(4096).zip(right.chunks(4096)) {
        if cancel.load(Relaxed) {
            return Err("Preview cancelled".into());
        }
        for (&l, &r) in l.iter().zip(r) {
            if !l.is_finite() || !r.is_finite() || l.abs() > SOURCE_LIMIT || r.abs() > SOURCE_LIMIT
            {
                return Err("Invalid preview sample: expected finite PCM within ±2".into());
            }
            frames.push([l * 0.5, r * 0.5]);
        }
    }
    drop(audio);
    if cancel.load(Relaxed) {
        return Err("Preview cancelled".into());
    }
    let tuning = match recipe.tuning {
        Tuning::Shift(_) if !crate::sampler::tonal(&frames, rate) => Tuning::Unpitched,
        other => other,
    };
    let shift = match tuning {
        Tuning::Shift(n) => n,
        _ => 0,
    };
    let ratio = recipe.sync_from.map_or(1., |source| source / recipe.tempo);
    let (frames, applied) = crate::sampler::fit_loop(frames, rate, ratio, shift, cancel)?;
    let pitch = match tuning {
        Tuning::Unknown => "Original pitch · key unclear".into(),
        Tuning::Unpitched => "Original pitch · unpitched".into(),
        Tuning::Shift(0) => "Original pitch · in key".into(),
        Tuning::Shift(_) if applied == 0 => "Original pitch · fit limit".into(),
        Tuning::Shift(_) => format!("{applied:+} st"),
    };
    let title = if recipe.sync_from.is_some() {
        format!("{pitch} · {} BPM · {}", recipe.tempo, recipe.title)
    } else {
        format!("{pitch} · {}", recipe.title)
    };
    Audio::new(frames, rate, recipe.looped, title)
}

struct PendingMidi {
    target: Option<rizz_core::TrackId>,
    reply: pattern::Pending,
    _permit: Arc<()>,
    path: String,
    epoch: u64,
}

pub(super) struct Library {
    escape_frame: Option<u64>,
    forge: Option<actions::PendingForge>,
    epoch: Option<u64>,
    style_preview: Option<StylePreview>,
    style: Option<actions::PendingStyle>,
    key: u8,
    keyed_preview: bool,
    pub view: LibraryView,
    scan: Latest<index::Index>,
    decode: Latest<Audio>,
    player: Audition,
    silent: bool,
    midi: Option<PendingMidi>,
}

impl Library {
    pub(super) fn creating_song(&self) -> bool {
        self.style.is_some()
    }

    pub fn new(root: Option<&Path>) -> Self {
        let mut library = Self {
            escape_frame: None,
            forge: None,
            epoch: None,
            style_preview: None,
            style: None,
            key: 60,
            keyed_preview: false,
            view: LibraryView {
                sync: true,
                tempo: 120.,
                ..Default::default()
            },
            scan: Latest::new(),
            decode: Latest::new(),
            player: Audition::default(),
            silent: false,
            midi: None,
        };
        library.refresh(root);
        library
    }

    pub fn refresh(&mut self, root: Option<&Path>) {
        self.forge = None;
        self.stop();
        self.view.wave = None;
        self.view.folder = root.map(|p| p.to_string_lossy().into_owned().into());
        self.view.samples = Arc::default();
        self.view.status = "Indexing…".into();
        let user = root.map(Path::to_owned);
        self.scan.request(Box::new(move |cancel| {
            index::combined(user.as_deref(), cancel)
        }));
    }

    pub fn preview(&mut self, path: String, silent: bool) {
        self.stop();
        self.view.wave = None;
        self.silent = silent;
        let mut recipe = Recipe {
            tempo: self.view.tempo,
            ..Default::default()
        };
        if let Some(item) = self.view.samples.iter().find(|s| s.path == path) {
            recipe.title = item.name.clone();
            if let SoundKind::Style(id) = item.kind {
                recipe.style = Some((id, self.style_preview.clone()));
            }
            if let SoundKind::Inspire(name) = item.kind {
                recipe.preset = Some((name, self.key));
            }
            if matches!(
                item.kind,
                SoundKind::Device(_)
                    | SoundKind::Forge(_)
                    | SoundKind::Chain(_)
                    | SoundKind::MusicRack(_)
                    | SoundKind::DrumKit(_)
            ) {
                recipe.effect = Some((item.kind, self.key));
            }
            recipe.midi = item.kind == SoundKind::Midi;
            recipe.rack = item.kind == SoundKind::Rack;
            recipe.looped = item.category == "Loops";
            if item.kind == SoundKind::Audio {
                recipe.tuning = index::tuning(item, self.key);
            }
            if self.view.sync && recipe.looped {
                recipe.sync_from = item.bpm;
            }
        }
        self.keyed_preview = recipe.preset.is_some()
            || recipe
                .effect
                .is_some_and(|(kind, _)| !matches!(kind, SoundKind::DrumKit(_)))
            || matches!(recipe.tuning, Tuning::Shift(_));
        let file = PathBuf::from(&path);
        self.decode
            .request(Box::new(move |cancel| decode(&file, cancel, recipe)));
        self.view.preview = Some(path.into());
        self.view.loading = true;
    }

    pub fn stop(&mut self) {
        self.keyed_preview = false;
        self.decode.cancel();
        self.player.stop();
        self.view.preview = None;
        self.view.loading = false;
        self.view.progress = 0.;
    }

    pub fn remember(&mut self, path: &str) {
        if path.is_empty() || self.view.recent.first().is_some_and(|p| p == path) {
            return;
        }
        let recent = Arc::make_mut(&mut self.view.recent);
        recent.retain(|p| p != path);
        recent.insert(0, path.to_owned());
        recent.truncate(64);
    }

    pub fn favorite(&mut self, path: String) {
        let favorites = Arc::make_mut(&mut self.view.favorites);
        if let Some(i) = favorites.iter().position(|p| *p == path) {
            favorites.remove(i);
        } else {
            favorites.push(path);
        }
    }

    pub(super) fn capture_escape(&mut self, ctx: &egui::Context) {
        // Raw events survive egui's drag cancellation. Keep the veto across
        // layout retries of this frame, even when the retry has no events.
        if ctx.input(|i| {
            i.raw.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        pressed: true,
                        ..
                    }
                )
            })
        }) {
            self.escape_frame = Some(ctx.cumulative_frame_nr());
        }
    }

    pub(super) fn escape_pressed(&self, ctx: &egui::Context) -> bool {
        self.escape_frame == Some(ctx.cumulative_frame_nr())
    }

    pub(super) fn cancel_midi(&mut self) {
        self.midi = None;
    }

    pub(super) fn guard_midi_publication(&mut self, ctx: &egui::Context, session: &crate::Session) {
        self.check_midi_epoch(session.studio_epoch());
        // A local rack draft doesn't advance the document generation.
        if self.escape_pressed(ctx)
            || self
                .midi
                .as_ref()
                .and_then(|m| m.target)
                .is_some_and(|id| session.rack_draft_pending(ctx, id))
        {
            self.cancel_midi();
        }
    }

    pub(super) fn check_midi_epoch(&mut self, epoch: u64) {
        if self.midi.as_ref().is_some_and(|m| m.epoch != epoch) {
            self.cancel_midi();
        }
    }

    fn place_midi(
        &mut self,
        session: &mut crate::Session,
        path: &str,
        at: i64,
        target: Option<rizz_core::TrackId>,
    ) -> Result<(), String> {
        if self.midi.is_some()
            || self.style.is_some()
            || session.media.importing()
            || session.is_saving()
            || session.recovery_path().is_some()
        {
            return Err("Finish saving or importing first".into());
        }
        let mut roll = MidiStudio::default();
        roll.import_path(Path::new(path))?;
        let permit = Arc::new(());
        let edit = pattern::Edit::browser(session, rizz_core::Ticks(at), &roll, target, &permit)?;
        self.midi = Some(PendingMidi {
            target,
            reply: session.import_pattern(edit)?,
            _permit: permit,
            epoch: session.studio_epoch(),
            path: path.to_owned(),
        });
        Ok(())
    }

    pub(super) fn sync_tonic(&mut self, ctx: &egui::Context) {
        let key = LibraryView::audition_key(ctx);
        if key != self.key && self.keyed_preview {
            self.stop();
            self.view.wave = None;
        }
        self.key = key;
    }

    pub(super) fn poll_midi(&mut self, ctx: &egui::Context, epoch: u64) -> Result<(), String> {
        self.check_midi_epoch(epoch);
        if let Some(pending) = self.midi.take() {
            match pending.reply.try_recv() {
                Ok(Ok(_)) => {
                    self.remember(&pending.path);
                    ctx.request_repaint();
                }
                Ok(Err(e)) => return Err(e),
                Err(std::sync::mpsc::TryRecvError::Empty) => self.midi = Some(pending),
                Err(_) => return Err("MIDI import interrupted".into()),
            }
        }
        Ok(())
    }

    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        null_audio: bool,
        visible: bool,
    ) -> Result<(), String> {
        self.view.null_audio = null_audio;
        self.sync_tonic(ctx);
        if (null_audio && !self.silent) || !visible {
            self.stop();
        }
        if let Some(result) = self.scan.poll() {
            ctx.request_repaint();
            match result {
                Ok(index) => {
                    self.view.samples = Arc::new(index.samples);
                    self.view.status = if index.partial {
                        format!("{} files · partial index", self.view.samples.len())
                    } else {
                        index.notice
                    };
                }
                Err(error) => self.view.status = error,
            }
        }
        self.player.poll();
        if let Some(result) = self.decode.poll() {
            self.view.loading = false;
            ctx.request_repaint();
            if let Err(error) = result.and_then(|audio| {
                if audio.frames.is_empty() {
                    return Err("Empty preview".into());
                }
                if !self.silent {
                    self.player.play(audio.frames, audio.rate, audio.repeat)?;
                }
                self.view.wave = Some(Arc::new(audio.wave));
                Ok::<(), String>(())
            }) {
                self.stop();
                return Err(format!("Preview: {error}"));
            }
            if let Some(path) = self.view.preview.clone() {
                self.remember(&path);
            }
        }
        if let Some(wave) = &self.view.wave
            && let Some(pos) = self.player.position()
        {
            self.view.progress = pos as f32 / wave.frames.max(1) as f32;
        }
        if self.view.preview.is_some() && !self.view.loading && self.player.position().is_none() {
            self.view.preview = None;
            ctx.request_repaint();
        }
        if self.scan.running.is_some()
            || self.midi.is_some()
            || self.decode.running.is_some()
            || self.view.preview.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        Ok(())
    }
}
