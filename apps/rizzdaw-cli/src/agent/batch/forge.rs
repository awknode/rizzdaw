//! Collect edits by owner. Plan validates the final score without file access;
//! apply prints once per owner in a new, rollback-owned project subdirectory.
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use rizz_core::{DeviceId, Document, NativeInstrumentSlot, ProjectId, Track, TrackId};
use rizz_engine::DspProcessorFactory;
use rizz_persist::ParamCodec;
use rizzdaw_cli::{
    forge::{ProjectForge, RecipeScore},
    forge_edit,
    patch::text,
};
use serde_json::{Value, json};

use super::{BuiltinParamCodec, Failure, Result, edit};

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

    fn accepts_forge(&self, _: &Document, track: &Track, slot: &NativeInstrumentSlot) -> bool {
        self.0.borrow_mut().insert(track.id(), slot.clone());
        false
    }
}

struct Draft {
    index: usize,
    owner: TrackId,
    slot: NativeInstrumentSlot,
    score: Option<RecipeScore>,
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
            let score =
                RecipeScore::read(&host, self.original, owner, slot).map_err(|e| e.to_string())?;
            self.active.push(Draft {
                index,
                owner,
                slot: slot.clone(),
                score: Some(score),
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
        if fields.get("org.rizzdaw.forge").is_some() {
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

    pub(super) fn edit(
        &mut self,
        doc: &Document,
        index: usize,
        action: &Value,
    ) -> std::result::Result<(), String> {
        let owner = doc.tracks()[edit::track_index(doc, text(action, "track")?)?].id();
        let old = self.select(owner, index)?;
        let previous = old.as_ref().map(|d| d.slot.patch_json.as_str());
        let patch_json = forge_edit::patch(previous, action)?;
        if let Some(draft) = old {
            draft.slot.patch_json = patch_json;
            draft.index = index;
        } else {
            self.active.push(Draft {
                index,
                owner,
                score: None,
                slot: NativeInstrumentSlot {
                    id: DeviceId::new(),
                    enabled: true,
                    patch_json,
                },
            });
        }
        Ok(())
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
                score: None,
            });
        }
        Ok(next)
    }

    pub(super) fn preflight(&self, doc: &Document, mut remaining: u64) -> Result<()> {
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
            let plan = match &d.score {
                Some(score) => score.plan(&host, doc, &d.slot),
                None => host.plan_conversion(doc, d.owner, &d.slot, rate(doc)),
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

    /// Tempo belongs to every score's render key. Validate against the old
    /// clock, then preflight and print just once at the final tempo. Even at
    /// the minimum rate, seven 30-second tails exceed the recipe budget.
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
            .take(limit + 1)
            .collect();
        if owners.len() > limit {
            return Err(super::invalid_action(
                index,
                "bpm: Forge compatibility prints exceed 64 MiB per recipe".into(),
            ));
        }
        for owner in owners {
            self.select(owner, index).map_err(|why| {
                super::invalid_action(
                    index,
                    format!("bpm: cannot reprint Forge track {owner}: {why}"),
                )
            })?;
        }
        Ok(())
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
        let printed = self.saved.contains_key(&id) || fields.get("org.rizzdaw.forge").is_some();
        if action["op"] == "modulate" {
            if printed || self.active.iter().any(|draft| draft.owner == id) {
                return Err(super::invalid_action(
                    index,
                    "targets[0].param: use a local forge: target on a Forge track; use automate for insert curves".into(),
                ));
            }
        } else if printed {
            return Err(super::invalid_action(
                index,
                "clip: edit Forge settings instead of changing its compatibility backing".into(),
            ));
        }
        Ok(())
    }

    pub(super) fn render(&self, doc: &Document, dir: &Path) -> Result<(Document, Prints)> {
        let mut result = doc.clone();
        let name = format!("Forge-{}", ProjectId::new());
        let folder = dir.join(&name);
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&folder).map_err(Failure::io)?;
        let mut prints = Prints {
            folder,
            slots: Vec::new(),
            published: false,
        };
        let project = prints.folder.join("snapshot");
        for (index, source) in &self.sources {
            result = source
                .publish(&result, &prints.folder, &name)
                .map_err(|e| super::invalid_action(*index, e))?;
        }
        let factory = DspProcessorFactory::new();
        let host = ProjectForge::new(&project, &BuiltinParamCodec, &factory);
        for d in &self.active {
            result = match &d.score {
                Some(score) => score.publish(&host, &result, &d.slot),
                None => host.convert(&result, d.owner, d.slot.clone(), rate(doc)),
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
    folder: PathBuf,
    slots: Vec<(TrackId, NativeInstrumentSlot, rizz_core::MediaId)>,
    pub(super) published: bool,
}

impl Drop for Prints {
    fn drop(&mut self) {
        if !self.published {
            let _ = fs::remove_dir_all(&self.folder);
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
        let Some((_, _, media)) = self
            .slots
            .iter()
            .find(|(owner, expected, _)| *owner == track.id() && expected == slot)
        else {
            return false;
        };
        // Verification must only open a generated path, even during readback
        // when the rest of the input still contains opaque track extensions.
        let path = self.folder.join(format!("forge-{media}.wav"));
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
