//! Racks play PCM, unlike MIDI. Reprint only when the complete old source
//! can be reproduced exactly. A recipe alone is not proof of its backing.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use rizz_core::edit::{EditCommand, apply};
use rizz_core::{Clip, Document, MediaId, Samples};
use rizz_engine::rack::Rack;

use super::{BAR, DocumentController, KEY, prints, project, rebind, unlocked, validate_printable};

fn whole_rack(clip: &Clip) -> Option<Rack> {
    if clip.source_offset() != Samples(0) {
        return None;
    }
    let mut fields = unlocked(clip.passthrough()).ok()?;
    // Unknown companion data may represent a link, another source or an
    // audio operation. Leave these and all partial placements fixed.
    if fields.as_object()?.len() != 1 {
        return None;
    }
    let rack: Rack = serde_json::from_value(fields.get_mut(KEY)?.take()).ok()?;
    validate_printable(&rack).ok()?;
    (clip.length().get() == i64::from(rack.bars()) * BAR).then_some(rack)
}

impl DocumentController {
    pub(in crate::controller) fn apply_drum_tempo(&mut self, bpm: f64) -> Result<()> {
        let command = EditCommand::SetTempo { bpm };
        let draft = apply(self.project(), &command)?;
        self.audio.ensure_ready()?;
        let mut fresh = Vec::new();
        let mut remaining = self.import_remaining;
        let result = self
            .retime_drums(Arc::unwrap_or_clone(draft), &mut remaining, &mut fresh)
            .and_then(|next| {
                self.audio.rebuild(&next)?;
                self.history.push(command.label(), Arc::new(next));
                self.import_remaining = remaining;
                Ok(())
            });
        if result.is_err() {
            for id in fresh {
                self.audio.cache.evict(id);
            }
        }
        result
    }

    fn retime_drums(
        &self,
        mut draft: Document,
        remaining: &mut u64,
        fresh: &mut Vec<MediaId>,
    ) -> Result<Document> {
        let doc = self.project();
        let mut tracks = doc.tracks().to_vec();
        let mut replaced = BTreeSet::new();
        // A repeated source gets one verification and one new print. Never
        // infer a clip's recipe from another user of the same media ID.
        let mut checked = BTreeMap::new();
        for (lane, track) in doc.tracks().iter().enumerate() {
            if crate::controller::forge::has_forge(track) {
                continue;
            }
            let mut clips = None;
            let mut lane_checked = false;
            for (index, clip) in track.clips().iter().enumerate() {
                let Some(raw) = clip.passthrough().as_json().filter(|s| s.contains(KEY)) else {
                    continue;
                };
                let Some(rack) = whole_rack(clip) else {
                    continue;
                };
                if self
                    .extensions
                    .clips
                    .get(&clip.id())
                    .is_some_and(|fields| fields.keys().any(|key| key != KEY))
                {
                    continue;
                }
                // One membership check scans the entire lane for locks on
                // the track and pair markers (including legacy metadata).
                if !lane_checked {
                    if self.copy_clip(clip.id()).is_err() {
                        break;
                    }
                    lane_checked = true;
                }
                let key = (clip.media(), raw);
                let id = if let Some(&id) = checked.get(&key) {
                    id
                } else {
                    let media =
                        self.retime_source(clip, &rack, draft.tempo().get(), remaining, fresh)?;
                    let id = media.as_ref().map(|m| m.id());
                    checked.insert(key, id);
                    if let Some(media) = media {
                        draft = draft.with_media(media);
                    }
                    id
                };
                if let Some(id) = id.filter(|&id| id != clip.media()) {
                    let edits = clips.get_or_insert_with(|| track.clips().to_vec());
                    edits[index] = Arc::new(rebind(clip, id)?);
                    replaced.insert(clip.media());
                }
            }
            if let Some(clips) = clips {
                tracks[lane] = Arc::new((**track).clone().with_clips(clips));
            }
        }
        if replaced.is_empty() {
            return Ok(draft);
        }
        for old in replaced {
            if prints::superseded(&doc.media()[&old], &tracks) {
                draft = draft.without_media(old);
            }
        }
        draft = draft.with_tracks(tracks);
        project::admission(&draft, self.render_rate(), self.source())?;
        Ok(draft)
    }

    fn retime_source(
        &self,
        clip: &Clip,
        rack: &Rack,
        bpm: f64,
        remaining: &mut u64,
        fresh: &mut Vec<MediaId>,
    ) -> Result<Option<Arc<rizz_core::MediaRef>>> {
        let doc = self.project();
        let Some(media) = doc.media().get(&clip.media()) else {
            return Ok(None);
        };
        let rate = media.native_rate();
        let frames =
            |tempo: f64| (rack.steps() as f64 * (15. * f64::from(rate) / tempo)).round() as u64;
        if !(8000..=192000).contains(&rate)
            || media.channels() != 2
            || media.length_frames() != frames(doc.tempo().get())
        {
            return Ok(None);
        }
        let old = self
            .native_audio(media.id())
            .context("Missing drum source")?;
        if old.num_channels() != 2
            || old.sample_rate() != rate
            || old.frames() as u64 != media.length_frames()
        {
            return Ok(None);
        }
        ensure!(
            *remaining >= media.length_frames() * 8,
            "Insufficient drum verification workspace"
        );
        let original = rack
            .render(doc.tempo().get(), rate, None)
            .map_err(anyhow::Error::msg)?;
        if original.len() != old.frames()
            || original.iter().enumerate().any(|(i, &[l, r])| {
                l.to_bits() != old.channel(0)[i].to_bits()
                    || r.to_bits() != old.channel(1)[i].to_bits()
            })
        {
            return Ok(None);
        }
        drop(original);
        ensure!(
            *remaining >= frames(bpm) * 8,
            "Insufficient drum render workspace"
        );
        let pcm = rack.render(bpm, rate, None).map_err(anyhow::Error::msg)?;
        ensure!(
            pcm.len() as u64 == frames(bpm),
            "Unexpected drum print length"
        );
        let id = MediaId::new();
        let next = prints::reference(self, &pcm, rate, id)?;
        if next.id() == id {
            *remaining = self.stage_drum(&next, pcm, *remaining)?;
            fresh.push(id);
        }
        Ok(Some(next))
    }
}
