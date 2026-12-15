//! Read only an explicitly named sibling of the input project. Never resolve
//! paths supplied by an existing MediaRef or use the recipe's directory.

mod sibling;

use std::path::Path;

use hound::{SampleFormat, WavReader, WavSpec};
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, Document, MediaId, MediaRef, Passthrough, Rgb, Samples, Ticks,
    TimeMap, Track, TrackId,
};
use serde_json::Value;

use super::{catalog, message, text, track_name};
use crate::agent::rack;

pub(in crate::agent) struct AudioInputs<'a> {
    project: &'a Path,
    remaining: u64,
}

impl<'a> AudioInputs<'a> {
    pub(in crate::agent) fn new(project: &'a Path) -> Self {
        Self {
            project,
            remaining: catalog::AUDIO_LIMIT,
        }
    }

    pub(in crate::agent) fn remaining(&self) -> u64 {
        self.remaining
    }

    pub(super) fn attach(&mut self, doc: &Document, a: &Value) -> Result<Document, String> {
        let name = track_name(doc, text(a, "name")?, None)?;
        let start = a["start_ticks"].as_i64().unwrap_or(0);
        let repeat = a["repeat"].as_i64().unwrap_or(1);
        let recipe =
            a.get("rack").map(rack::parse).transpose()?.map(|rack| {
                Passthrough::from_json(serde_json::json!({(rack::CLIP):rack}).to_string())
            });
        let file = text(a, "file")?;
        let (path, bytes) = sibling::read(self.project, file, self.remaining)?;
        self.remaining -= bytes.len() as u64;
        let (spec, frames) = inspect(&bytes)?;
        let media = MediaRef::new(
            MediaId::new(),
            path.to_str().ok_or("expected a UTF-8 project directory")?,
            rizz_media::to_hex(&blake3::hash(&bytes)),
            spec.channels,
            spec.sample_rate,
            u64::from(frames),
        )
        .map_err(message)?
        .with_path_relative(Some(file.into()));

        let map = ConstantTempoMap::new(doc.tempo(), spec.sample_rate).map_err(message)?;
        let length = map
            .samples_to_ticks(Samples(i64::from(frames)))
            .get()
            .max(1);
        // The byte, tempo and repeat limits bound this arithmetic well below i64::MAX.
        if start + repeat * length > catalog::LAST_TICK {
            return Err(format!("audio: end exceeds tick {}", catalog::LAST_TICK));
        }
        let mut track = Track::new(TrackId::new(), name, Rgb::new(230, 156, 89));
        for i in 0..repeat {
            let mut clip = Clip::new(
                ClipId::new(),
                media.id(),
                Ticks(start + i * length),
                Ticks(length),
            )
            .map_err(message)?
            .with_name(if repeat == 1 {
                name.to_owned()
            } else {
                format!("{name} {}", i + 1)
            });
            if let Some(data) = &recipe {
                clip = clip.with_passthrough(data.clone());
            }
            track = track.with_clip(clip.into());
        }
        Ok(doc
            .clone()
            .with_media(media.into())
            .with_track(track.into()))
    }
}

fn inspect(bytes: &[u8]) -> Result<(WavSpec, u32), String> {
    if hound::read_wave_header(&mut &bytes[..]).map_err(message)? != bytes.len() as u64 {
        return Err("WAV: inconsistent RIFF length".into());
    }
    let reader = WavReader::new(bytes).map_err(message)?;
    let spec = reader.spec();
    let frames = reader.duration();
    if frames == 0
        || !(1..=2).contains(&spec.channels)
        || !(8_000..=192_000).contains(&spec.sample_rate)
    {
        return Err("WAV: expected nonempty mono or stereo at 8000–192000 Hz".into());
    }
    // Hound validates whole frames but duration alone trusts the data chunk
    // length. Decode through its last sample without allocating PCM buffers.
    match spec.sample_format {
        SampleFormat::Int => reader
            .into_samples::<i32>()
            .try_for_each(|s| s.map(drop).map_err(message))?,
        SampleFormat::Float => {
            for sample in reader.into_samples::<f32>() {
                if !sample.map_err(message)?.is_finite() {
                    return Err("WAV: non-finite sample".into());
                }
            }
        }
    }
    Ok((spec, frames))
}
