//! Collect edits by owner. Keep direct MIDI editable; only compatibility
//! scores need a print in a new, rollback-owned project subdirectory.
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use rizz_core::{DeviceId, Document, NativeInstrumentSlot, ProjectId, Track, TrackId};
use rizz_engine::{DspProcessorFactory, forge_score::live_midi};
use rizz_persist::ParamCodec;
use rizzdaw_cli::{
    forge::{ProjectForge, RecipeScore},
    forge_edit,
    patch::text,
};
use serde_json::{Value, json};

use super::{BuiltinParamCodec, Failure, Result, edit};

const SLOT: &str = "org.rizzdaw.forge";

#[cfg(test)]
mod tests;

/// Let persistence identify supported, bounded v1 records before the action
/// loop. A rejected raw record must not turn into an editable slot when an
/// unrelated edit repacks its track. Never activate the old media here.
#[derive(Default)]
pub(super) struct Saved(RefCell<BTreeMap<TrackId, NativeInstrumentSlot>>);

impl ParamCodec for Saved {
    fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
        BuiltinParamCodec.choices(ty, key)
    }

    fn models_number(&self, ty: &str, key: &str) -> bool {
        BuiltinParamCodec.models_number(ty, key)
    }

    fn accepts_forge(&self, doc: &Document, track: &Track, slot: &NativeInstrumentSlot) -> bool {
        self.0.borrow_mut().insert(track.id(), slot.clone());
        BuiltinParamCodec.accepts_forge(doc, track, slot)
    }
}

struct Draft {
    index: usize,
    owner: TrackId,
    slot: NativeInstrumentSlot,
    source: Source,
}

enum Source {
    Convert,
    Reprint(RecipeScore),
    // Exact slot currently installed in the transaction document. Only an
    // identity-checked draft promotion can change that baseline.
    Direct(NativeInstrumentSlot),
}

// ProjectForge can also resolve compatibility WAVs. Check the marker before
// every call, including readback, so recipe data never selects a file to open.
fn verify_direct(
    host: &ProjectForge<'_>,
    doc: &Document,
    track: &Track,
    slot: &NativeInstrumentSlot,
) -> std::result::Result<(), String> {
    if !slot.enabled || !live_midi(track) {
        return Err("Expected an enabled direct Forge MIDI track".into());
    }
    rizz_engine::freeze::ensure_editable(track)?;
    host.verify(doc, track, slot)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub(super) struct Drafts<'a> {
    original: &'a Document,
    saved: BTreeMap<TrackId, NativeInstrumentSlot>,
    active: Vec<Draft>,
    sources: Vec<(usize, edit::riser::Asset)>,
}

impl<'a> Drafts<'a> {
    pub(super) fn new(saved: Saved, original: &'a Document) -> Self {
        Self {
            original,
            saved: saved.0.into_inner(),
            active: Vec::new(),
            sources: Vec::new(),
        }
    }

    fn select(
        &mut self,
        owner: TrackId,
        index: usize,
    ) -> std::result::Result<Option<&mut Draft>, String> {
        if !self.active.iter().any(|d| d.owner == owner)
            && let Some(slot) = self.saved.get(&owner)
        {
            if self
                .saved
                .iter()
                .any(|(&id, other)| id != owner && other.id == slot.id)
            {
                return Err("track: ambiguous saved Forge identity".into());
            }
            let factory = DspProcessorFactory::new();
            let host = ProjectForge::new(Path::new(""), &BuiltinParamCodec, &factory);
            let track = self.original.track(owner).ok_or("Missing Forge owner")?;
            let source = if live_midi(track) {
                verify_direct(&host, self.original, track, slot)?;
                Source::Direct(slot.clone())
            } else {
                Source::Reprint(
                    RecipeScore::read(&host, self.original, owner, slot)
                        .map_err(|e| e.to_string())?,
                )
            };
            self.active.push(Draft {
                index,
                owner,
                slot: slot.clone(),
                source,
            });
        }
        Ok(self.active.iter_mut().find(|d| d.owner == owner))
    }

