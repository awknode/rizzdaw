//! Keep preview DSP, rate conversion and device lifetime on the same worker.
use super::*;
use crate::capture::Audition;
use rizz_media::{DecodedBuffer, stretch::estimate};
use std::sync::mpsc::{self, Sender, TryRecvError};

pub(super) struct Job {
    // Dropping this on Stop, editor reset or shutdown cancels publication.
    keep: Option<Sender<()>>,
    worker: JoinHandle<Result<Option<Estimate>, String>>,
    analyze: bool,
}

impl Job {
    pub(super) fn start(
        edit: Edit,
        source: Arc<DecodedBuffer>,
        analyze: bool,
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("stretch-preview".into())
            .spawn(move || {
                if analyze {
                    let (offset, input, _) = edit.range(&source)?;
                    return Ok(Some(estimate(&source, offset, input)));
                }
                let audio = edit.audio(&source)?;
                let rate = source.sample_rate();
                let frames = audio[0]
                    .iter()
                    .zip(&audio[audio.len() - 1])
                    .take((rate as usize).saturating_mul(12))
                    .map(|(&l, &r)| [l, r])
                    .collect();
                drop(audio);
                let active = || matches!(rx.try_recv(), Err(TryRecvError::Empty));
                if active() {
                    let mut player = Audition::default();
                    player.play(frames, rate, false)?;
                    while active() && player.position().is_some() {
                        player.poll();
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    // Let the device play its tail on natural completion only.
                    let _ = rx.recv_timeout(Duration::from_millis(250));
                }
                Ok(None)
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            keep: Some(tx),
            worker,
            analyze,
        })
    }

    pub(super) fn status(&self) -> &'static str {
        if self.keep.is_none() {
            "Stopping…"
        } else if self.analyze {
            "Analyzing…"
        } else {
            "Dry preview · up to 12 s"
        }
    }

    pub(super) fn stop(&mut self) {
        self.keep = None;
    }

    pub(super) fn finished(&self) -> bool {
        self.worker.is_finished()
    }

    pub(super) fn finish(self) -> Result<Option<Estimate>, String> {
        let result = self.worker.join().map_err(|_| "Stretch worker stopped")?;
        if self.keep.is_some() {
            result
        } else {
            Ok(None)
        }
    }
}
