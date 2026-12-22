//! Riser staging. The plan contains complete note and rack schedules; only
//! apply materializes their source audio inside the Forge rollback directory.
use super::{Arc, Document, Track, Value, automate, catalog, message, text, track_name};
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, MediaId, MediaRef, Passthrough, Rgb, Ticks, TimeMap, TrackId,
};
use rizz_engine::rack::Rack;
use serde_json::json;
use std::{fs::File, path::Path};

pub(super) const RATE: u32 = 48000;
const BAR: i64 = 3840;

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Rise,
    Section,
    LiveMidi(u32),
}

pub(in crate::agent) struct Asset {
    owner: TrackId,
    clip: Arc<Clip>,
    rack: Option<Box<Rack>>,
    // Section drums can share one dry WAV. A7 builds instead round both
    // absolute edges and have a unique source for each four-bar placement.
    source: Source,
}

impl Asset {
    /// Only silent, newly staged MIDI backings may follow an explicit move.
    /// Their frame count depends on rounding both absolute project edges.
    pub(in crate::agent) fn relocate_live(
        &mut self,
        owner: TrackId,
        id: ClipId,
        start: Ticks,
    ) -> Result<bool, String> {
        if self.owner != owner || self.clip.id() != id {
            return Ok(false);
        }
        if !matches!(self.source, Source::LiveMidi(_)) {
            return Err("clip: cannot move a staged audio print".into());
        }
        self.clip = Arc::new((*self.clip).clone().with_start(start).map_err(message)?);
        Ok(true)
    }

    pub(super) fn live(owner: TrackId, clip: Arc<Clip>, rate: u32) -> Self {
        Self {
            owner,
            clip,
            rack: None,
            source: Source::LiveMidi(rate),
        }
    }

    pub(in crate::agent) fn section(owner: TrackId, clip: Arc<Clip>) -> Result<Self, String> {
        let fields: Value = serde_json::from_str(
            clip.passthrough()
                .as_json()
                .ok_or("Missing section source")?,
        )
        .map_err(message)?;
        let rack = fields
            .get(crate::agent::rack::CLIP)
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(message)?;
        if rack.is_none() && fields["org.rizzdaw.pattern"]["instrument"] != "synth" {
            return Err("Expected synthesized section audio".into());
        }
        Ok(Self {
            owner,
            clip,
            rack,
            source: Source::Section,
        })
    }

    fn channels(&self) -> u16 {
        if self.source == Source::Section && self.rack.is_none() {
            1
        } else {
            2
        }
    }

    fn rate(&self) -> u32 {
        match self.source {
            Source::LiveMidi(rate) => rate,
            _ => RATE,
        }
    }

    fn frames(&self, doc: &Document) -> Result<u64, String> {
        if !(8000..=192000).contains(&self.rate()) {
            return Err("copy_from: unsupported backing sample rate".into());
        }
        let map = ConstantTempoMap::new(doc.tempo(), self.rate()).map_err(message)?;
        if self.source == Source::Section {
            return Ok(map.ticks_to_samples(self.clip.length()).get() as u64);
        }
        // Round both project edges, not each four-bar chunk in isolation.
        let at = |t| map.ticks_to_samples(t).get();
        let span = (at(self.clip.end()) - at(self.clip.start())) as u64;
        // Silent MIDI backings also need the full prefix before a source trim.
        Ok(span + self.clip.source_offset().get() as u64)
    }

    pub(in crate::agent) fn cost(&self, doc: &Document) -> Result<u64, String> {
        // A7's curves use absolute time. Section sources instead print
        // from local zero and may move, including the first shared drum.
        let clip = doc
            .track(self.owner)
            .and_then(|t| t.clips().iter().find(|c| c.id() == self.clip.id()))
            .ok_or("Missing staged source")?;
        if clip.media() != self.clip.media()
            || (self.source != Source::Section && clip.start() != self.clip.start())
            || clip.length() != self.clip.length()
            || clip.source_offset() != self.clip.source_offset()
            || (self.rack.is_some() && clip.passthrough() != self.clip.passthrough())
        {
            return Err("Staged source changed length, offset, timing or content".into());
        }
        if self.source == Source::Section {
            let track = doc.track(self.owner).ok_or("Missing section track")?;
            if track.clips().iter().any(|c| {
                c.media() == self.clip.media()
                    && (c.length() != self.clip.length()
                        || c.source_offset().get() != 0
                        || (self.rack.is_some() && c.passthrough() != self.clip.passthrough()))
            }) {
                return Err(
                    "Cannot trim or replace a shared section source before publication".into(),
                );
            }
        }
        self.frames(doc)?
            .checked_mul(4 * u64::from(self.channels()))
            .and_then(|bytes| bytes.checked_add(4096))
            .ok_or_else(|| "Generated audio exceeds the recipe budget".into())
    }

