//! Collect edits by owner. Plan validates the final score without file access;
//! apply prints once per owner in a new, rollback-owned project subdirectory.
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use rizz_core::{DeviceId, Document, NativeInstrumentSlot, ProjectId, Track, TrackId};
use rizz_engine::DspProcessorFactory;
use rizz_persist::ParamCodec;
use rizzdaw_cli::{forge::ProjectForge, forge_edit, patch::text};
use serde_json::{Value, json};

use super::{BuiltinParamCodec, Failure, Result, edit};

struct Draft {
    index: usize,
    owner: TrackId,
    slot: NativeInstrumentSlot,
}

#[derive(Default)]
pub(super) struct Drafts(Vec<Draft>);

impl Drafts {
    pub(super) fn require_owner(
        &self,
        doc: &Document,
        action: &Value,
    ) -> std::result::Result<(), String> {
        let owner = doc.tracks()[edit::track_index(doc, text(action, "track")?)?].id();
        if self.0.iter().any(|d| d.owner == owner) {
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
        let old = self.0.iter_mut().find(|d| d.owner == owner);
        let previous = old.as_ref().map(|d| d.slot.patch_json.as_str());
        let patch_json = forge_edit::patch(previous, action)?;
        if let Some(draft) = old {
            draft.slot.patch_json = patch_json;
            draft.index = index;
        } else {
            self.0.push(Draft {
                index,
                owner,
                slot: NativeInstrumentSlot {
                    id: DeviceId::new(),
                    enabled: true,
                    patch_json,
                },
            });
        }
        Ok(())
    }

    pub(super) fn preflight(&self, doc: &Document) -> Result<()> {
        let factory = DspProcessorFactory::new();
        let host = ProjectForge::new(Path::new(""), &BuiltinParamCodec, &factory);
        let mut remaining = super::super::catalog::AUDIO_LIMIT;
        for d in &self.0 {
            let plan = host
                .plan_conversion(doc, d.owner, &d.slot, rate(doc))
                .map_err(|e| super::invalid_action(d.index, e.to_string()))?;
            let bytes = plan.span().frames as u64 * 8 + 4096;
            remaining = remaining.checked_sub(bytes).ok_or_else(|| {
                super::invalid_action(
                    d.index,
                    "forge: compatibility prints exceed 64 MiB per recipe".into(),
                )
            })?;
        }
        Ok(())
    }

    pub(super) fn project(&self, doc: &Document, state: &mut Value) -> Result<()> {
        for d in &self.0 {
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
        !self.0.is_empty()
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
        let factory = DspProcessorFactory::new();
        let host = ProjectForge::new(&project, &BuiltinParamCodec, &factory);
        for d in &self.0 {
            result = host
                .convert(&result, d.owner, d.slot.clone(), rate(doc))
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
        let factory = DspProcessorFactory::new();
        let host = ProjectForge::new(&path, &BuiltinParamCodec, &factory);
        host.bind(track, slot)
            .and_then(|bound| bound.verify(doc, track.id(), rate(doc), *media, &path))
            .is_ok()
    }
}
