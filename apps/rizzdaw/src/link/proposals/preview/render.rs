//! In-memory, linear, native comparison. Pin the exact resident allocations
//! for both passes; never resolve a filename or consult the plugin registry.
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use rizz_core::{ConstantTempoMap, DeviceKind, Document, MediaId, Ticks, TimeMap, edit};
use rizz_engine::{MediaCacheProvider, analysis};
use rizz_media::{DecodedBuffer, MediaCache};
use rizzdaw_cli::{audition, clip_gain::ClipGain};

use crate::{
    Session,
    capture::comparison::{self, Pair},
};

type Frames = Vec<[f32; 2]>;
type Cancel<'a> = dyn FnMut() -> bool + 'a;
const STOPPED: &str = "Cancelled or timed out";
const LIMIT: &str = "Project exceeds native preview limits";

fn silent(s: &Session) -> bool {
    s.audio.null || !matches!(s.audio.io.state(), rizz_audio_io::IoState::Running { .. })
}

pub(super) struct Mix {
    pub span: Range<Ticks>,
    raw: Monitor,
    pub matched: Option<Monitor>,
}

pub(super) struct Monitor {
    audio: Pair,
    pub trims: [f64; 2],
}

impl Monitor {
    pub fn pair(&self) -> Pair {
        Pair {
            rate: self.audio.rate,
            a: self.audio.a.clone(),
            b: self.audio.b.clone(),
        }
    }
}

impl Mix {
    pub fn monitor(&self, matched: bool) -> &Monitor {
        if matched {
            self.matched.as_ref().unwrap_or(&self.raw)
        } else {
            &self.raw
        }
    }

    fn prepare(
        span: Range<Ticks>,
        audio: Pair,
        cancel: &mut Cancel<'_>,
    ) -> Result<Self, &'static str> {
        let mut measure = |frames: &Frames| {
            let samples = frames.iter().flatten().copied().enumerate().map(|(i, x)| {
                if i.is_multiple_of(8192) && cancel() {
                    Err(STOPPED)
                } else {
                    Ok(x)
                }
            });
            analysis::analyze(audio.rate, 2, None, samples)
                .map_err(|_| "Measurement stopped or invalid audio")
        };
        let a = measure(&audio.a)?;
        let b = measure(&audio.b)?;
        // Apply a common sample-peak pad after device-rate conversion, even
        // when comparing at the original relative levels. Never boost.
        let mut prepare = |mut trims: [f64; 2]| -> Result<Monitor, &'static str> {
            let mut pad = 0.0_f64;
            for (level, trim) in [&a, &b].into_iter().zip(trims) {
                if let Some(peak) = level.sample_peak_dbfs {
                    pad = pad.max(peak + trim + 1.);
                }
            }
            trims = trims.map(|t| t - pad);
            let mut scale = |frames: &Frames, db: f64| -> Result<Frames, &'static str> {
                let gain = 10_f64.powf(db / 20.);
                let mut out = Vec::with_capacity(frames.len());
                for chunk in frames.chunks(4096) {
                    if cancel() {
                        return Err(STOPPED);
                    }
                    out.extend(
                        chunk
                            .iter()
                            .map(|s| s.map(|v| (f64::from(v) * gain) as f32)),
                    );
                }
                Ok(out)
            };
            Ok(Monitor {
                audio: Pair {
                    rate: audio.rate,
                    a: scale(&audio.a, trims[0])?,
                    b: scale(&audio.b, trims[1])?,
                },
                trims,
            })
        };
        let raw = prepare([0., 0.])?;
        let matched = if let (Some(x), Some(y)) = (a.integrated_lufs, b.integrated_lufs) {
            let target = x.min(y);
            Some(prepare([target - x, target - y])?)
        } else {
            None
        };
        Ok(Self { span, raw, matched })
    }
}

#[derive(Clone)]
pub(super) struct Snapshot {
    doc: Arc<Document>,
    rate: u32,
    pub null: bool,
    pins: BTreeMap<MediaId, Arc<DecodedBuffer>>,
}