    fn name(&self) -> String {
        let prefix = match self.source {
            Source::Section => "part",
            Source::Rise => "rise",
            Source::LiveMidi(_) => "midi",
        };
        format!("{prefix}-{}.wav", self.clip.media())
    }

    pub(in crate::agent) fn stage(&self, doc: Document) -> Result<Document, String> {
        let media = MediaRef::new(
            self.clip.media(),
            self.name(),
            rizz_media::to_hex(&blake3::hash(&[])),
            self.channels(),
            self.rate(),
            self.frames(&doc)?,
        )
        .map_err(message)?;
        Ok(doc.with_media(Arc::new(media)))
    }

    pub(in crate::agent) fn publish(
        &self,
        doc: &Document,
        dir: &Path,
        relative: &str,
    ) -> Result<Document, String> {
        let frames = self.frames(doc)? as usize;
        let path = dir.join(self.name());
        let mut file = File::create_new(&path).map_err(message)?;
        if let Source::LiveMidi(rate) = self.source {
            // The direct slot owns playback. Do not bake the pattern's synth
            // fallback (or a snapshot of the Forge sound) into the WAV.
            let mut wav = crate::wav::Wav::new(&mut file, rate, false).map_err(message)?;
            let silence = [0.; 1024];
            for start in (0..frames).step_by(silence.len()) {
                let block = &silence[..(frames - start).min(silence.len())];
                wav.write(block, block).map_err(message)?;
            }
            wav.finish().map_err(message)?;
            file.sync_all().map_err(message)?;
            drop(file);
        } else if let Some(rack) = &self.rack {
            let pcm = rack.render(doc.tempo().get(), RATE, None)?;
            let steps = if rack.version == 2 { rack.length } else { 16 };
            let expected =
                (15. * f64::from(RATE) / doc.tempo().get() * f64::from(steps)).round() as usize;
            if pcm.len() != expected
                || (self.source == Source::Section && frames > expected)
                || (self.source != Source::Section && pcm.len().abs_diff(frames) > 1)
            {
                return Err("Unexpected rack duration".into());
            }
            let mut wav = crate::wav::Wav::new(&mut file, RATE, false).map_err(message)?;
            let (mut l, mut r) = ([0.; 1024], [0.; 1024]);
            for start in (0..frames).step_by(l.len()) {
                let n = (frames - start).min(l.len());
                for i in 0..n {
                    [l[i], r[i]] = pcm.get(start + i).copied().unwrap_or_default();
                }
                wav.write(&l[..n], &r[..n]).map_err(message)?;
            }
            wav.finish().map_err(message)?;
            file.sync_all().map_err(message)?;
            drop(file);
        } else {
            let clip = doc
                .track(self.owner)
                .and_then(|t| t.clips().iter().find(|c| c.id() == self.clip.id()))
                .ok_or("Missing staged synth score")?;
            let dry = (**clip)
                .clone()
                .with_start(Ticks::ZERO)
                .map_err(message)?
                .with_gain_db(rizz_core::Db::UNITY)
                .map_err(message)?;
            let track = Track::new(self.owner, "Rise", Rgb::new(90, 170, 220))
                .with_pan(-1.)
                .map_err(message)?
                .with_clip(Arc::new(dry));
            let solo = Document::new(doc.meta().clone())
                .with_tempo(doc.tempo())
                .with_sample_rate_hint(RATE)
                .with_track(Arc::new(track));
            let solo = self.stage(solo)?;
            if self.source == Source::Section {
                crate::new_song::mono_backing(&solo, frames, file).map_err(message)?;
            } else {
                crate::new_song::backing(&solo, frames, file).map_err(message)?;
            }
        }
        let hash = rizz_media::to_hex(&rizz_media::hash_file(&path).map_err(message)?);
        let media = MediaRef::new(
            self.clip.media(),
            path.to_str().ok_or("Expected a UTF-8 path")?,
            hash,
            self.channels(),
            self.rate(),
            frames as u64,
        )
        .map_err(message)?
        .with_path_relative(Some(format!("{relative}/{}", self.name())));
        Ok(doc.clone().with_media(Arc::new(media)))
    }
}