    /// Resolve against saved and pending slots before choosing the instrument
    /// or insert path. Never treat an unknown future slot as plain audio.
    pub(super) fn instrument(
        &mut self,
        doc: &Document,
        index: usize,
        action: &Value,
    ) -> std::result::Result<bool, String> {
        let t = &doc.tracks()[edit::track_index(doc, text(action, "track")?)?];
        if let Some(draft) = self.select(t.id(), index)? {
            draft.index = index;
            return Ok(true);
        }
        let fields: Value = serde_json::from_str(t.passthrough().as_json().unwrap_or("{}"))
            .map_err(|e| e.to_string())?;
        if fields.get(SLOT).is_some() {
            return Err("track: cannot edit an opaque Forge instrument".into());
        }
        Ok(false)
    }

    pub(super) fn require_owner(
        &mut self,
        doc: &Document,
        index: usize,
        action: &Value,
    ) -> std::result::Result<(), String> {
        let owner = doc.tracks()[edit::track_index(doc, text(action, "track")?)?].id();
        if let Some(draft) = self.select(owner, index)? {
            draft.index = index;
            Ok(())
        } else {
            Err("target: apply forge to this track earlier in this recipe".into())
        }
    }

    // Pattern edits and budget checks compile the transaction document before
    // final preflight. Promote a pending direct patch with its bound lane so
    // they never see the new lane against the previous Matrix topology.
    pub(super) fn depth(
        &mut self,
        doc: &Document,
        action: &Value,
        suffix: &str,
    ) -> std::result::Result<Arc<Document>, String> {
        let i = edit::track_index(doc, text(action, "track")?)?;
        let mut tracks = doc.tracks().to_vec();
        let track = &tracks[i];
        let draft = self
            .active
            .iter_mut()
            .find(|d| d.owner == track.id())
            .ok_or("Missing Forge owner")?;
        let mut updated = edit::matrix_depth(track, action, suffix, &draft.slot)?;
        if let Source::Direct(old) = &mut draft.source {
            if old.id != draft.slot.id || track.native_instrument() != Some(&*old) {
                return Err("Cannot replace the saved Forge MIDI identity".into());
            }
            updated = updated.with_native_instrument(Some(draft.slot.clone()));
            old.clone_from(&draft.slot);
        }
        tracks[i] = Arc::new(updated);
        Ok(Arc::new(doc.clone().with_tracks(tracks)))
    }

    pub(super) fn edit(
        &mut self,
        doc: &Document,
        index: usize,
        action: &Value,
    ) -> std::result::Result<(), String> {
        let track = &doc.tracks()[edit::track_index(doc, text(action, "track")?)?];
        let owner = track.id();
        let old = self.select(owner, index)?;
        let previous = old.as_ref().map(|d| d.slot.patch_json.as_str());
        let patch_json = forge_edit::patch(previous, action)?;
        if let Some(draft) = old {
            let next = NativeInstrumentSlot {
                patch_json,
                ..draft.slot.clone()
            };
            // Check every edit, not just the final slot: a delete/recreate in
            // one batch must not inherit a previously bound depth curve.
            rizz_engine::forge_node::lanes::Lanes::read(track)?.check_instrument(&next)?;
            draft.slot = next;
            draft.index = index;
        } else {
            if live_midi(track) {
                return Err("track: expected a supported saved Forge MIDI slot".into());
            }
            self.active.push(Draft {
                index,
                owner,
                source: Source::Convert,
                slot: NativeInstrumentSlot {
                    id: DeviceId::new(),
                    enabled: true,
                    patch_json,
                },
            });
        }
        Ok(())
    }

    pub(super) fn live_track(
        &mut self,
        doc: &Document,
        index: usize,
        action: &Value,
    ) -> std::result::Result<Document, String> {
        let (track, asset) = edit::live_forge::prepare(doc, action)?;
        let owner = track.id();
        let slot = track
            .native_instrument()
            .ok_or("Missing new Forge slot")?
            .clone();
        let next = asset.stage(doc.clone().with_track(Arc::new(track)))?;
        // Enroll immediately so subsequent patch and MIDI actions see the same
        // instrument. Only loaded slots belong to the saved-source retime pass.
        self.active.push(Draft {
            index,
            owner,
            source: Source::Direct(slot.clone()),
            slot,
        });
        self.sources.push((index, asset));
        Ok(next)
    }

