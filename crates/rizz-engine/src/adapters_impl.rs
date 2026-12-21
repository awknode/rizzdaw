//! Concrete Wave-2 adapters from the engine traits to `rizz-dsp` and
//! `rizz-media` (T-24 glue; SPEC §2.2, R-ENG-01, R-ENG-06).
//!
//! These types are intentionally small: the ownership and threading rules stay
//! in `rizz-media`/`rizz-dsp`, while the engine continues to depend only on
//! [`crate::adapters`]. Applications wire these implementations together;
//! tests can still use local doubles.

use std::sync::Arc;

use rizz_core::{BuiltinKind, DeviceKind, DeviceSlot, MediaRef};
use rizz_media::{DecodedBuffer, MediaCache};

use crate::adapters::{MediaBuffer, MediaProvider, ProcessorFactory};

/// Built-in processor factory backed by [`rizz_dsp::create_builtin`].
///
/// Returns the wet processor. Only the engine applies [`DeviceSlot::enabled`]
/// and fixed-latency bypass (R-DSP-04), including on carried instances.
/// Parameter values are not baked in here: the compiler installs the slot's
/// persisted values in the device's fast [`rizz_core::processor::ParamBlock`].
#[derive(Debug, Clone, Copy, Default)]
pub struct DspProcessorFactory;

impl DspProcessorFactory {
    /// Creates the factory.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl ProcessorFactory for DspProcessorFactory {
    fn create_crush(
        &self,
        slot: &DeviceSlot,
        owner: Option<rizz_core::TrackId>,
    ) -> Result<Box<dyn rizz_core::processor::Processor>, String> {
        if !matches!(slot.kind(), DeviceKind::Builtin(BuiltinKind::Crush)) {
            return Err("Crush factory requires a Crush slot".into());
        }
        // Stable byte order and fixed FNV-1a constants, independent of track
        // order, project reloads and randomized process hash keys. Reserve 0
        // for the master and the ordinary ownerless DSP factory.
        let seed = owner.map_or(0, |id| {
            id.as_uuid()
                .as_bytes()
                .iter()
                .fold(0xcbf29ce484222325_u64, |h, &byte| {
                    (h ^ u64::from(byte)).wrapping_mul(0x100000001b3)
                })
                .max(1)
        });
        Ok(rizz_dsp::crush::create_with_seed(seed))
    }

    fn create_clocked(&self, kind: BuiltinKind) -> Option<rizz_dsp::clocked::Effect> {
        rizz_dsp::clocked::Effect::new(kind)
    }

    fn create(
        &self,
        kind: BuiltinKind,
        slot: &DeviceSlot,
    ) -> Result<Box<dyn rizz_core::processor::Processor>, String> {
        match slot.kind() {
            DeviceKind::Builtin(actual) if *actual == kind => {}
            _ => {
                return Err(format!(
                    "factory was asked for {} but slot {} contains {:?}",
                    kind.type_str(),
                    slot.id(),
                    slot.kind()
                ));
            }
        }
        rizz_dsp::create_builtin(kind).map_err(str::to_owned)
    }
}

impl MediaBuffer for DecodedBuffer {
    fn channel_count(&self) -> usize {
        self.num_channels()
    }

    fn frames(&self) -> usize {
        self.frames()
    }

    fn channel(&self, index: usize) -> &[f32] {
        self.channel(index)
    }
}

/// Media provider backed by [`MediaCache`].
///
/// This adapter deliberately uses [`MediaCache::get`], not the blocking
/// `get_or_load`: plan compilation must never decode audio synchronously.
/// A cache miss therefore means "not ready yet" and the compiler emits the
/// usual silent-clip warning (R-MEDIA-01). Callers such as the CLI populate
/// the cache first when a blocking import is explicitly desired.
#[derive(Debug, Clone)]
pub struct MediaCacheProvider {
    cache: Arc<MediaCache>,
}

impl MediaCacheProvider {
    /// Wraps a shared cache.
    #[must_use]
    pub fn new(cache: Arc<MediaCache>) -> Self {
        Self { cache }
    }

    /// The wrapped cache.
    #[must_use]
    pub fn cache(&self) -> &MediaCache {
        &self.cache
    }
}

impl From<MediaCache> for MediaCacheProvider {
    fn from(cache: MediaCache) -> Self {
        Self::new(Arc::new(cache))
    }
}

impl From<Arc<MediaCache>> for MediaCacheProvider {
    fn from(cache: Arc<MediaCache>) -> Self {
        Self::new(cache)
    }
}

