//! Racks play PCM, unlike MIDI. Reprint only when the complete old source
//! can be reproduced exactly. All other PCM keeps its played duration in
//! the same transaction, including placements sharing a verified print.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use rizz_core::edit::{EditCommand, apply};
use rizz_core::{Clip, Document, MediaId, Samples};
use rizz_engine::rack::Rack;

use super::{BAR, DocumentController, KEY, prints, project, rebind, validate_printable};

fn whole_rack(clip: &Clip, mut fields: serde_json::Value) -> Option<Rack> {
    if clip.source_offset() != Samples(0) {
        return None;
    }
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
    pub(in crate::controller) fn apply_clip_tempo(&mut self, bpm: f64) -> Result<()> {
        let command = EditCommand::SetTempo { bpm };
        let draft = apply(self.project(), &command)?;
        self.audio.ensure_ready()?;
        let mut fresh = Vec::new();
        let mut remaining = self.import_remaining;
        let result = self
            .retime_clips(Arc::unwrap_or_clone(draft), &mut remaining, &mut fresh)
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

    fn retime_clips(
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
        let synth_fallback = self
            .audio
            .plan
            .report()
            .warnings
            .iter()
            .any(|w| w.kind == rizz_engine::CompileIssueKind::SynthBudgetExceeded);
        for (lane, track) in doc.tracks().iter().enumerate() {
            // set_tempo already excluded retained typed prints. Direct Forge
            // MIDI never schedules clip media, even with the slot disabled.
            if track.native_instrument().is_some() {
                continue;
            }
            let opaque_forge = crate::controller::forge::has_forge(track);
            let mut clips = None;
            let mut lane_checked = false;
            for (index, clip) in track.clips().iter().enumerate() {
                let raw = clip.passthrough().as_json().unwrap_or("{}");
                let fields = serde_json::from_str::<serde_json::Value>(raw)?;
                ensure!(
                    !opaque_forge && fields.get(rizz_engine::forge_score::KEY).is_none(),
                    "Forge compatibility print on {} · restore live MIDI or reprint at the target tempo",
                    track.name()
                );
                if fields.get("org.rizzdaw.pattern").is_some() && Self::midi_grid(clip).is_ok() {
                    ensure!(
                        !synth_fallback,
                        "MIDI is falling back to fixed audio · reduce overlapping notes before changing tempo"
                    );
                    continue;
                }
                ensure!(
                    fields["locked"] != true && fields["org.rizzdaw.locked"] != true,
                    "Unlock the fixed audio clip on {} before changing tempo",
                    track.name()
                );
                ensure!(
                    fields.get("org.rizzdaw.link").is_none(),
                    "Unlink the fixed audio clip on {} before changing tempo",
                    track.name()
                );
                let legacy = self.extensions.clips.get(&clip.id());
                ensure!(
                    legacy.is_none_or(|data| data.keys().all(|k| fields.get(k).is_some())),
                    "Fixed audio on {} has legacy metadata · set tempo before importing",
                    track.name()
                );
                // One membership check scans the entire lane for locks on
                // the track and pair markers (including legacy metadata).
                if !lane_checked {
                    self.copy_clip(clip.id())?;
                    lane_checked = true;
                }
                let key = (clip.media(), raw);
                let id = if let Some(rack) = whole_rack(clip, fields) {
                    if let Some(&id) = checked.get(&key) {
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
                    }
                } else {
                    None
                };
                let next = if let Some(id) = id {
                    if id == clip.media() {
                        continue;
                    }
                    replaced.insert(clip.media());
                    rebind(clip, id)?
                } else {
                    self.fixed_audio_at_tempo(clip, draft.tempo())
                        .map_err(|e| {
                            anyhow::anyhow!("{e} ({} · clip {})", track.name(), index + 1)
                        })?
                };
                let edits = clips.get_or_insert_with(|| track.clips().to_vec());
                edits[index] = Arc::new(next);
            }
            if let Some(clips) = clips {
                tracks[lane] = Arc::new((**track).clone().with_clips(clips));
            }
        }
        if replaced.is_empty() {
            return Ok(draft.with_tracks(tracks));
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