impl Snapshot {
    pub fn capture(s: &Session) -> Result<Self, &'static str> {
        let doc = s.document();
        let rate = s.audio.rate();
        if !(8000..=96000).contains(&rate) || doc.tracks().len() > 64 || doc.media().len() > 256 {
            return Err(LIMIT);
        }
        let mut pins = BTreeMap::new();
        for (index, clip) in doc.tracks().iter().flat_map(|t| t.clips()).enumerate() {
            if index >= 1024 {
                return Err(LIMIT);
            }
            let id = clip.media();
            if let std::collections::btree_map::Entry::Vacant(entry) = pins.entry(id) {
                entry.insert(
                    s.audio
                        .cache
                        .get(id, rate)
                        .ok_or("Media not resident at engine rate")?,
                );
            }
        }
        Ok(Self {
            doc: doc.clone(),
            rate,
            null: silent(s),
            pins,
        })
    }

    pub fn current(&self, s: &Session) -> bool {
        Arc::ptr_eq(&self.doc, s.document())
            && self.rate == s.audio.rate()
            && self.null == silent(s)
            && self.pins.iter().all(|(&id, pin)| {
                s.audio
                    .cache
                    .get(id, self.rate)
                    .is_some_and(|b| Arc::ptr_eq(pin, &b))
            })
    }

    pub fn render(self, change: ClipGain, cancel: &mut Cancel<'_>) -> Result<Mix, &'static str> {
        if cancel() {
            return Err(STOPPED);
        }
        if crate::plugins::slots(&self.doc)
            .any(|slot| !matches!(slot.kind(), DeviceKind::Builtin(_)))
        {
            return Err("External plugins, including disabled slots, cannot be previewed");
        }
        let track = self.doc.track(change.track()).ok_or("Missing track")?;
        let clip = track.clip(change.clip()).ok_or("Missing clip")?;
        if clip.gain_db() != change.before() {
            return Err("Gain changed");
        }
        // At most the first bar (12 s at minimum tempo). Bound pre-roll for
        // both passes together, with no seeking into uninitialized DSP.
        let start = clip.start();
        let end = Ticks(
            start
                .get()
                .checked_add(clip.length().min(Ticks::BAR).get())
                .ok_or(LIMIT)?,
        );
        let span = start..end;
        let map = ConstantTempoMap::new(self.doc.tempo(), self.rate).map_err(|_| LIMIT)?;
        let from = map.ticks_to_samples(start).get();
        let to = map.ticks_to_samples(end).get();
        if from < 0
            || to <= from
            || to > 16_000_000
            || to > i64::from(self.rate) * 300
            || to - from > i64::from(self.rate) * 12
        {
            return Err("Range too late or too long for two preview passes");
        }
        let cache = MediaCache::new();
        for (id, buf) in self.pins {
            cache.insert(id, buf);
        }
        let media = MediaCacheProvider::from(cache);
        let before = Arc::new((*self.doc).clone().with_sample_rate_hint(self.rate));
        let after = edit::apply(&before, &change.command().ok_or("Unchanged gain")?)
            .map_err(|_| "Invalid gain edit")?;
        let a = audition::render(&before, &media, span.clone(), cancel)?;
        if cancel() {
            return Err(STOPPED);
        }
        let b = audition::render(&after, &media, span.clone(), cancel)?;
        if a.len() != (to - from) as usize || a.len() != b.len() {
            return Err("Incomplete mix");
        }
        if cancel() {
            return Err(STOPPED);
        }
        let rate = if self.null {
            self.rate
        } else {
            comparison::output_rate().map_err(|_| "No preview output")?
        };
        if !(8000..=96000).contains(&rate) {
            return Err("Unsupported preview output rate");
        }
        let a = convert(a, self.rate, rate, cancel)?;
        let b = convert(b, self.rate, rate, cancel)?;
        Mix::prepare(span, Pair { rate, a, b }, cancel)
    }
}

fn convert(
    data: Frames,
    from: u32,
    to: u32,
    cancel: &mut Cancel<'_>,
) -> Result<Frames, &'static str> {
    if from == to {
        return Ok(data);
    }
    let (left, right) = data.into_iter().map(|[l, r]| (l, r)).unzip();
    let result =
        rizz_media::resample_planar_with_progress(&[left, right], from, to, &mut |_| !cancel())
            .map_err(|_| "Rate conversion stopped")?;
    Ok(result[0]
        .iter()
        .zip(&result[1])
        .map(|(&l, &r)| [l, r])
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::proposals::{plan, tests::fixture};
    use rizz_core::{DeviceId, DeviceSlot, PluginInstanceId};

    #[test]
    fn disabled_external_master_refused_and_no_partial_mix_on_cache_miss() {
        let (_dir, app, payload) = fixture();
        let s = &app.session;
        let edit = plan(s, payload).unwrap();
        let mut source = Snapshot::capture(s).unwrap();
        let slot = DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Clap {
                instance: PluginInstanceId::new(),
                plugin_id: "test".into(),
                plugin_name: "fixture".into(),
                state: None,
            },
        )
        .with_enabled(false);
        let bus = (**source.doc.master())
            .clone()
            .with_devices(vec![Arc::new(slot)]);
        source.doc = Arc::new((*source.doc).clone().with_master(Arc::new(bus)));
        let err = source.render(edit, &mut || false).err().unwrap();
        assert!(err.contains("External plugins"));
        s.audio
            .cache
            .evict(s.document().tracks()[0].clips()[0].media());
        assert!(Snapshot::capture(s).is_err());
    }

    #[test]
    fn match_down_or_preserve_relative_levels_and_keep_silence_unmatched() {
        let a: Frames = (0..48000)
            .map(|i| [(i as f32 * std::f32::consts::TAU / 48.).sin() * 0.5; 2])
            .collect();
        let b = a.iter().map(|s| s.map(|x| x * 0.5)).collect();
        let mix = Mix::prepare(
            Ticks(0)..Ticks(1920),
            Pair { rate: 48000, a, b },
            &mut || false,
        )
        .unwrap();
        let matched = mix.monitor(true);
        assert!((matched.trims[0] + 6.0206).abs() < 0.001);
        assert_eq!(matched.trims[1], 0.);
        assert!((matched.audio.a[12][0] - 0.25).abs() < 1e-6);
        assert_eq!(mix.raw.trims, [0., 0.]);
        assert!((mix.raw.audio.a[12][0] - 0.5).abs() < 1e-6);
        let hot = Pair {
            rate: 48000,
            a: vec![[2.; 2]; 100],
            b: vec![[0.; 2]; 100],
        };
        let short = Mix::prepare(Ticks(0)..Ticks(4), hot, &mut || false).unwrap();
        assert!(short.matched.is_none());
        assert!((short.raw.trims[0] + 7.0206).abs() < 0.001);
        assert_eq!(short.raw.trims[0], short.raw.trims[1]);
    }
}
