//! Folder indexing and preview decoding run independently of UI and engine.
mod index;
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
use rizz_ui::app_shell::docks::LibraryView;

/// One worker and at most one pending replacement. Even a completed result
/// is stale if a stop/replacement was requested before the UI collected it.
struct Latest<T> {
    work: fn(&Path, &AtomicBool) -> Result<T, String>,
    running: Option<JoinHandle<Result<T, String>>>,
    cancelled: Arc<AtomicBool>,
    pending: Option<PathBuf>,
}

impl<T: Send + 'static> Latest<T> {
    fn new(work: fn(&Path, &AtomicBool) -> Result<T, String>) -> Self {
        Self {
            work,
            running: None,
            cancelled: Arc::default(),
            pending: None,
        }
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.cancelled.store(true, Relaxed);
    }

    fn request(&mut self, path: PathBuf) {
        self.cancel();
        self.pending = Some(path);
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
            && let Some(path) = self.pending.take()
        {
            self.cancelled = Arc::default();
            let cancel = self.cancelled.clone();
            let work = self.work;
            match std::thread::Builder::new()
                .name("sample-library".into())
                .spawn(move || work(&path, &cancel))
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
const MAX_PACKETS: usize = 1024;
const MAX_SECONDS: usize = 6;
struct Audio {
    frames: Vec<[f32; 2]>,
    rate: u32,
}

fn decode(path: &Path, cancel: &AtomicBool) -> Result<Audio, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err("Preview requires a regular file up to 8 MiB".into());
    }
    let mut packets = 0;
    let audio = rizz_media::decode_file_with_progress(path, &mut |_| {
        packets += 1;
        packets <= MAX_PACKETS && !cancel.load(Relaxed)
    })
    .map_err(|e| {
        if packets > MAX_PACKETS {
            "Sample too long for preview".into()
        } else {
            e.to_string()
        }
    })?;
    let rate = audio.native_rate();
    if !(8000..=192000).contains(&rate) {
        return Err("Unsupported preview sample rate".into());
    }
    let left = audio.buffer.channel(0);
    let right = if audio.buffer.num_channels() > 1 {
        audio.buffer.channel(1)
    } else {
        left
    };
    let frames = left
        .iter()
        .zip(right)
        .take(rate as usize * MAX_SECONDS)
        .map(|(&l, &r)| [l * 0.5, r * 0.5])
        .collect();
    Ok(Audio { frames, rate })
}

pub(super) struct Library {
    pub view: LibraryView,
    scan: Latest<index::Index>,
    decode: Latest<Audio>,
    player: Audition,
}

impl Library {
    pub fn new(root: Option<&Path>) -> Self {
        let mut library = Self {
            view: LibraryView::default(),
            scan: Latest::new(index::scan),
            decode: Latest::new(decode),
            player: Audition::default(),
        };
        if let Some(root) = root {
            library.refresh(root);
        }
        library
    }

    pub fn refresh(&mut self, root: &Path) {
        self.stop();
        self.view.folder = Some(root.to_string_lossy().into_owned().into());
        self.view.samples = Arc::default();
        self.view.status = "Indexing…".into();
        self.scan.request(root.into());
    }

    pub fn preview(&mut self, path: String, null_audio: bool) {
        self.stop();
        if null_audio {
            return;
        }
        self.decode.request(PathBuf::from(&path));
        self.view.preview = Some(path.into());
        self.view.loading = true;
    }

    pub fn stop(&mut self) {
        self.decode.cancel();
        self.player.stop();
        self.view.preview = None;
        self.view.loading = false;
    }

    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        null_audio: bool,
        visible: bool,
    ) -> Result<(), String> {
        self.view.null_audio = null_audio;
        if null_audio || !visible {
            self.stop();
        }
        if let Some(result) = self.scan.poll() {
            ctx.request_repaint();
            match result {
                Ok(index) => {
                    self.view.samples = Arc::new(index.samples);
                    self.view.status = if index.partial {
                        format!("{} samples · partial index", self.view.samples.len())
                    } else {
                        String::new()
                    };
                }
                Err(error) => self.view.status = error,
            }
        }
        self.player.poll();
        if let Some(result) = self.decode.poll() {
            self.view.loading = false;
            if let Err(error) =
                result.and_then(|audio| self.player.play(audio.frames, audio.rate, false))
            {
                self.stop();
                return Err(format!("Preview: {error}"));
            }
        }
        if self.view.preview.is_some() && !self.view.loading && self.player.position().is_none() {
            self.view.preview = None;
            ctx.request_repaint();
        }
        if self.scan.running.is_some()
            || self.decode.running.is_some()
            || self.view.preview.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        Ok(())
    }
}
