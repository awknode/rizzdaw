//! Keep preview DSP, rate conversion and device lifetime on the same worker.
use super::*;
use crate::capture::Audition;
use crate::media::stretch::Workers;
use rizz_media::stream::Source;
use std::sync::mpsc::{self, Sender, TryRecvError};

pub(super) const CHANGED: &str = "Source changed. Locate the original audio.";

pub(super) struct Job {
    // Dropping this on Stop, editor reset or shutdown cancels publication.
    keep: Option<Sender<()>>,
    binding: Option<Source>,
    analyze: bool,
}

impl Job {
    pub(super) fn start(
        workers: &mut Workers,
        edit: Edit,
        source: Native,
        analyze: bool,
    ) -> Result<Self, String> {
        Self::start_with(workers, edit, source, analyze, |frames, rate, active| {
            let mut player = Audition::default();
            player.play_if(frames, rate, false, active)?;
            monitor(active, || {
                player.poll();
                player.position().is_some()
            });
            player.stop();
            Ok(())
        })
    }

    fn start_with(
        workers: &mut Workers,
        edit: Edit,
        source: Native,
        analyze: bool,
        play: impl FnOnce(Vec<[f32; 2]>, u32, &dyn Fn() -> bool) -> Result<(), String> + Send + 'static,
    ) -> Result<Self, String> {
        let binding = match &source {
            Native::Resident(_) => None,
            Native::Paged(scan) => Some(scan.clone()),
        };
        let (tx, rx) = mpsc::channel();
        workers.listen.start("stretch-preview", move |lifetime| {
            let active = || {
                lifetime.strong_count() != 0
                    && matches!(rx.try_recv(), Err(TryRecvError::Empty))
                    && !matches!(&source, Native::Paged(scan) if scan.is_invalidated())
            };
            if analyze {
                return edit.estimate(&source, &active).map(Some);
            }
            let audio = edit.audio(&source, &active)?;
            let rate = edit.rate();
            let frames = preview_frames(&audio, rate);
            drop(audio);
            if active() {
                play(frames, rate, &active)?;
            }
            Ok(None)
        })?;
        Ok(Self {
            keep: Some(tx),
            binding,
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

    pub(super) fn finish(self, workers: &mut Workers) -> Result<Option<Estimate>, String> {
        let result = workers.listen.finish()?;
        if self.keep.is_none() {
            Ok(None)
        } else if self.binding.as_ref().is_some_and(Source::is_invalidated) {
            // The worker can finish before another reader detects a change.
            Err(CHANGED.into())
        } else {
            result
        }
    }
}

// Keep checking the same cancellation predicate while the device drains.
// A changed binding or Stop must not wait out the natural 250 ms tail.
fn monitor(active: &dyn Fn() -> bool, mut playing: impl FnMut() -> bool) {
    let mut drain = None;
    while active() {
        if !playing()
            && drain.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(250)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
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

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_media::stream::{Error, PagePool, Selection, scan};
    use rizzdaw_cli::Staging;

    fn fixture() -> (Staging, Edit, Source) {
        let dir = Staging::new(&std::env::temp_dir()).unwrap();
        let path = dir.path().join("pulses.wav");
        let mut wav = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for frame in 0..96_000 {
            wav.write_sample(if frame % 24_000 < 240 { 16384i16 } else { 0 })
                .unwrap();
        }
        wav.finalize().unwrap();
        let Selection::Paged { source, .. } = scan(&path, 48_000, None, |_| true).unwrap() else {
            panic!("expected paged fixture");
        };
        let mut s = Session::new(&AppOptions {
            paths: Some(AppPaths::under(dir.path())),
            null_audio: true,
            ..Default::default()
        })
        .unwrap();
        s.apply(ModelAction::ImportFiles {
            paths: vec![path],
            track: None,
            at_ticks: 0,
        })
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while s.media.pending() > 0 {
            assert!(Instant::now() < deadline);
            s.tick().unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        let id = s.document().tracks()[0].clips()[0].id();
        let edit = Edit::new(s.document(), id, 1., Transform::default()).unwrap();
        (dir, edit, source)
    }

    fn invalidate(source: &Source) {
        std::fs::File::options()
            .write(true)
            .open(source.path())
            .unwrap()
            .set_len(0)
            .unwrap();
        let (mut pool, _reader) = PagePool::new(1, 1).unwrap();
        assert!(matches!(pool.request(source, 0), Err(Error::Changed)));
    }

    #[test]
    fn completed_estimate_rechecks_shared_scan_before_publication() {
        let (_dir, edit, source) = fixture();
        let mut workers = Workers::default();
        let start = |workers: &mut Workers| {
            let job =
                Job::start(workers, edit.clone(), Native::Paged(source.clone()), true).unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while workers.listen.busy() {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(2));
            }
            job
        };
        let valid = start(&mut workers);
        assert_eq!(valid.finish(&mut workers).unwrap().unwrap().bpm, Some(120.));
        let late = start(&mut workers);
        invalidate(&source);
        assert!(
            late.finish(&mut workers)
                .unwrap_err()
                .contains("Source changed")
        );
    }

    #[test]
    fn audition_observes_another_reader_without_stop_or_generation_change() {
        let (_dir, edit, source) = fixture();
        let mut workers = Workers::default();
        let (started, playing) = mpsc::sync_channel(1);
        let (ended, stopped) = mpsc::sync_channel(1);
        let job = Job::start_with(
            &mut workers,
            edit,
            Native::Paged(source.clone()),
            false,
            move |frames, rate, active| {
                assert_eq!(rate, 48_000);
                assert_eq!(frames[0], [0.5; 2]);
                let mut first = Some(started);
                let deadline = Instant::now() + Duration::from_secs(10);
                monitor(active, || {
                    if let Some(started) = first.take() {
                        started.send(()).unwrap();
                    }
                    assert!(Instant::now() < deadline, "preview failed to stop");
                    true
                });
                ended.send(()).unwrap();
                Ok(())
            },
        )
        .unwrap();
        playing.recv_timeout(Duration::from_secs(10)).unwrap();
        invalidate(&source);
        stopped.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(
            job.finish(&mut workers)
                .unwrap_err()
                .contains("Source changed")
        );
    }
}