    pub(super) fn midi_clip(
        &mut self,
        doc: &Document,
        index: usize,
        action: &Value,
    ) -> std::result::Result<Document, String> {
        let i = edit::track_index(doc, text(action, "track")?)?;
        let track = &doc.tracks()[i];
        // Reject compatibility scores before selection. A pending patch edit
        // lives in the draft; the track must still carry its original slot.
        let expected = "track: expected an enabled live Forge MIDI track";
        if !live_midi(track) {
            return Err(expected.into());
        }
        rizz_engine::freeze::ensure_editable(track)?;
        let draft = self.select(track.id(), index)?.ok_or(expected)?;
        let Source::Direct(old) = &draft.source else {
            return Err(expected.into());
        };
        if !old.enabled || track.native_instrument() != Some(old) {
            return Err(expected.into());
        }
        let (updated, asset) = edit::live_forge::add_clip(doc, track, action)?;
        let mut tracks = doc.tracks().to_vec();
        tracks[i] = Arc::new(updated);
        let next = asset.stage(doc.clone().with_tracks(tracks))?;
        draft.index = index;
        self.sources.push((index, asset));
        Ok(next)
    }

    pub(super) fn rise(
        &mut self,
        index: usize,
        rise: edit::riser::Rise,
    ) -> std::result::Result<Document, String> {
        self.edit(&rise.doc, index, &rise.patch)?;
        self.sources
            .extend(rise.assets.into_iter().map(|s| (index, s)));
        Ok(rise.doc)
    }

    /// Enroll generated clips and patches in the same transaction as edits
    /// made later in the recipe. Repeated dry drums are printed only once.
    pub(super) fn section(
        &mut self,
        doc: &Document,
        index: usize,
        action: &Value,
        remaining: &mut usize,
    ) -> std::result::Result<Document, String> {
        let crate::style::Arrangement {
            doc: mut next,
            instruments,
        } = crate::style::section(doc, action)?;
        let added = &next.tracks()[doc.tracks().len()..];
        let mut cost = instruments.len();
        let mut assets = BTreeMap::new();
        for track in added {
            let fields: Value = serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
                .map_err(|e| e.to_string())?;
            // Repeated rises share one automate edit per destination lane.
            cost += 1
                + track.clips().len()
                + track.devices().len()
                + fields[rizz_engine::forge_node::lanes::KEY]["lanes"]
                    .as_array()
                    .map_or(0, Vec::len)
                + fields[rizz_engine::modulators::KEY]["modulators"]
                    .as_array()
                    .map_or(0, Vec::len);
            for clip in track.clips() {
                if !doc.media().contains_key(&clip.media())
                    && let std::collections::btree_map::Entry::Vacant(entry) =
                        assets.entry(clip.media())
                {
                    let asset = edit::riser::Asset::section(track.id(), clip.clone())?;
                    entry.insert(asset);
                }
            }
        }
        *remaining = remaining
            .checked_sub(cost.saturating_sub(1))
            .ok_or("Expanded style exceeds the recipe action limit")?;
        for asset in assets.into_values() {
            next = asset.stage(next)?;
            self.sources.push((index, asset));
        }
        for (owner, slot) in instruments {
            self.active.push(Draft {
                index,
                owner,
                slot,
                source: Source::Convert,
            });
        }
        Ok(next)
    }

    /// Only edit the exact bounded record lifted or created for this owner.
    /// Recheck the final clock, clips, lanes and patch on the modeled track.
    fn stage_direct(
        host: &ProjectForge<'_>,
        doc: &mut Arc<Document>,
        draft: &Draft,
        old: &NativeInstrumentSlot,
    ) -> std::result::Result<(), String> {
        let mut tracks = doc.tracks().to_vec();
        let track = tracks
            .iter_mut()
            .find(|t| t.id() == draft.owner)
            .ok_or("Missing Forge owner")?;
        if old.id != draft.slot.id || track.native_instrument() != Some(old) {
            return Err("Cannot replace the saved Forge MIDI identity".into());
        }
        *track = Arc::new(
            (**track)
                .clone()
                .with_native_instrument(Some(draft.slot.clone())),
        );
        let next = super::checked(Arc::new((**doc).clone().with_tracks(tracks)))?;
        let track = next.track(draft.owner).ok_or("Missing Forge owner")?;
        verify_direct(host, &next, track, &draft.slot)?;
        *doc = next;
        Ok(())
    }

