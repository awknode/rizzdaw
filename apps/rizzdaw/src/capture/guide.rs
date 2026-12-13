//! Snapshot once, render one traversal before opening the input, repeat from
//! absolute output endpoints. No transport, UI, disk or plugin calls on RT.
use std::sync::{Arc, atomic::Ordering::Relaxed};

use rizz_core::{ConstantTempoMap, Document, Ticks, TimeMap};
use rizz_engine::{
    CompileIssueKind, DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins,
    OfflineRenderer, compile,
};
use rizz_media::MediaCache;

use super::{
    Frame, Live,
    metronome::{CountIn, Settings, Window},
};

#[derive(Clone)]
pub(crate) struct Backing {
    pub doc: Arc<Document>,
    pub cache: Arc<MediaCache>,
    pub rate: u32,
}

pub(super) struct Guide {
    audio: Vec<Frame>,
    lead: usize,
    count: u64,
    ends: Vec<u64>,
    source_rate: u32,
    output_rate: u32,
}

impl Backing {
    pub(super) fn render(
        &self,
        at: i64,
        window: Window,
        output: ConstantTempoMap,
        settings: &Settings,
        live: &Live,
    ) -> Result<Guide, String> {
        let map = ConstantTempoMap::new(self.doc.tempo(), self.rate).map_err(|e| e.to_string())?;
        let start = map.ticks_to_samples(Ticks(at)).0;
        let count = CountIn::new(map, settings.count_bars).frames as i64;
        let first = (start - count).max(0);
        let mut last = start;
        for clip in self.doc.tracks().iter().flat_map(|track| track.clips()) {
            let end = clip
                .start()
                .0
                .checked_add(clip.length().0)
                .ok_or("Invalid clip range")?;
            last = last.max(map.ticks_to_samples(Ticks(end)).0);
        }
        if window.length > 0 {
            last = last.min(start.saturating_add(window.endpoint(map, 1) as i64));
        }
        // Bound memory by one pass (including pre-roll), not the number of
        // takes. Don't render an arbitrarily long empty tail in manual mode.
        let frames = last - first;
        if frames > 24_000_000 {
            return Err(
                "Choose a shorter backing range (24 million frames including count-in)".into(),
            );
        }
        if live.stop.load(Relaxed) {
            return Err("Recording cancelled".into());
        }
        // Project playback looping must never wrap a pre-roll or override a
        // fixed-bar or manual take. Never borrow the live CLAP processors.
        let linear = (*self.doc)
            .clone()
            .with_loop(None, false)
            .map_err(|e| e.to_string())?;
        let plan = compile(
            &linear,
            &MediaCacheProvider::new(self.cache.clone()),
            &DspProcessorFactory::new(),
            &NoPlugins,
            EngineConfig::new(self.rate, 512),
        )
        .map_err(|e| e.to_string())?;
        if plan
            .report()
            .warnings
            .iter()
            .any(|w| w.kind == CompileIssueKind::MediaUnavailable)
        {
            return Err(
                "Backing media unavailable. Locate missing files or wait for decoding.".into(),
            );
        }
        let mut render = OfflineRenderer::new(Arc::new(plan), 512).map_err(|e| e.to_string())?;
        render.start_at(first);
        let mut audio = Vec::new();
        audio
            .try_reserve_exact(frames as usize)
            .map_err(|_| "Not enough memory for backing")?;
        let (mut left, mut right) = ([0.; 512], [0.; 512]);
        while audio.len() < frames as usize {
            if live.stop.load(Relaxed) {
                return Err("Recording cancelled".into());
            }
            let n = (frames as usize - audio.len()).min(left.len());
            render.render_into(&mut left[..n], &mut right[..n]);
            audio.extend((0..n).map(|i| [left[i], right[i]]));
        }
        let ends = if window.length == 0 {
            vec![u64::MAX]
        } else {
            (1..=window.passes)
                .map(|p| window.endpoint(output, p))
                .collect()
        };
        Ok(Guide {
            audio,
            lead: (start - first) as usize,
            count: CountIn::new(output, settings.count_bars).frames,
            ends,
            source_rate: self.rate,
            output_rate: output.sample_rate(),
        })
    }
}

