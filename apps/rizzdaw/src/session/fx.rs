//! A chain is a single document transaction. No CLAP identity is cloned.
use super::*;
use rizz_ui::app_shell::docks::ChainAction;
use rizzdaw_cli::chains::Chain;
use std::io::{Read, Write};

impl Session {
    pub(crate) fn fx_chain(
        &mut self,
        cmd: ChainAction,
        copy: &mut Option<Chain>,
    ) -> Result<(), String> {
        if self.busy() || self.waiting.is_some() || self.editor.undo_stack().in_gesture() {
            return Err("Finish the pending edit first".into());
        }
        let doc = self.document();
        let (target, slots) = match self.selection().track {
            Some(id) => (
                DeviceTarget::Track(id),
                doc.track(id).ok_or("Track removed")?.devices(),
            ),
            None => (DeviceTarget::Master, doc.master().devices()),
        };
        let dialog = || rfd::FileDialog::new().add_filter("Native FX chain", &["json"]);
        let chain = match cmd {
            ChainAction::Copy(id) => {
                let snapshot = Chain::capture(
                    slots
                        .iter()
                        .map(AsRef::as_ref)
                        .filter(|s| id.is_none_or(|i| s.id() == i)),
                )?;
                *copy = Some(snapshot);
                self.notices
                    .push("Effects copied · Select a track, then FX chains → Paste effects".into());
                return Ok(());
            }
            ChainAction::Paste => copy.clone().ok_or("Copy a native effect or chain first")?,
            ChainAction::Save => {
                let snapshot = Chain::capture(slots.iter().map(AsRef::as_ref))?;
                let Some(path) = dialog().set_file_name("chain.json").save_file() else {
                    return Ok(());
                };
                let data = serde_json::to_vec_pretty(&snapshot).map_err(|e| e.to_string())?;
                std::fs::File::create_new(&path)
                    .and_then(|mut f| {
                        f.write_all(&data)?;
                        f.sync_all()
                    })
                    .map_err(|e| format!("Choose a new chain filename · {e}"))?;
                self.notices
                    .push(format!("Chain saved · {}", path.display()));
                return Ok(());
            }
            ChainAction::Load => {
                let Some(path) = dialog().pick_file() else {
                    return Ok(());
                };
                if !path.is_file() {
                    return Err("Choose a chain JSON file".into());
                }
                let mut data = Vec::new();
                std::fs::File::open(path)
                    .and_then(|f| f.take(131073).read_to_end(&mut data))
                    .map_err(|e| e.to_string())?;
                if data.len() > 131072 {
                    return Err("FX chain exceeds 128 KiB".into());
                }
                serde_json::from_slice(&data).map_err(|e| format!("Invalid chain: {e}"))?
            }
            ChainAction::Factory(name) => Chain::factory(name)?,
        };
        if self.read_only {
            return Err("Read-only project".into());
        }
        let edits = chain.append(target, slots.len())?;
        for cmd in &edits {
            self.check_frozen(&ModelAction::Edit(cmd.clone()))?;
        }
        self.editor.edit_batch(&edits).map_err(|e| e.to_string())?;
        self.audio.rebuild = true;
        self.notices
            .push("Effects appended · Undo removes this group".into());
        Ok(())
    }
}

#[test]
fn chains_survive_save_and_paste_with_fresh_ids_and_undo_as_a_unit() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = Session::new(&crate::AppOptions {
        null_audio: true,
        paths: Some(crate::AppPaths::under(root.path())),
        ..Default::default()
    })
    .unwrap();
    let settle = |s: &mut Session| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
        loop {
            s.tick().unwrap();
            if !s.busy() {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    settle(&mut s);
    let mut copy = None;
    s.fx_chain(ChainAction::Factory("Mirror glass"), &mut copy)
        .unwrap();
    settle(&mut s);
    s.fx_chain(ChainAction::Copy(None), &mut copy).unwrap();
    s.fx_chain(ChainAction::Paste, &mut copy).unwrap();
    settle(&mut s);
    let slots = s.document().master().devices();
    assert_eq!(slots.len(), 4);
    assert_ne!(slots[0].id(), slots[2].id());
    assert_eq!(slots[0].params(), slots[2].params());
    s.apply(ModelAction::Undo).unwrap();
    settle(&mut s);
    assert_eq!(s.document().master().devices().len(), 2);
    let path = root.path().join("effects.rizz");
    s.save_as(&path).unwrap();
    settle(&mut s);
    s.open(&path).unwrap();
    settle(&mut s);
    assert_eq!(
        s.document().master().devices()[0].params().get("feedback"),
        Some(48.)
    );
    assert_eq!(
        s.document().master().devices()[1].params().get("mode"),
        Some(2.)
    );
}