    pub(super) fn preflight(&self, doc: &mut Arc<Document>, mut remaining: u64) -> Result<()> {
        let factory = DspProcessorFactory::new();
        let host = ProjectForge::new(Path::new(""), &BuiltinParamCodec, &factory);
        for (index, source) in &self.sources {
            let cost = source
                .cost(doc)
                .map_err(|e| super::invalid_action(*index, e))?;
            remaining = remaining.checked_sub(cost).ok_or_else(|| {
                super::invalid_action(
                    *index,
                    "generated audio and inputs exceed 64 MiB per recipe".into(),
                )
            })?;
        }
        for d in &self.active {
            let plan = match &d.source {
                Source::Direct(old) => {
                    Self::stage_direct(&host, doc, d, old)
                        .map_err(|e| super::invalid_action(d.index, e))?;
                    continue;
                }
                Source::Reprint(score) => score.plan(&host, doc, &d.slot),
                Source::Convert => host.plan_conversion(doc, d.owner, &d.slot, rate(doc)),
            }
            .map_err(|e| super::invalid_action(d.index, e.to_string()))?;
            let bytes = plan.span().frames as u64 * 8 + 4096;
            remaining = remaining.checked_sub(bytes).ok_or_else(|| {
                super::invalid_action(
                    d.index,
                    "forge: audio inputs and compatibility prints exceed 64 MiB per recipe".into(),
                )
            })?;
        }
        Ok(())
    }

    pub(super) fn project(&self, doc: &Document, state: &mut Value) -> Result<()> {
        for d in &self.active {
            let i = doc
                .tracks()
                .iter()
                .position(|t| t.id() == d.owner)
                .ok_or_else(|| Failure::project("Missing Forge owner"))?;
            let patch: Value =
                serde_json::from_str(&d.slot.patch_json).map_err(Failure::project)?;
            state["tracks"][i]["forge"] =
                json!({"version":1,"id":d.slot.id,"enabled":true,"patch":patch});
        }
        Ok(())
    }

    pub(super) fn changed(&self) -> bool {
        !self.active.is_empty() || !self.sources.is_empty()
    }

    /// Recheck both forms of score at the final tempo. Only compatibility
    /// prints count toward the audio budget; even at the minimum rate,
    /// seven 30-second tails exceed it.
    pub(super) fn retime(&mut self, doc: &mut Arc<Document>, index: usize) -> Result<()> {
        // A later tempo action changes the duration of staged media too.
        // Refresh even if the final tempo equals the original one.
        for (at, asset) in &self.sources {
            let next = asset
                .stage((**doc).clone())
                .map_err(|e| super::invalid_action(*at, e))?;
            *doc = Arc::new(next);
        }
        if doc.tempo() == self.original.tempo() {
            return Ok(());
        }
        let minimum_bytes = 44_100 * 8 * 30;
        let limit = (super::super::catalog::AUDIO_LIMIT / minimum_bytes) as usize;
        let owners: Vec<_> = self
            .saved
            .iter()
            .filter_map(|(&owner, slot)| slot.enabled.then_some(owner))
            .collect();
        let prints = owners
            .iter()
            .filter(|&&owner| !self.original.track(owner).is_some_and(|t| live_midi(t)));
        if prints.take(limit + 1).count() > limit {
            return Err(super::invalid_action(
                index,
                "bpm: Forge compatibility prints exceed 64 MiB per recipe".into(),
            ));
        }
        for owner in owners {
            if let Err(why) = self.select(owner, index) {
                let operation = if self.original.track(owner).is_some_and(|t| live_midi(t)) {
                    "retime"
                } else {
                    "reprint"
                };
                return Err(super::invalid_action(
                    index,
                    format!("bpm: cannot {operation} Forge track {owner}: {why}"),
                ));
            }
        }
        Ok(())
    }