impl Guide {
    pub fn sample(&self, frame: u64) -> Frame {
        let relative = if frame < self.count {
            -((self.count - frame) as f64)
        } else {
            let pos = frame - self.count;
            let mut previous = 0;
            for &end in &self.ends {
                if pos < end {
                    break;
                }
                previous = end;
            }
            if self.ends.last() == Some(&previous) {
                return [0.; 2];
            }
            (pos - previous) as f64
        };
        // Only the headphone guide needs rate conversion. WAVs stay native.
        // Multiply before dividing: an exact sample-zero strike in pre-roll
        // can otherwise round just below zero when rates differ.
        let source =
            self.lead as f64 + relative * f64::from(self.source_rate) / f64::from(self.output_rate);
        if source < 0. {
            return [0.; 2];
        }
        let index = source as usize;
        let Some(&[l, r]) = self.audio.get(index) else {
            return [0.; 2];
        };
        let &[a, b] = self.audio.get(index.saturating_add(1)).unwrap_or(&[0.; 2]);
        let mix = source.fract() as f32;
        [l + mix * (a - l), r + mix * (b - r)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::{device::Source, input::Monitor, metronome::Click};
    use rizz_core::{Clip, ClipId, MediaId, MediaRef, Rgb, Track, TrackId, document::Blake3Hex};
    use rizz_engine::alloc_guard::assert_no_alloc;

    #[test]
    fn rendered_backing_pre_roll_and_repetition_follow_input_without_ui_polling() {
        let id = MediaId::new();
        let mut samples = vec![0.; 48000];
        samples[0] = 0.5;
        samples[24000] = 1.;
        let cache = Arc::new(MediaCache::new());
        cache.insert(
            id,
            Arc::new(rizz_media::DecodedBuffer::new(vec![samples], 48000).unwrap()),
        );
        let media = MediaRef::new(
            id,
            "pulse.wav",
            Blake3Hex::new("ab".repeat(32)).unwrap(),
            1,
            48000,
            48000,
        )
        .unwrap();
        let clip = Clip::new(ClipId::new(), id, Ticks(0), Ticks(1920)).unwrap();
        let track = Track::new(TrackId::new(), "Impulse", Rgb::new(1, 2, 3))
            .with_clips(vec![Arc::new(clip)]);
        let doc = (*crate::project::untitled())
            .clone()
            .with_media(Arc::new(media))
            .with_track(Arc::new(track))
            .with_loop(Some((Ticks(0), Ticks(480))), true)
            .unwrap();
        let map = ConstantTempoMap::new(doc.tempo(), 44100).unwrap();
        let backing = Backing {
            doc: Arc::new(doc),
            cache,
            rate: 48000,
        };
        let window = Window {
            start: 960,
            length: 960,
            passes: 3,
        };
        let settings = Settings {
            count_bars: 1,
            volume: 0,
            through_take: false,
        };
        let live = Arc::new(Live::default());
        live.rate.store(48000, Relaxed);
        let guide = Arc::new(backing.render(960, window, map, &settings, &live).unwrap());
        let mut click = Click::new(&settings, map, 0);
        click.punch(window);
        let (mut monitor, _retired) = Monitor::new(None, Some(click), live.clone(), 480);
        monitor.guide = Some(guide.clone());
        assert_no_alloc(|| {
            for _ in 0..10000 {
                assert_eq!(monitor.next(), [0.; 2]);
            }
            live.packet.store(480, Relaxed);
            for i in 0..132300 {
                if i % 441 == 0 {
                    live.received.store((i / 441 + 1) * 480, Relaxed);
                }
                let [left, right] = monitor.next();
                assert_eq!(left, right);
                match i {
                    66150 => assert!((0.35..0.36).contains(&left)),
                    88200 | 110250 => assert!((0.70..0.71).contains(&left)),
                    _ => assert!(left.abs() < 0.0001),
                }
            }
            // The next output callback is late: rejoin the input grid
            // rather than replaying the third downbeat after the range.
            live.received.store(168480, Relaxed);
            assert_eq!(monitor.next(), [0.; 2]);
            drop(monitor);
        });
        assert_eq!(backing.doc.loop_range(), Some((Ticks(0), Ticks(480))));
        assert!(backing.doc.loop_enabled());
    }
}
