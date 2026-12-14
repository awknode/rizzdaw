//! Mix Map changes are one validated document + plan swap, including bus creation.
use super::DocumentController;
use anyhow::{Context, Error, Result, bail, ensure};
use rizz_core::{Document, Rgb, Track, TrackId};
use rizz_engine::mix::{Patch, Role, validate_graph};
use serde_json::Value;

impl DocumentController {
    fn commit_routing(&mut self, label: &str, next: Document) -> Result<()> {
        ensure!(
            !self.history.in_gesture(),
            "Finish the current gesture first"
        );
        validate_graph(&next).map_err(Error::msg)?;
        self.audio.rebuild(&next)?;
        self.history.push(label, next.into());
        Ok(())
    }

    pub fn add_mix_bus(&mut self, role: Role) -> Result<TrackId> {
        let (base, color) = match role {
            Role::Group => ("Group", Rgb::new(84, 196, 180)),
            Role::Echo => ("Echo", Rgb::new(183, 151, 246)),
            Role::Room => ("Room", Rgb::new(104, 177, 238)),
            Role::Track => bail!("Choose a group, echo or room"),
        };
        let names: std::collections::HashSet<_> =
            self.project().tracks().iter().map(|t| t.name()).collect();
        let mut number = 1;
        while names.contains(format!("{base} {number}").as_str()) {
            number += 1;
        }
        let id = TrackId::new();
        let track = Track::new(id, format!("{base} {number}"), color);
        let bus = Patch {
            role,
            ..Default::default()
        }
        .apply(&track)
        .map_err(Error::msg)?;
        let next = self.project().as_ref().clone().with_track(bus.into());
        self.commit_routing(&format!("Add {base}"), next)?;
        Ok(id)
    }

    fn change_route(
        &mut self,
        id: TrackId,
        target: Option<TrackId>,
        change: impl FnOnce(&mut Patch),
    ) -> Result<()> {
        let doc = self.project();
        let index = doc
            .tracks()
            .iter()
            .position(|t| t.id() == id)
            .context("Channel no longer exists")?;
        let track = &doc.tracks()[index];
        // The compiler tolerates dangling links in imported projects. Never
        // create one, but allow repairing them individually.
        if let Some(dest) = target {
            ensure!(doc.track(dest).is_some(), "Routing target no longer exists");
        }
        let fields: Value = serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
        ensure!(
            !["locked", "org.rizzdaw.locked"]
                .iter()
                .any(|&k| fields[k].as_bool() == Some(true)),
            "Channel is locked"
        );
        if let Some(legacy) = self.extensions.tracks.get(&id) {
            ensure!(
                legacy.keys().all(|k| fields.get(k).is_some()),
                "Channel has metadata outside the undo snapshot"
            );
        }
        // Routing follows the frozen source. Only mutate the requested edge;
        // keep automation, card position and unrelated passthrough intact.
        let old = Patch::read(track).map_err(Error::msg)?;
        let mut patch = old.clone();
        change(&mut patch);
        if patch == old {
            return self.audio.ensure_ready();
        }
        let mut tracks = doc.tracks().to_vec();
        tracks[index] = patch.apply(track).map_err(Error::msg)?.into();
        let next = doc.as_ref().clone().with_tracks(tracks);
        self.commit_routing("Edit Routing", next)
    }

    pub fn set_mix_output(&mut self, id: TrackId, output: Option<TrackId>) -> Result<()> {
        self.change_route(id, output, |p| p.output = output)
    }

    pub fn set_mix_send(&mut self, id: TrackId, send: Option<TrackId>, db: f32) -> Result<()> {
        self.change_route(id, send, |p| {
            p.send = send;
            p.send_db = db;
        })
    }

    pub fn set_mix_duck(&mut self, id: TrackId, source: Option<TrackId>, db: f32) -> Result<()> {
        self.change_route(id, source, |p| {
            p.duck_from = source;
            p.duck_db = db;
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::Passthrough;
    use rizz_engine::mix::Point;
    use std::{fs, path::PathBuf, sync::Arc};

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn song() -> Result<(Folder, DocumentController, TrackId)> {
        let dir = Folder(std::env::temp_dir().join(format!("routing-{}", TrackId::new())));
        fs::create_dir(&dir.0)?;
        let file = DocumentController::create(&dir.0.join("song.rizz"))?;
        let ctl = DocumentController::open(file, true)?;
        let id = ctl.project().tracks()[0].id();
        Ok((dir, ctl, id))
    }

    #[test]
    fn routing_rejects_feedback_invalid_edges_and_failed_swaps_atomically() -> Result<()> {
        let (_dir, mut c, id) = song()?;
        let group = c.add_mix_bus(Role::Group)?;
        let echo = c.add_mix_bus(Role::Echo)?;
        c.set_mix_output(id, Some(group))?;
        c.set_mix_send(group, Some(echo), -6.)?;
        c.set_mix_send(id, Some(echo), -60.)?;
        assert!(c.undo()?);
        let before = c.project().clone();
        assert!(c.set_mix_output(echo, Some(group)).is_err());
        assert!(c.set_mix_duck(id, Some(echo), 9.).is_err());
        assert!(c.set_mix_output(id, Some(echo)).is_err());
        assert!(c.set_mix_send(id, Some(group), -3.).is_err());
        assert!(c.set_mix_send(group, Some(group), -3.).is_err());
        assert!(c.set_mix_send(id, Some(TrackId::new()), -3.).is_err());
        for db in [f32::NAN, -60.1, 0.1] {
            assert!(c.set_mix_send(id, Some(echo), db).is_err());
        }
        c.set_mix_output(id, Some(group))?;
        assert!(Arc::ptr_eq(&before, c.project()));
        assert!(c.redo()?);
        let before = c.project().clone();
        c.audio.inject_fault(true);
        assert!(c.set_mix_output(id, None).is_err());
        assert!(Arc::ptr_eq(&before, c.project()));
        Ok(())
    }

    #[test]
    fn send_and_disconnect_round_trip_preserving_opaque_data_and_automation() -> Result<()> {
        let (_dir, mut c, id) = song()?;
        let track =
            c.project().tracks()[0]
                .as_ref()
                .clone()
                .with_passthrough(Passthrough::from_json(
                    r#"{"future":{"values":[1,"keep"]}}"#,
                ));
        let original = Patch {
            position: Some([22., 80.]),
            volume: vec![Point {
                tick: 0,
                value: -2.,
            }],
            ..Default::default()
        };
        let track = original.apply(&track).map_err(Error::msg)?;
        let doc = c.project().as_ref().clone().with_tracks(vec![track.into()]);
        c.commit_routing("Fixture", doc)?;
        let room = c.add_mix_bus(Role::Room)?;
        assert!(c.undo()?);
        assert!(c.project().track(room).is_none());
        assert!(c.redo()?);
        c.set_mix_send(id, Some(room), -12.)?;
        let mut reopened = DocumentController::open(c.save_copy()?, true)?;
        let read =
            |ctl: &DocumentController| Patch::read(ctl.project().track(id).unwrap()).unwrap();
        assert_eq!(read(&reopened).send, Some(room));
        reopened.set_mix_send(id, None, -12.)?;
        let saved = DocumentController::open(reopened.save_copy()?, true)?;
        assert_eq!(read(&saved), original);
        assert_eq!(
            saved.extensions().tracks[&id]["future"],
            serde_json::json!({"values":[1,"keep"]})
        );
        Ok(())
    }
}
