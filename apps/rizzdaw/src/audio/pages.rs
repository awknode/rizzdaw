//! Control-side ownership of verified bindings, drafts and their readers.
//! Workers own no plan pin after handoff. Only the engine halves of the SPSC
//! queues travel with the plan through installation and collector retirement.
use super::*;
use rizz_core::{MediaId, MediaRef};
use rizz_engine::{MediaBuffer, MediaProvider, StreamStats, StreamWorker};
use rizz_media::stream::Source;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

// 14 MiB per desktop including all pending, queued, active and retiring
// graphs. Leave room below 16 MiB for the waveform pass (one page).
const WORKERS: usize = 7;
const PAGES: usize = 32;

pub(crate) struct Provider<'a> {
    pub pages: &'a Pages,
    pub resident: MediaCacheProvider,
}

impl MediaProvider for Provider<'_> {
    fn paged(&self, media: &MediaRef, rate: u32) -> Option<Source> {
        self.pages.source(media.id()).filter(|s| s.rate() == rate)
    }

    fn decoded(&self, media: &MediaRef, rate: u32) -> Option<Arc<dyn MediaBuffer>> {
        self.resident.decoded(media, rate)
    }
}

type Draft = Result<Arc<RenderPlan>, String>;

/// Only a user request can survive a failed prime. A device replacement's
/// synthetic seek belongs to that replacement, never to a later Play.
#[derive(Clone, Copy, Default)]
pub(super) enum SeekIntent {
    #[default]
    None,
    Queued(rizz_core::Ticks),
    Retry(rizz_core::Ticks),
    Resuming(rizz_core::Ticks),
}

pub(crate) struct Pages {
    pub enabled: bool,
    pub generation: u64,
    bindings: HashMap<MediaId, Source>,
    pending: Option<mpsc::Receiver<Draft>>,
    pub ready: Option<Arc<RenderPlan>>,
    workers: Vec<JoinHandle<()>>,
    stopped: Arc<AtomicBool>,
    errors: (mpsc::SyncSender<String>, mpsc::Receiver<String>),
    pub retry: bool,
    pub(super) seek: SeekIntent,
    pub rate_pending: bool,
    pub transport_overflow: bool,
    last: StreamStats,
    reported: Option<Instant>,
}

impl Pages {
    pub fn new() -> Self {
        Self {
            enabled: std::env::var_os("RIZZ_PAGED_PLAYBACK").as_deref()
                == Some(std::ffi::OsStr::new("1")),
            generation: 0,
            bindings: HashMap::new(),
            pending: None,
            ready: None,
            workers: Vec::new(),
            stopped: Arc::new(AtomicBool::new(false)),
            errors: mpsc::sync_channel(WORKERS),
            retry: false,
            seek: SeekIntent::None,
            rate_pending: false,
            transport_overflow: false,
            last: StreamStats::default(),
            reported: None,
        }
    }