    /// Reuse the ordinary clip editor, but only for metadata and whole-pattern
    /// moves. The score, its media identity and any pending patch stay bound.
    pub(super) fn arrange_direct(
        &mut self,
        doc: &Arc<Document>,
        index: usize,
        action: &Value,
    ) -> std::result::Result<Option<Arc<Document>>, String> {
        let i = edit::track_index(doc, text(action, "track")?)?;
        let track = &doc.tracks()[i];
        if !live_midi(track) {
            return Ok(None);
        }
        if action
            .as_object()
            .ok_or("expected clip action")?
            .keys()
            .any(|k| {
                !matches!(
                    k.as_str(),
                    "op" | "track" | "clip" | "start_ticks" | "name" | "color"
                )
            })
        {
            return Err("clip: direct Forge MIDI supports name, color and start_ticks; use note_edit for performance changes".into());
        }
        let owner = track.id();
        let draft = self
            .select(owner, index)?
            .ok_or("clip: missing direct Forge instrument")?;
        if !matches!(&draft.source, Source::Direct(old) if old.enabled && track.native_instrument() == Some(old))
        {
            return Err("clip: expected an enabled direct Forge MIDI track".into());
        }
        draft.index = index;
        let id = track.clips()[edit::clip_index(track, text(action, "clip")?)?].id();
        let mut next = edit::clip(doc, action)?;
        let clips = next.tracks()[i].clips();
        let changed = clips
            .iter()
            .find(|c| c.id() == id)
            .ok_or("clip: missing moved MIDI clip")?;
        for other in clips.iter().filter(|c| c.id() != id) {
            if action.get("name").is_some() && other.name() == changed.name() {
                return Err("name: choose a unique direct Forge MIDI clip name".into());
            }
            if action.get("start_ticks").is_some()
                && other.start() < changed.end()
                && changed.start() < other.end()
            {
                return Err(format!(
                    "clip: direct Forge MIDI overlaps {:?} ({})",
                    other.name(),
                    other.id()
                ));
            }
        }
        if action.get("start_ticks").is_some() {
            let start = changed.start();
            for (_, asset) in &mut self.sources {
                if asset.relocate_live(owner, id, start)? {
                    next = Arc::new(asset.stage(Arc::unwrap_or_clone(next))?);
                    break;
                }
            }
        }
        Ok(Some(next))
    }

    /// The wrapper and the whole M2 graph belong to the print. An insert-only
    /// graph would fail local resolution on reopen, even without a Forge edit.
    pub(super) fn protect_backing(
        &self,
        doc: &Document,
        index: usize,
        action: &Value,
    ) -> Result<()> {
        let Some(name) = action["track"].as_str() else {
            return Ok(());
        };
        let i = edit::track_index(doc, name).map_err(|why| super::invalid_action(index, why))?;
        let track = &doc.tracks()[i];
        let id = track.id();
        // A disabled or future slot can be opaque to Saved. Its backing
        // must remain usable if a supported reader later loads the score.
        let fields: Value = serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
            .map_err(Failure::project)?;
        let protected = self.saved.contains_key(&id)
            || fields.get(SLOT).is_some()
            || track.native_instrument().is_some();
        if action["op"] == "modulate" {
            if protected || self.active.iter().any(|draft| draft.owner == id) {
                return Err(super::invalid_action(
                    index,
                    "targets[0].param: use a local forge: target on a Forge track; use automate for insert curves".into(),
                ));
            }
        } else if protected {
            if live_midi(track) {
                return Err(super::invalid_action(
                    index,
                    "clip: use notes or compose to edit a direct Forge MIDI pattern".into(),
                ));
            }
            return Err(super::invalid_action(
                index,
                "clip: edit Forge settings instead of changing its compatibility backing".into(),
            ));
        }
        Ok(())
    }

