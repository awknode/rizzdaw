//! Track identity and arrangement protection live in the same snapshot as clips.
use super::DocumentController;
use anyhow::{Context, Result, ensure};
use rizz_core::{Passthrough, Rgb, Track, TrackId};
use serde_json::{Map, Value};

const LOCK: &str = "org.rizzdaw.locked";
const LEGACY: &str = "locked";

enum Change<'a> {
    Name(&'a str),
    Color(Rgb),
    Lock(bool),
}

impl DocumentController {
    fn track_fields(&self, track: &Track) -> Result<(Map<String, Value>, bool)> {
        let fields: Map<String, Value> =
            serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
        if let Some(extra) = self.extensions.tracks.get(&track.id()) {
            ensure!(
                extra.keys().all(|k| fields.contains_key(k)),
                "Track metadata outside the undo snapshot"
            );
        }
        let mut locked = false;
        for key in [LOCK, LEGACY] {
            if let Some(value) = fields.get(key) {
                locked |= value.as_bool().context("Unsupported track lock metadata")?;
            }
        }
        Ok((fields, locked))
    }

    pub fn track_locked(&self, id: TrackId) -> Result<bool> {
        let track = self.project().track(id).context("Track no longer exists")?;
        Ok(self.track_fields(track)?.1)
    }

    pub fn rename_track(&mut self, id: TrackId, name: &str) -> Result<()> {
        ensure!(
            !name.trim().is_empty() && !name.contains(char::is_control),
            "Enter a single-line track name"
        );
        self.change_track(id, Change::Name(name.trim()))
    }

    pub fn set_track_color(&mut self, id: TrackId, color: Rgb) -> Result<()> {
        self.change_track(id, Change::Color(color))
    }

    pub fn set_track_locked(&mut self, id: TrackId, locked: bool) -> Result<()> {
        self.change_track(id, Change::Lock(locked))
    }