    pub fn reset(&mut self) {
        self.cancel();
        self.seek = SeekIntent::None;
        self.rate_pending = false;
        self.bindings.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn bind(&mut self, id: MediaId, source: Option<Source>) {
        if let Some(source) = source {
            self.bindings.insert(id, source);
        } else if self.bindings.remove(&id).is_none() {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn source(&self, id: MediaId) -> Option<Source> {
        self.bindings.get(&id).cloned()
    }

    pub fn wrong_rate(&self, rate: u32) -> bool {
        self.bindings.values().any(|source| source.rate() != rate)
    }

    pub fn preparing(&self) -> bool {
        self.pending.is_some() || self.ready.is_some()
    }

    // Closing this receiver invalidates an in-flight prime without waiting
    // for disk. Its worker remains charged until it actually terminates.
    pub fn cancel(&mut self) {
        self.pending = None;
        self.ready = None;
        self.retry = false;
    }

    pub fn prepare(&mut self, mut plan: RenderPlan, start: i64) -> Result<(), String> {
        if self.workers.len() >= WORKERS {
            return Err("All seven WAV readers still busy".into());
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let stop = self.stopped.clone();
        let errors = self.errors.0.clone();
        let thread = thread::Builder::new().name("wav-pages".into()).spawn(move || {
            let mut worker = match StreamWorker::prepare(&mut plan, PAGES, start) {
                Ok(worker) => worker,
                Err(e) => {
                    let _ = tx.try_send(Err(e.to_string()));
                    return;
                }
            };
            if tx.try_send(Ok(Arc::new(plan))).is_err() {
                return;
            }
            drop(tx);
            let mut reported = false;
            while !stop.load(Ordering::Relaxed) {
                match worker.step() {
                    Ok(false) => break,
                    Ok(true) => (),
                    // A partial update also publishes healthy pages. Keep
                    // pumping even when the sticky failure bit stays set.
                    Err(e) if !reported => {
                        reported = errors.try_send(format!("Paged WAV read failed: {e}. Restore the original file or reopen the project to verify it again.")).is_ok();
                    }
                    Err(_) => (),
                }
                thread::sleep(Duration::from_millis(1));
            }
        }).map_err(|e| e.to_string())?;
        self.workers.push(thread);
        self.pending = Some(rx);
        Ok(())
    }

    pub fn receive(&mut self) -> Result<(), String> {
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(mpsc::TryRecvError::Disconnected) => Err("WAV reader stopped".into()),
                Ok(result) => result,
            };
            self.pending = None;
            self.ready = Some(result?);
        }
        Ok(())
    }

    pub fn submitted(&mut self) {
        self.last = StreamStats::default();
        self.reported = None;
        self.retry = false;
    }

    pub fn poll(&mut self, plan: Option<&RenderPlan>, notices: &mut Vec<String>) {
        if std::mem::take(&mut self.transport_overflow) {
            notices.push(
                "Paged playback transport queue full. Stop queued; retry after loading.".into(),
            );
        }
        while let Some(i) = self.workers.iter().position(JoinHandle::is_finished) {
            if self.workers.swap_remove(i).join().is_err() {
                self.retry = true;
                notices.push("WAV reader stopped. Press Play to retry.".into());
            }
        }
        notices.extend(self.errors.1.try_iter());
        let Some(plan) = plan.filter(|p| p.has_paged_media()) else {
            return;
        };
        let stats = plan.stream_stats();
        if (stats.missing_frames != self.last.missing_frames
            || stats.queue_pressure != self.last.queue_pressure
            || stats.recoveries != self.last.recoveries
            || stats.failed != self.last.failed)
            && self
                .reported
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.last = stats;
            self.reported = Some(Instant::now());
            notices.push(format!("Paged playback · {} missing source frames · {} queue pressure · {} recoveries · read error: {}", stats.missing_frames, stats.queue_pressure, stats.recoveries, stats.failed));
        }
    }

    #[cfg(test)]
    pub fn workers(&self) -> usize {
        self.workers.len()
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        // Audio drops its stream, engine handle, pins and collector first.
        self.cancel();
        self.stopped.store(true, Ordering::Relaxed);
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_audio_io::fake::FakeDevice;

    #[test]
    fn paged_stalled_prime_forwards_stop_but_not_queued_play() {
        let fake = FakeBackend::new();
        fake.add_device(FakeDevice::new("test", "Test"));
        fake.set_default(Some("test"));
        let mut audio =
            Audio::with_backend(Box::new(fake.clone()), false, &AudioSettings::default()).unwrap();
        audio.pages.enabled = true;
        let host = PluginHostService::new_with_clap(rizz_plugin::ScanCache::new());
        let doc = crate::project::untitled();
        audio.transport(TransportCmd::Play);
        audio.flush(&doc, &host).unwrap();
        fake.render(512).unwrap();
        assert!(audio.status().playing);
        let (_blocked_disk, rx) = mpsc::sync_channel(1);
        audio.pages.pending = Some(rx);
        audio.transport(TransportCmd::Play);
        audio.transport(TransportCmd::Stop);
        audio.flush(&doc, &host).unwrap();
        fake.render(512).unwrap();
        assert!(!audio.status().playing);
        assert!(!audio.pending_transport.contains(&TransportCmd::Play));
    }

    #[test]
    fn paged_stalled_prime_expires_in_drain_and_cannot_submit_late() {
        let mut audio = Audio::new(true, &AudioSettings::default()).unwrap();
        audio.rebuild = false;
        let (disk, rx) = mpsc::sync_channel(1);
        audio.pages.pending = Some(rx);
        let (release, wait) = mpsc::sync_channel::<()>(1);
        audio.pages.workers.push(thread::spawn(move || {
            let _ = wait.recv();
        }));
        audio.recovery = Recovery::Drain(Instant::now() - Duration::from_secs(3));
        let host = PluginHostService::new_with_clap(rizz_plugin::ScanCache::new());
        let doc = crate::project::untitled();
        let reason = audio.flush(&doc, &host).unwrap_err();
        assert!(reason.contains("Play"));
        assert!(matches!(audio.recovery, Recovery::Blocked));
        assert!(disk.try_send(Err("late".into())).is_err());
        assert_eq!(audio.submissions, 0);
        assert_eq!(audio.pages.workers(), 1);
        drop(release);
    }
}
