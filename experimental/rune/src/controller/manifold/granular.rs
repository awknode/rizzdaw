//! Granular source v1. Only the host resolves media, on explicit worker requests.
//! Regions are in native sample frames. Never persist a path or a decoded buffer.
use anyhow::{Context, Result, ensure};
use rizz_core::{Document, MediaId, MediaRef, document::Blake3Hex};
use rizz_media::{ImportOptions, import::VerifiedSnapshot};
use rizz_persist::paths::{MediaLocation, resolve_verified_media};
use serde::{Deserialize, Serialize};
use std::{ops::Range, path::Path};

const MAX_SOURCE_FRAMES: u64 = 12_000_000;
const MAX_REGION_FRAMES: u64 = 1_440_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GrainSource {
    schema: u32,
    media: MediaId,
    digest: Blake3Hex,
    rate: u32,
    channels: u16,
    source_frames: u64,
    first: u64,
    end: u64,
}

impl GrainSource {
    pub fn new(media: &MediaRef, region: Range<u64>) -> Result<Self> {
        let request = Self {
            schema: 1,
            media: media.id(),
            digest: media.content_hash().clone(),
            rate: media.native_rate(),
            channels: media.channels(),
            source_frames: media.length_frames(),
            first: region.start,
            end: region.end,
        };
        request.validate(media)?;
        Ok(request)
    }

    fn validate(&self, media: &MediaRef) -> Result<()> {
        ensure!(
            self.schema == 1
                && self.media == media.id()
                && media.content_hash() == &self.digest
                && media.native_rate() == self.rate
                && media.channels() == self.channels
                && media.length_frames() == self.source_frames,
            "Granular source changed · relink original media"
        );
        ensure!(
            (1..=2).contains(&self.channels)
                && (8000..=192000).contains(&self.rate)
                && self.source_frames <= MAX_SOURCE_FRAMES,
            "Unsupported granular source format or length"
        );
        ensure!(
            self.end <= self.source_frames
                && (2..=MAX_REGION_FRAMES).contains(&self.end.saturating_sub(self.first)),
            "Select a valid granular region of 2–1440000 frames"
        );
        Ok(())
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }
    pub fn region(&self) -> Range<u64> {
        self.first..self.end
    }
    pub fn media_id(&self) -> MediaId {
        self.media
    }

    /// Produce stereo LR for the adapter from a verified project snapshot.
    /// The caller admits a total budget for encoded bytes, native decode and crop.
    /// No clip edits, plug-ins, script evaluation or media-table mutation here.
    pub fn read_stereo(&self, doc: &Document, project: &Path, budget: u64) -> Result<Vec<f32>> {
        let media = doc
            .media()
            .get(&self.media)
            .context("Missing granular source")?;
        self.validate(media)?;
        let frames = self.end - self.first;
        let pcm_bytes = self.source_frames * u64::from(self.channels) * 4 + frames * 8;
        let encoded = budget
            .checked_sub(pcm_bytes)
            .context("Granular PCM exceeds the worker budget")?;
        let path = match resolve_verified_media(media, Some(project))? {
            MediaLocation::Relative(path) | MediaLocation::Absolute(path) => path,
            MediaLocation::Missing => anyhow::bail!("Locate missing granular source"),
        };
        let source = VerifiedSnapshot::capture(&path, media, encoded)?
            .import(ImportOptions::default())?
            .native;
        let left = source.channel(0);
        let right = source.channel(usize::from(self.channels - 1));
        let mut stereo = Vec::new();
        stereo.try_reserve_exact(frames as usize * 2)?;
        for i in self.first as usize..self.end as usize {
            ensure!(
                left[i].is_finite() && right[i].is_finite(),
                "Non-finite granular source"
            );
            stereo.extend_from_slice(&[left[i], right[i]]);
        }
        Ok(stereo)
    }
}
