use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::{Frame, device};

struct Cursor {
    frames: Arc<Vec<Frame>>,
    index: usize,
    repeat: bool,
    counter: Arc<AtomicU64>,
}

#[cfg(test)]
#[test]
fn wraps_and_silences_without_allocator_calls() {
    use rizz_engine::alloc_guard::{assert_no_alloc, is_installed};
    assert!(is_installed());
    let mut source = Cursor {
        frames: Arc::new(vec![[2.0, -2.0], [f32::NAN, 0.5]]),
        index: 0,
        repeat: true,
        counter: Arc::default(),
    };
    let mut output = [42.0f32; 7];
    assert_no_alloc(|| device::render(&mut source, &mut output, 2));
    assert_eq!(output, [1.0, -1.0, 0.0, 0.5, 1.0, -1.0, 0.0]);
    assert_eq!(source.counter.load(Relaxed), 1);
    source.repeat = false;
    assert_no_alloc(|| device::render(&mut source, &mut output, 1));
    assert_eq!(output, [0.25, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(
        convert(vec![[0.0; 2]; 441], 44100, 48000).unwrap().len(),
        480
    );
}

#[test]
fn invalidation_during_speaker_setup_prevents_device_start() {
    use std::cell::Cell;

    for invalidate in [false, true] {
        let valid = Cell::new(true);
        let mut prepared = None;
        let mut starts = 0;
        let result = prepare_and_play(
            vec![[0.25, -0.5]; 441],
            44_100,
            48_000,
            false,
            |cursor| {
                // Stand in for a paused device that owns the converted cursor.
                assert_eq!(cursor.frames.len(), 480);
                prepared = Some(Arc::downgrade(&cursor.frames));
                valid.set(!invalidate);
                Ok(cursor)
            },
            || valid.get(),
            |cursor| {
                starts += 1;
                Ok(cursor)
            },
        );
        let frames = prepared.expect("speaker must be built before the late check");
        if invalidate {
            assert!(matches!(result, Err(ref e) if e.contains("cancelled")));
            assert_eq!(starts, 0);
            assert!(frames.upgrade().is_none());
        } else {
            let playing = result.unwrap();
            assert_eq!(starts, 1);
            assert!(Arc::ptr_eq(&playing.frames, &playing.stream.frames));
        }
    }
}

impl device::Source for Cursor {
    fn next(&mut self) -> Frame {
        let Some(&frame) = self.frames.get(self.index) else {
            return [0.0; 2];
        };
        self.index = self.index.saturating_add(1);
        if self.repeat && self.index == self.frames.len() {
            self.index = 0;
        }
        frame
    }

    fn publish(&mut self) {
        self.counter.store(self.index as u64, Relaxed);
    }
}

struct Playing<S = device::Playing> {
    stream: S,
    // Keep the final references on the controller until stream teardown.
    frames: Arc<Vec<Frame>>,
    counter: Arc<AtomicU64>,
    source_rate: u32,
    device_rate: u32,
    drain: Option<Instant>,
}

/// One independent preview at a time, through the default output device.
#[derive(Default)]
pub struct Audition(Option<Playing>);

impl Audition {
    /// Replaces any current preview. Rate conversion precedes stream creation.
    pub fn play(&mut self, frames: Vec<Frame>, rate: u32, repeat: bool) -> Result<(), String> {
        self.play_if(frames, rate, repeat, || true)
    }

    /// Check validity on the calling worker at the last point before play.
    /// The predicate is never stored in the stream or sent to the callback.
    pub(crate) fn play_if(
        &mut self,
        frames: Vec<Frame>,
        rate: u32,
        repeat: bool,
        active: impl FnOnce() -> bool,
    ) -> Result<(), String> {
        self.stop();
        if frames.is_empty() || !(1000..=768000).contains(&rate) {
            return Err("Empty preview or unsupported source rate".into());
        }
        let (output, config) = device::output()?;
        self.0 = Some(prepare_and_play(
            frames,
            rate,
            config.sample_rate(),
            repeat,
            |cursor| device::speaker(&output, config, cursor),
            active,
            device::Stream::play,
        )?);
        Ok(())
    }

    pub fn stop(&mut self) {
        self.0 = None;
    }

    /// Next source frame to render (wraps on loop); excludes device latency.
    pub fn position(&self) -> Option<u64> {
        let playing = self.0.as_ref()?;
        let index = playing.counter.load(Relaxed);
        (index < playing.frames.len() as u64 && !playing.stream.failed.load(Relaxed))
            .then(|| index * u64::from(playing.source_rate) / u64::from(playing.device_rate))
    }

    /// Keep submitting silence briefly at EOF so the device plays its tail.
    pub fn poll(&mut self) {
        if let Some(playing) = &mut self.0 {
            if let Some(message) = playing.stream.fault() {
                tracing::warn!("Preview stopped: {message}");
                self.stop();
            } else if playing.counter.load(Relaxed) >= playing.frames.len() as u64
                && playing.drain.get_or_insert_with(Instant::now).elapsed()
                    >= Duration::from_millis(250)
            {
                self.stop();
            }
        }
    }
}

fn prepare_and_play<S, P>(
    frames: Vec<Frame>,
    source_rate: u32,
    device_rate: u32,
    repeat: bool,
    speaker: impl FnOnce(Cursor) -> Result<S, String>,
    active: impl FnOnce() -> bool,
    play: impl FnOnce(S) -> Result<P, String>,
) -> Result<Playing<P>, String> {
    let frames = Arc::new(convert(frames, source_rate, device_rate)?);
    let counter = Arc::new(AtomicU64::default());
    let stream = speaker(Cursor {
        frames: frames.clone(),
        counter: counter.clone(),
        index: 0,
        repeat,
    })?;
    if !active() {
        return Err("Preview cancelled.".into());
    }
    let stream = play(stream)?;
    Ok(Playing {
        stream,
        frames,
        counter,
        source_rate,
        device_rate,
        drain: None,
    })
}

pub(super) fn convert(frames: Vec<Frame>, from: u32, to: u32) -> Result<Vec<Frame>, String> {
    if from == to {
        return Ok(frames);
    }
    // Bound the additional working set for a preview (especially low-rate samples).
    if frames.len() as u64 * u64::from(to.max(from)) > 32_000_000 * u64::from(from) {
        return Err("Preview too large for rate conversion".into());
    }
    let (left, right) = frames
        .into_iter()
        .map(|[l, r]| (device::finite(l), device::finite(r)))
        .unzip();
    let planar =
        rizz_media::resample_planar(&[left, right], from, to).map_err(|e| e.to_string())?;
    Ok(planar[0]
        .iter()
        .zip(&planar[1])
        .map(|(&l, &r)| [l, r])
        .collect())
}
