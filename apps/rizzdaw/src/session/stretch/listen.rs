//! Keep preview DSP, rate conversion and device lifetime on the same worker.
use super::*;
use crate::capture::Audition;
use std::sync::mpsc::{self, Sender, TryRecvError};

pub(super) struct Job {
    // Dropping this on Stop, editor reset or shutdown cancels publication.
    keep: Option<Sender<()>>,
    worker: JoinHandle<Result<Option<Estimate>, String>>,
    analyze: bool,
}

impl Job {
    pub(super) fn start(edit: Edit, source: Native, analyze: bool) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("stretch-preview".into())
            .spawn(move || {
                let active = || matches!(rx.try_recv(), Err(TryRecvError::Empty));
                if analyze {
                    return edit.estimate(&source, &active).map(Some);
                }
                let audio = edit.audio(&source, &active)?;
                let rate = edit.rate();
                let frames = preview_frames(&audio, rate);
                drop(audio);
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

// Limit the transformed output, never the source of a reversed or warped edit.
fn preview_frames(audio: &[Vec<f32>], rate: u32) -> Vec<[f32; 2]> {
    audio[0]
        .iter()
        .zip(&audio[audio.len() - 1])
        .take((rate as usize).saturating_mul(12))
        .map(|(&l, &r)| [l, r])
        .collect()
}

#[test]
fn preview_limits_native_output_and_duplicates_mono_only_for_playback() {
    let mut mono = vec![0.; 529_201];
    mono[529_199] = 0.5;
    mono[529_200] = -1.;
    let frames = preview_frames(&[mono], 44_100);
    assert_eq!(frames.len(), 529_200);
    assert_eq!(frames.last(), Some(&[0.5, 0.5]));
    assert_eq!(
        preview_frames(&[vec![0.25], vec![-0.5]], 48_000),
        [[0.25, -0.5]]
    );
}