impl MediaProvider for MediaCacheProvider {
    fn decoded(&self, media: &MediaRef, sample_rate: u32) -> Option<Arc<dyn MediaBuffer>> {
        let buffer = self.cache.get(media.id(), sample_rate)?;
        let buffer: Arc<dyn MediaBuffer> = buffer;
        Some(buffer)
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use rizz_core::document::{Blake3Hex, MediaRef, ProjectMeta, Rgb};
    use rizz_core::processor::ParamBlock;
    use rizz_core::{BuiltinKind, DeviceKind};
    use rizz_core::{
        Clip, ClipId, DeviceId, DeviceSlot, Document, ParamValues, ProjectId, Ticks, Track, TrackId,
    };

    use crate::{EngineConfig, NoPlugins, OfflineRenderer, compile};

    use super::*;

    fn hash_file(path: &Path) -> Blake3Hex {
        rizz_media::to_hex(&rizz_media::hash_file(path).unwrap())
    }

    /// Writes a standards-compliant little-endian PCM16 WAV fixture. Keeping
    /// this tiny writer local avoids adding a dev-dependency solely for test
    /// audio; the file is still decoded by the real `rizz-media` pipeline.
    fn write_pcm16_wav(path: &Path, channels: &[Vec<f32>], sample_rate: u32) {
        assert!(!channels.is_empty());
        let frames = channels[0].len();
        assert!(channels.iter().all(|c| c.len() == frames));
        let nch = channels.len() as u16;
        let block_align = nch * 2;
        let data_len = (frames * usize::from(block_align)) as u32;
        let mut out = Vec::with_capacity(data_len as usize + 44);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&nch.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for frame in 0..frames {
            for channel in channels {
                let full = f64::from(i16::MAX);
                let q = (f64::from(channel[frame]).clamp(-1.0, 1.0) * full).round() as i16;
                out.extend_from_slice(&q.to_le_bytes());
            }
        }
        std::fs::write(path, out).unwrap();
    }

    fn fixture_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rizz-engine-adapters-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn loud_sine_with_impulse(rate: u32, frames: usize) -> Vec<f32> {
        let mut data: Vec<f32> = (0..frames)
            .map(|n| {
                (0.8_f64
                    * (2.0_f64 * std::f64::consts::PI * 5000.0 * n as f64 / f64::from(rate)).sin())
                    as f32
            })
            .collect();
        data[0] = 1.0;
        data
    }

    fn test_document(media: MediaRef, media_id: rizz_core::MediaId) -> Document {
        let clip = Clip::new(ClipId::new(), media_id, Ticks::ZERO, Ticks(1920)).unwrap();
        let filter = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Filter))
            .with_params(
                ParamValues::new()
                    .with("mode", 0.0)
                    .with("freq_hz", 4_000.0)
                    .with("q", 0.9),
            );
        let compressor = DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Builtin(BuiltinKind::Compressor),
        )
        .with_params(
            ParamValues::new()
                .with("threshold_db", -24.0)
                .with("ratio", 6.0)
                .with("attack_ms", 2.0)
                .with("release_ms", 80.0),
        );
        let track = Track::new(TrackId::new(), "adapters", Rgb::new(0x22, 0x66, 0xAA))
            .with_clip(Arc::new(clip))
            .with_devices(vec![Arc::new(filter), Arc::new(compressor)]);
        Document::new(ProjectMeta::new(
            ProjectId::new(),
            "adapter fixture",
            "2026-01-01T00:00:00Z",
            env!("CARGO_PKG_VERSION"),
        ))
        .with_media(Arc::new(media))
        .with_track(Arc::new(track))
    }

    fn compile_and_render(
        doc: &Document,
        cache: &Arc<MediaCache>,
        rate: u32,
        block: usize,
        frames: usize,
    ) -> (Vec<f32>, Vec<f32>) {
        let provider = MediaCacheProvider::new(Arc::clone(cache));
        let plan = compile(
            doc,
            &provider,
            &DspProcessorFactory::new(),
            &NoPlugins,
            EngineConfig::new(rate, block),
        )
        .unwrap();
        assert!(
            plan.report().warnings.is_empty(),
            "unexpected compile warnings: {:?}",
            plan.report().warnings
        );
        let mut renderer = OfflineRenderer::new(Arc::new(plan), block).unwrap();
        renderer.render(frames)
    }

    #[test]
    fn factory_returns_wet_processor_and_rejects_mismatched_kind() {
        let slot = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Filter))
            .with_enabled(false)
            .with_params(ParamValues::new().with("freq_hz", 100.0));
        let factory = DspProcessorFactory::new();
        let mut proc = factory.create(BuiltinKind::Filter, &slot).unwrap();
        proc.set_sample_rate(48_000, 512);
        let params = ParamBlock::from_values(proc.params(), slot.params());
        let input = [1.0, 0.25, -0.5, 0.75];
        let (mut l, mut r) = (input, input);
        proc.process(&mut l, &mut r, input.len(), &params);
        assert_ne!(l, input, "bypass belongs to the engine, not the factory");
        assert_eq!(r, l);

        let other = DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Builtin(BuiltinKind::Compressor),
        );
        assert!(
            factory.create(BuiltinKind::Filter, &other).is_err(),
            "kind mismatches are adapter misuse and must not silently create the wrong device"
        );
    }

    #[test]
    fn media_provider_exposes_real_decoded_planar_audio_at_engine_rate() {
        let dir = fixture_dir("media");
        let wav = dir.join("tone.wav");
        let rate = 48_000;
        let frames = 4_800;
        let left = loud_sine_with_impulse(rate, frames);
        let right = vec![0.25; frames];
        write_pcm16_wav(&wav, &[left.clone(), right], rate);

        let cache = Arc::new(MediaCache::new());
        let id = rizz_core::MediaId::new();
        let decoded = cache.get_or_load(id, rate, &wav).unwrap();
        assert_eq!(decoded.sample_rate(), rate);
        assert_eq!(decoded.num_channels(), 2);
        assert_eq!(decoded.frames(), frames);
        assert_eq!(decoded.channel(0).len(), frames);
        assert_eq!(decoded.channel(1).len(), frames);
        assert_ne!(decoded.channel(0)[10], decoded.channel(1)[10]);

        let media = MediaRef::new(
            id,
            wav.to_string_lossy().into_owned(),
            hash_file(&wav),
            2,
            rate,
            frames as u64,
        )
        .unwrap();
        let provider = MediaCacheProvider::new(Arc::clone(&cache));
        let as_engine_buffer = provider.decoded(&media, rate).unwrap();
        assert_eq!(as_engine_buffer.channel_count(), 2);
        assert_eq!(as_engine_buffer.frames(), frames);
        assert_eq!(as_engine_buffer.channel(0), decoded.channel(0));

        let other = MediaRef::new(
            rizz_core::MediaId::new(),
            wav.to_string_lossy().into_owned(),
            hash_file(&wav),
            2,
            rate,
            frames as u64,
        )
        .unwrap();
        assert!(
            provider.decoded(&other, rate).is_none(),
            "a cache miss must be non-blocking and mean decoding-in-progress/unavailable"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn offline_render_with_real_media_and_dsp_is_block_independent_and_deterministic() {
        let dir = fixture_dir("render");
        let wav = dir.join("program.wav");
        let rate = 48_000;
        let frames = 48_000;
        let mono = loud_sine_with_impulse(rate, frames);
        write_pcm16_wav(&wav, &[mono], rate);

        let cache = Arc::new(MediaCache::new());
        let media_id = rizz_core::MediaId::new();
        cache.get_or_load(media_id, rate, &wav).unwrap();
        let media = MediaRef::new(
            media_id,
            wav.to_string_lossy().into_owned(),
            hash_file(&wav),
            1,
            rate,
            frames as u64,
        )
        .unwrap();
        let doc = test_document(media, media_id);
        let render_frames = 72_000;

        let reference = compile_and_render(&doc, &cache, rate, 512, render_frames);
        assert!(
            reference.0.iter().any(|x| x.abs() > 1e-4),
            "fixture must render non-silence through the real chain"
        );

        for block in [64, 4096] {
            let candidate = compile_and_render(&doc, &cache, rate, block, render_frames);
            for (channel, (a, b)) in reference
                .0
                .iter()
                .zip(&candidate.0)
                .chain(reference.1.iter().zip(&candidate.1))
                .enumerate()
            {
                assert!(
                    (a - b).abs() <= 1e-6,
                    "block-size mismatch at flattened sample {channel}: {a} vs {b}"
                );
            }
        }

        let again = compile_and_render(&doc, &cache, rate, 512, render_frames);
        let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        assert_eq!(
            bits(&reference.0),
            bits(&again.0),
            "left channel is not bit-identical"
        );
        assert_eq!(
            bits(&reference.1),
            bits(&again.1),
            "right channel is not bit-identical"
        );

        let _ = std::fs::remove_dir_all(dir);
    }
}