    fn change_track(&mut self, id: TrackId, change: Change<'_>) -> Result<()> {
        ensure!(
            !self.history.in_gesture(),
            "Finish the current gesture first"
        );
        let doc = self.project();
        let index = doc
            .tracks()
            .iter()
            .position(|t| t.id() == id)
            .context("Track no longer exists")?;
        let track = doc.tracks()[index].as_ref();
        let (mut fields, locked) = self.track_fields(track)?;
        // Allow releasing an imported lock even on a frozen track, so it can be thawed.
        if !matches!(change, Change::Lock(false)) {
            rizz_engine::freeze::ensure_editable(track).map_err(anyhow::Error::msg)?;
        }
        ensure!(
            !locked || matches!(change, Change::Lock(_)),
            "Unlock the track first"
        );
        let (label, updated) = match change {
            Change::Name(name) => {
                let mut updated = track.clone();
                if super::forge::pin_name(track, &mut fields) {
                    updated = updated
                        .with_passthrough(Passthrough::from_json(serde_json::to_string(&fields)?));
                } else if name == track.name() {
                    return self.audio.ensure_ready();
                }
                ("Rename Track", updated.with_name(name))
            }
            Change::Color(color) if color == track.color() => return self.audio.ensure_ready(),
            Change::Lock(on) if on == locked => return self.audio.ensure_ready(),
            Change::Color(color) => ("Track Color", track.clone().with_color(color)),
            Change::Lock(on) => {
                // Explicit false shadows stale compatibility fields on save. Removing
                // a key would let the legacy extension map restore an old lock.
                if fields.contains_key(LEGACY) {
                    fields.insert(LEGACY.into(), on.into());
                }
                fields.insert(LOCK.into(), on.into());
                let data = Passthrough::from_json(serde_json::to_string(&fields)?);
                (
                    if on { "Lock Track" } else { "Unlock Track" },
                    track.clone().with_passthrough(data),
                )
            }
        };
        let mut tracks = doc.tracks().to_vec();
        tracks[index] = updated.into();
        let next = doc.as_ref().clone().with_tracks(tracks);
        self.audio.rebuild(&next)?;
        self.history.push(label, next.into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{fs, path::PathBuf, sync::Arc};

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(lock: Value) -> Result<(Folder, DocumentController, TrackId)> {
        let dir = Folder(std::env::temp_dir().join(format!("tracks-{}", TrackId::new())));
        fs::create_dir(&dir.0)?;
        let mut file: Value = serde_json::from_str(include_str!(
            "../../../../examples/afterglow/Afterglow.rizz.json"
        ))?;
        let project = &mut file["project"];
        project["media"] = json!([project["media"][0]]);
        project["tracks"] = json!([project["tracks"][0]]);
        let track = &mut project["tracks"][0];
        track[LEGACY] = lock;
        track["future"] = json!({"keep": [1, "two"]});
        fs::write(
            dir.0.join("break.wav"),
            include_bytes!("../../../../examples/afterglow/break.wav"),
        )?;
        let path = dir.0.join("source.rizz.json");
        fs::write(&path, serde_json::to_vec(&file)?)?;
        let c = DocumentController::open(path, true)?;
        let id = c.project().tracks()[0].id();
        Ok((dir, c, id))
    }

    #[test]
    fn legacy_lock_survives_undo_and_stays_released_after_save() -> Result<()> {
        let (_dir, mut c, id) = fixture(json!(true))?;
        let before = c.project().clone();
        let clip = before.tracks()[0].clips()[0].id();
        let color = Rgb::new(30, 100, 240);
        assert!(c.set_clip_gain(clip, -3.).is_err());
        assert!(c.rename_track(id, "blocked").is_err());
        assert!(c.set_track_color(id, color).is_err());
        assert!(c.reorder_track(id, 0).is_err());
        c.set_track_locked(id, false)?;
        c.rename_track(id, "  Échos  ")?;
        c.set_track_color(id, color)?;
        assert_eq!(c.undo_stack().undo_len(), 3);
        for _ in 0..3 {
            assert!(c.undo()?);
        }
        assert!(Arc::ptr_eq(c.project(), &before));
        assert!(c.track_locked(id)?);
        for _ in 0..3 {
            assert!(c.redo()?);
        }
        let mut saved = DocumentController::open(c.save_copy()?, true)?;
        let track = saved.project().track(id).unwrap();
        assert_eq!((track.name(), track.color()), ("Échos", color));
        assert_eq!(track.clips(), before.tracks()[0].clips());
        assert_eq!(
            saved.extensions().tracks[&id]["future"],
            json!({"keep": [1,"two"]})
        );
        assert!(!saved.track_locked(id)?);
        saved.set_track_locked(id, true)?;
        assert!(saved.move_clip(clip, 480).is_err());
        assert!(saved.undo()?);
        saved.move_clip(clip, 480)?;
        Ok(())
    }

    #[test]
    fn failed_edits_and_noops_preserve_redo() -> Result<()> {
        let (_dir, mut c, id) = fixture(json!(false))?;
        c.rename_track(id, "Percussion")?;
        assert!(c.undo()?);
        let before = c.project().clone();
        c.set_track_color(id, before.tracks()[0].color())?;
        c.set_track_locked(id, false)?;
        for name in ["  ", "bad\nname", "bad\0"] {
            assert!(c.rename_track(id, name).is_err());
        }
        assert!(c.rename_track(TrackId::new(), "Missing").is_err());
        c.begin_gesture("Pan");
        assert!(c.set_track_locked(id, true).is_err());
        c.end_gesture();
        c.audio.inject_fault(true);
        assert!(c.rename_track(id, "Failed").is_err());
        assert!(Arc::ptr_eq(&before, c.project()));
        assert_eq!(c.undo_stack().redo_label(), Some("Rename Track"));
        Ok(())
    }

    #[test]
    fn unknown_lock_payload_cannot_be_overwritten() -> Result<()> {
        let (_dir, mut c, id) = fixture(json!({"future": true}))?;
        assert!(c.track_locked(id).is_err());
        assert!(c.set_track_locked(id, false).is_err());
        assert!(!c.undo_stack().can_undo());
        Ok(())
    }
}
