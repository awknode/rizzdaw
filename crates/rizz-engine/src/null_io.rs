//! `NullAudioIo`: drives the engine from a timer thread with no audio device
//! (SPEC §2.3). It calls the same [`Engine::process_block`] as a real
//! callback.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::engine::Engine;

/// A paced, device-less audio driver.
pub struct NullAudioIo {
    stop: Arc<AtomicBool>,
    blocks: Arc<AtomicU64>,
    thread: Option<JoinHandle<Engine>>,
}

impl std::fmt::Debug for NullAudioIo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NullAudioIo")
            .field("blocks", &self.blocks_processed())
            .finish_non_exhaustive()
    }
}

impl NullAudioIo {
    /// Label shown in the UI for this device (SPEC §2.3).
    pub const DEVICE_NAME: &'static str = "Null audio device";

    /// Starts a thread that calls `process_block` with `block` frames of
    /// stereo (2 channels) every `block / sample_rate` seconds and discards
    /// the output.
    ///
    /// # Errors
    /// If the block exceeds the engine buffer limit or the OS cannot spawn a thread.
    pub fn start(mut engine: Engine, block: usize) -> std::io::Result<Self> {
        if block > crate::EngineConfig::MAX_CAPACITY {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                crate::EngineConfig::LIMITS,
            ));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let blocks = Arc::new(AtomicU64::new(0));
        let (s, b) = (Arc::clone(&stop), Arc::clone(&blocks));
        let block = block.max(1);
        let period = Duration::from_secs_f64(block as f64 / f64::from(engine.config().sample_rate));
        let thread = std::thread::Builder::new()
            .name("rizz-null-audio".into())
            .spawn(move || {
                let (mut l, mut r) = (vec![0.0f32; block], vec![0.0f32; block]);
                let mut next = Instant::now();
                while !s.load(Ordering::Acquire) {
                    {
                        let mut out: [&mut [f32]; 2] = [&mut l, &mut r];
                        engine.process_block(&mut out, block);
                    }
                    b.fetch_add(1, Ordering::Relaxed);
                    next += period;
                    let now = Instant::now();
                    if next > now {
                        std::thread::sleep(next - now);
                    } else {
                        // Behind schedule: count an xrun and resynchronise.
                        engine.report_xrun();
                        next = now;
                    }
                }
                engine
            })?;
        Ok(Self {
            stop,
            blocks,
            thread: Some(thread),
        })
    }

    /// Blocks processed so far.
    #[must_use]
    pub fn blocks_processed(&self) -> u64 {
        self.blocks.load(Ordering::Relaxed)
    }

    /// Stops the thread and returns the engine.
    #[must_use]
    pub fn stop(mut self) -> Option<Engine> {
        self.shutdown()
    }

    fn shutdown(&mut self) -> Option<Engine> {
        self.stop.store(true, Ordering::Release);
        self.thread.take().and_then(|t| t.join().ok())
    }
}

impl Drop for NullAudioIo {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
