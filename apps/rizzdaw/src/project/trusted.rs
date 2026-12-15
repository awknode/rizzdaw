//! Explicit trusted-local open only. The caller must own one pending request,
//! dropping it on cancellation or a newer selection. After the unsaved-work
//! gate, start on the selected path. Poll on the control thread; on success,
//! in the same turn, Session should call `reset(loaded.document,
//! loaded.extensions, Some(path), false, loaded.read_only)`, then remember
//! the path and set `editor_recovery.origin_hash`. Do not call open_confirmed
//! again: it would reread the project using the compatibility-only codec.
//! Never use this for an automatic restore, startup file, or recipe.
use super::{Arc, Document, DspCodec, LoadedProject, Path, PathBuf, canonical_path, open_project};
use crate::Session;
use rizz_ui::model::UiModel;
use std::sync::mpsc;

pub(crate) struct Verified {
    pub path: PathBuf,
    pub origin_hash: String,
    pub loaded: LoadedProject,
}

pub(crate) struct Pending {
    epoch: u64,
    generation: u64,
    document: Arc<Document>,
    source: Option<PathBuf>,
    result: mpsc::Receiver<Result<Verified, String>>,
}

impl Pending {
    pub(crate) fn start(session: &Session, selected: PathBuf) -> Result<Self, String> {
        if session.is_dirty() || session.is_saving() {
            return Err("Save or discard changes before trusted open".into());
        }
        let generation = session
            .edit_generation()
            .ok_or("Editor revision unavailable")?;
        let (tx, result) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("trusted-forge-open".into())
            .spawn(move || {
                let _ = tx.send(read(&selected));
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            epoch: session.studio_epoch(),
            generation,
            document: session.document().clone(),
            source: session.project_path().map(Path::to_owned),
            result,
        })
    }

    pub(crate) fn poll(&self, session: &Session) -> Result<Option<Verified>, String> {
        if self.epoch != session.studio_epoch()
            || Some(self.generation) != session.edit_generation()
            || !Arc::ptr_eq(&self.document, session.document())
            || self.source.as_deref() != session.project_path()
            || session.is_dirty()
            || session.is_saving()
        {
            return Err("Current project changed during trusted open".into());
        }
        match self.result.try_recv() {
            Ok(result) => result.map(Some),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => Err("Trusted open worker stopped".into()),
        }
    }
}

fn read(selected: &Path) -> Result<Verified, String> {
    let path = canonical_path(selected).map_err(|e| e.to_string())?;
    let hash = || rizz_persist::paths::hash_file(&path).map_err(|e| e.to_string());
    let origin_hash = hash()?;
    let dsp = rizz_engine::DspProcessorFactory::new();
    let host = rizzdaw_cli::forge::ProjectForge::new(&path, &DspCodec, &dsp);
    let loaded = open_project(&path, &host).map_err(|e| e.to_string())?;
    let doc = &loaded.document;
    let mut modeled = false;
    for track in doc.tracks() {
        if let Some(slot) = track.native_instrument() {
            host.verify(doc, track, slot).map_err(|e| e.to_string())?;
            modeled = true;
        } else if track.passthrough().as_json().is_some_and(|s| {
            serde_json::from_str::<serde_json::Value>(s)
                .is_ok_and(|v| v.get("org.rizzdaw.forge").is_some())
        }) {
            return Err("Unverified Forge source; use compatibility open".into());
        }
    }
    if !modeled {
        return Err("No verified native Forge instrument".into());
    }
    if hash()? != origin_hash {
        return Err("Project changed during trusted open".into());
    }
    Ok(Verified {
        path,
        origin_hash,
        loaded,
    })
}
