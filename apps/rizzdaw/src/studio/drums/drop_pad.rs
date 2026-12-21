//! A WAV assigned to a row occupies an unused slice of the session bank.
//! Decode and repack on a worker. A changed source or draft invalidates delivery.
use super::{Arc, Drums, JoinHandle, PathBuf, Sample, load_sample};
use crate::studio::Studio;

pub(super) struct Job {
    browser_path: Option<PathBuf>,
    revision: u64,
    row: usize,
    slot: usize,
    previous: Option<Arc<[[f32; 2]]>>,
    worker: JoinHandle<Result<Sample, String>>,
}

fn pack(
    previous: Option<&[[f32; 2]]>,
    slot: usize,
    hit: &[[f32; 2]],
) -> Result<Vec<[f32; 2]>, String> {
    let old = previous.unwrap_or_default();
    let width = old.len().div_ceil(16).max(hit.len());
    // Leave room for the float WAV header under load_sample's 16 MiB limit.
    if width > 131_071 {
        return Err("Choose a shorter pad WAV (up to 131,071 frames)".into());
    }
    let mut bank = vec![[0., 0.]; width * 16];
    for (i, chunk) in bank.chunks_exact_mut(width).enumerate() {
        let samples = if i == slot {
            hit
        } else {
            &old[old.len() * i / 16..old.len() * (i + 1) / 16]
        };
        chunk[..samples.len()].copy_from_slice(samples);
    }
    Ok(bank)
}

impl Studio {
    #[cfg(test)]
    pub(crate) fn pad_loading(&self) -> bool {
        self.drums.pad_job.is_some()
    }

    pub(crate) fn pad_target(&self) -> Option<(egui::Rect, usize)> {
        self.drums.drop_target
    }

    pub(crate) fn load_pad(&mut self, path: PathBuf, rate: u32, row: usize, browser: bool) {
        let drums = &mut self.drums;
        if drums.loading.is_some()
            || drums.pad_job.is_some()
            || drums.protected.is_some()
            || row >= drums.rack.pads.len()
        {
            return;
        }
        let Some(slot) = (0..16).find(|i| {
            !drums
                .rack
                .pads
                .iter()
                .any(|p| p.sound == format!("slice:{}", i + 1))
        }) else {
            self.status = "All 16 slices are assigned. Free a slice first.".into();
            return;
        };
        let previous = drums.sample.as_ref().map(|s| s.frames.clone());
        if drums.sample.as_ref().is_some_and(|s| s.rate != rate) {
            self.status = "Reload the slice bank at the current engine rate first".into();
            return;
        }
        let old = previous.clone();
        let browser_path = browser.then(|| path.clone());
        let worker = std::thread::Builder::new()
            .name("pad-wav".into())
            .spawn(move || {
                let hit = load_sample(&path, rate)?;
                let frames = pack(old.as_deref(), slot, &hit)?.into();
                Ok(Sample {
                    frames,
                    rate,
                    name: format!(
                        "Pad bank · {}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ),
                })
            });
        match worker {
            Ok(worker) => {
                drums.pad_job = Some(Job {
                    browser_path,
                    revision: drums.revision,
                    row,
                    slot,
                    previous,
                    worker,
                });
                self.status.clear();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
}

impl Drums {
    pub(super) fn poll_pad(&mut self) {
        if !self
            .pad_job
            .as_ref()
            .is_some_and(|j| j.worker.is_finished())
        {
            return;
        }
        let Some(job) = self.pad_job.take() else {
            return;
        };
        let same = match (&job.previous, &self.sample) {
            (Some(old), Some(new)) => Arc::ptr_eq(old, &new.frames),
            (None, None) => true,
            _ => false,
        };
        if !same
            || self.loading.is_some()
            || self.revision != job.revision
            || job.row >= self.rack.pads.len()
        {
            self.load_error = Some("Pad changed during load · Drop again".into());
            return;
        }
        match job
            .worker
            .join()
            .unwrap_or_else(|_| Err("Pad decoder stopped".into()))
        {
            Ok(sample) => {
                self.replace_bank(sample, Some((job.row, job.slot)));
                self.accepted_browser = job.browser_path;
            }
            Err(error) => self.load_error = Some(error),
        }
    }
}

#[test]
fn undo_across_reused_slots_restores_audio_and_assignment_together() {
    let mut drums = Drums::default();
    let sample = |v| Sample {
        name: "test".into(),
        rate: 48000,
        frames: vec![[v, v]; 256].into(),
    };
    for (i, slot) in [0, 1, 0].into_iter().enumerate() {
        drums.replace_bank(sample(i as f32), Some((0, slot)));
    }
    for (i, slot) in [(1., 2), (0., 1)] {
        drums.edited(drums.rack.clone(), false, true);
        assert_eq!(drums.sample(48000).unwrap()[0], [i, i]);
        assert_eq!(drums.rack.pads[0].sound, format!("slice:{slot}"));
    }
    drums.edited(drums.rack.clone(), false, true);
    assert_eq!(drums.rack.pads[0].sound, "kick");
    assert!(drums.sample.is_none());
}

#[test]
fn fresh_pad_preserves_slice_boundaries_and_other_channels() {
    let old = (0..41).map(|i| [i as f32, -(i as f32)]).collect::<Vec<_>>();
    let hit = vec![[0.25, -0.75]; 96];
    let bank = pack(Some(&old), 3, &hit).unwrap();
    assert_eq!(&bank[288..384], hit);
    for (i, chunk) in bank.as_chunks::<96>().0.iter().enumerate() {
        if i != 3 {
            let original = &old[i * 41 / 16..(i + 1) * 41 / 16];
            assert_eq!(&chunk[..original.len()], original);
        }
    }
}