    pub(super) fn render(&self, doc: &Document, dir: &Path) -> Result<(Document, Prints)> {
        let mut result = doc.clone();
        let mut prints = Prints {
            folder: None,
            slots: Vec::new(),
            direct: self
                .active
                .iter()
                .filter(|d| matches!(d.source, Source::Direct(_)))
                .map(|d| (d.owner, d.slot.clone()))
                .collect(),
            published: false,
        };
        if self.sources.is_empty() && prints.direct.len() == self.active.len() {
            return Ok((result, prints));
        }
        let name = format!("Forge-{}", ProjectId::new());
        let folder = dir.join(&name);
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&folder).map_err(Failure::io)?;
        prints.folder = Some(folder.clone());
        let project = folder.join("snapshot");
        for (index, source) in &self.sources {
            result = source
                .publish(&result, &folder, &name)
                .map_err(|e| super::invalid_action(*index, e))?;
        }
        let factory = DspProcessorFactory::new();
        let host = ProjectForge::new(&project, &BuiltinParamCodec, &factory);
        for d in &self.active {
            result = match &d.source {
                Source::Direct(_) => continue,
                Source::Reprint(score) => score.publish(&host, &result, &d.slot),
                Source::Convert => host.convert(&result, d.owner, d.slot.clone(), rate(doc)),
            }
            .map_err(|e| super::invalid_action(d.index, e.to_string()))?;
            let clip = result
                .track(d.owner)
                .and_then(|t| t.clips().first())
                .ok_or_else(|| Failure::project("Missing Forge backing"))?;
            let media = result
                .media()
                .get(&clip.media())
                .ok_or_else(|| Failure::project("Missing Forge media"))?;
            let file = format!("forge-{}.wav", media.id());
            if media.path_relative() != Some(file.as_str()) {
                return Err(Failure::project("Unexpected Forge backing name"));
            }
            prints.slots.push((d.owner, d.slot.clone(), media.id()));
            let media = (**media)
                .clone()
                .with_path_relative(Some(format!("{name}/{file}")));
            result = result.with_media(Arc::new(media));
        }
        Ok((result, prints))
    }
}

fn rate(doc: &Document) -> u32 {
    match doc.sample_rate_hint() {
        0 => 48_000,
        rate => rate,
    }
}

/// Only the new project's hard-link success transfers ownership of the
/// generated directory. No path from project data participates in cleanup.
pub(super) struct Prints {
    folder: Option<PathBuf>,
    slots: Vec<(TrackId, NativeInstrumentSlot, rizz_core::MediaId)>,
    direct: Vec<(TrackId, NativeInstrumentSlot)>,
    pub(super) published: bool,
}

impl Drop for Prints {
    fn drop(&mut self) {
        if !self.published
            && let Some(folder) = &self.folder
        {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

impl ParamCodec for Prints {
    fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
        BuiltinParamCodec.choices(ty, key)
    }

    fn models_number(&self, ty: &str, key: &str) -> bool {
        BuiltinParamCodec.models_number(ty, key)
    }

    fn accepts_forge(&self, doc: &Document, track: &Track, slot: &NativeInstrumentSlot) -> bool {
        if let Some((_, expected)) = self.direct.iter().find(|(owner, _)| *owner == track.id()) {
            if expected != slot {
                return false;
            }
            let factory = DspProcessorFactory::new();
            let host = ProjectForge::new(Path::new(""), &BuiltinParamCodec, &factory);
            return verify_direct(&host, doc, track, slot).is_ok();
        }
        // Other direct tracks also lifted on input, including disabled slots.
        if live_midi(track) {
            return BuiltinParamCodec.accepts_forge(doc, track, slot);
        }
        let Some(folder) = &self.folder else {
            return false;
        };
        let Some((_, _, media)) = self
            .slots
            .iter()
            .find(|(owner, expected, _)| *owner == track.id() && expected == slot)
        else {
            return false;
        };
        // Verification must only open a generated path, even during readback
        // when the rest of the input still contains opaque track extensions.
        let path = folder.join(format!("forge-{media}.wav"));
        let Some(reference) = doc.media().get(media) else {
            return false;
        };
        let factory = DspProcessorFactory::new();
        let host = ProjectForge::new(&path, &BuiltinParamCodec, &factory);
        host.bind(track, slot)
            .and_then(|bound| bound.verify(doc, track.id(), reference.native_rate(), *media, &path))
            .is_ok()
    }
}