pub(in crate::agent) struct Rise {
    pub doc: Document,
    pub patch: Value,
    pub assets: Vec<Asset>,
}

pub(in crate::agent) fn prepare(doc: &Document, a: &Value) -> Result<Rise, String> {
    let first = a["at_bar"]
        .as_i64()
        .filter(|n| (1..=catalog::LAST_TICK / BAR).contains(n))
        .ok_or("at_bar: expected a positive project bar")?;
    let bars = a["bars"]
        .as_i64()
        .filter(|n| (1..=64).contains(n))
        .ok_or("bars: expected 1–64 whole bars")?;
    if a["snare_roll"] == true && !matches!(bars, 4 | 8) {
        return Err("snare_roll: expected 4 or 8 bars".into());
    }
    let start = (first - 1) * BAR;
    let end = start + bars * BAR;
    if end > catalog::LAST_TICK {
        return Err("bars: end exceeds project timeline".into());
    }
    let style = text(a, "style")?;
    let pitch = style != "noise";
    let name = format!("FX Rise {first}");
    track_name(doc, &name, None)?;
    let owner = TrackId::new();
    let count = if pitch { bars * 4 } else { 1 };
    let step = (end - start) / count;
    let notes: Vec<_> = (0..count)
        .map(|i| {
            let key = if pitch { 36 + 36 * i / (count - 1) } else { 48 };
            json!({"start":i*step,"duration":step,"key":key,"velocity":100})
        })
        .collect();
    let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"bars":bars,"step":240,"root":0,"scale":"Chromatic","tone":"Silk","notes":notes}}});
    let clip = Clip::new(
        ClipId::new(),
        MediaId::new(),
        Ticks(start),
        Ticks(end - start),
    )
    .map_err(message)?
    .with_name(&name)
    .with_passthrough(Passthrough::from_json(pattern.to_string()));
    let source = Asset {
        source: Source::Rise,
        owner,
        clip: Arc::new(clip),
        rack: None,
    };
    let mut track =
        Track::new(owner, &name, Rgb::new(102, 154, 240)).with_clip(source.clip.clone());
    for (key, min, max) in [
        ("filter1.cutoff", 160., 14000.),
        ("osc1.level", 0.01, 0.42),
        ("osc1.pos", 0.1, 0.95),
    ] {
        let lane = json!({"generator":{"shape":"ramp_up","period":"span","from_tick":start,"to_tick":end-1,"min":min,"max":max}});
        track = automate::forge(&track, &lane, key)?;
    }
    let patch = json!({"op":"forge","track":owner,"set":{
        "mode":"mono","glide.trigger":"always","glide.time":0.12,
        "osc1.table":if pitch {"Basic"} else {"White Rapids"},"osc1.level":0.01,
        "osc2.table":"Steam Tunnel","osc2.level":if style=="both" {0.1} else {0.},
        "filter1.mode":"low","filter1.resonance":0.15}});
    let mut next = source.stage(doc.clone().with_track(Arc::new(track)))?;
    let mut assets = vec![source];
    if a["snare_roll"] == true {
        let name = format!("Snare Build {first}");
        track_name(&next, &name, None)?;
        let owner = TrackId::new();
        let mut drums = Track::new(owner, &name, Rgb::new(241, 161, 74));
        let mut rack = Rack::preset("empty")?;
        let rolls = crate::rack::apply_build(&mut rack, bars as u8)?;
        for (i, rack) in rolls.into_iter().enumerate() {
            let recipe = json!({(crate::agent::rack::CLIP):rack});
            let clip = Clip::new(
                ClipId::new(),
                MediaId::new(),
                Ticks(start + i as i64 * 4 * BAR),
                Ticks(4 * BAR),
            )
            .map_err(message)?
            .with_name(&name)
            .with_passthrough(Passthrough::from_json(recipe.to_string()));
            let asset = Asset {
                source: Source::Rise,
                owner,
                clip: Arc::new(clip),
                rack: Some(Box::new(rack)),
            };
            drums = drums.with_clip(asset.clip.clone());
            next = asset.stage(next)?;
            assets.push(asset);
        }
        next = next.with_track(Arc::new(drums));
    }
    Ok(Rise {
        doc: next,
        patch,
        assets,
    })
}
