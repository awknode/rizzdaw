//! Mix Map changes are one validated document + plan swap, including bus creation.
use super::DocumentController;
use crate::mixer::{Action, Duck, Intent, ReturnKind, SendSlot, Strip};
use anyhow::{Context, Error, Result, bail, ensure};
use rizz_core::{BuiltinKind, DeviceKind, DeviceSlot, Document, ParamValues, Rgb, Track, TrackId};
use rizz_engine::mix::{Patch, Role, v2, validate_graph};
use serde_json::Value;
use std::sync::Arc;

/// Downconvert the routing v2 patch to the fields understood by the original
/// Mix Map. The full v2 patch remains authoritative; this is display and
/// legacy-editor compatibility only.
pub fn map_fields(p: &v2::Patch) -> Patch {
    Patch {
        role: match p.role {
            v2::Role::Track => Role::Track,
            v2::Role::Room => Role::Room,
            v2::Role::Echo => Role::Echo,
            v2::Role::Group | v2::Role::Return => Role::Group,
        },
        output: p.output,
        send: p.sends.first().map(|s| s.target),
        send_db: p.sends.first().map_or(p.idle_send_db, |s| s.db),
        duck_from: p.duck_from,
        duck_db: p.duck.amount_db,
        volume: p.volume.clone(),
        pan: p.pan.clone(),
        cutoff: p.cutoff.clone(),
        position: p.position,
        ..Default::default()
    }
}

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

    /// Decode routing patches once per document revision for mixer strips.
    /// Destination and source lists are shared by every strip projection.
    pub fn mixer_strips(&self) -> Vec<Strip> {
        let revision = self.document_revision();
        let patches: Vec<_> = self
            .project()
            .tracks()
            .iter()
            .filter_map(|t| Some((t, v2::Patch::read(t).ok()?)))
            .collect();
        let sources: Arc<[_]> = patches
            .iter()
            .map(|(t, _)| (t.id(), t.name().to_owned()))
            .collect();
        let destinations: Arc<[_]> = patches
            .iter()
            .filter(|(_, p)| p.role != v2::Role::Track)
            .map(|(t, _)| (t.id(), t.name().to_owned()))
            .collect();
        patches
            .into_iter()
            .map(|(t, p)| Strip {
                revision,
                track: t.id(),
                output: p.output,
                sends: p
                    .sends
                    .iter()
                    .map(|s| SendSlot {
                        target: s.target,
                        db: s.db,
                        pre: s.tap == v2::Tap::PreFader,
                    })
                    .collect(),
                duck: Duck {
                    source: p.duck_from,
                    amount_db: p.duck.amount_db,
                    attack_ms: p.duck.attack_ms,
                    release_ms: p.duck.release_ms,
                    muted_trigger: p.duck.key_tap == v2::Tap::PreFader,
                },
                keys: t
                    .devices()
                    .iter()
                    .filter_map(|d| match d.kind() {
                        DeviceKind::Builtin(kind) if rizz_dsp::key::supports_key(*kind) => Some((
                            d.id(),
                            p.device_keys
                                .iter()
                                .find(|k| k.device == d.id())
                                .map(|k| k.source),
                        )),
                        _ => None,
                    })
                    .collect(),
                sources: sources.clone(),
                destinations: destinations.clone(),
            })
            .collect()
    }

    fn editable_route_track(&self, id: TrackId) -> Result<usize> {
        let doc = self.project();
        let index = doc
            .tracks()
            .iter()
            .position(|t| t.id() == id)
            .context("Channel no longer exists")?;
        let track = &doc.tracks()[index];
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
        Ok(index)
    }

    /// Apply one semantic mixer intent. The projection and intent are checked
    /// against the same live revision immediately before merging, so undo,
    /// redo or any unrelated document edit makes a stale control inert.
    pub fn apply_mixer_intent(&mut self, intent: Intent) -> Result<()> {
        ensure!(
            self.document_revision() == intent.revision
                && self
                    .mixer_strips()
                    .iter()
                    .any(|s| s.track == intent.track && s.accepts(intent)),
            "Routing changed; reopen the mixer controls and retry"
        );
        if let Action::Add(kind) = intent.action {
            return self.add_return(kind).map(drop);
        }
        let id = intent.track;
        let index = self.editable_route_track(id)?;
        let doc = self.project().clone();
        let track = &doc.tracks()[index];
        let mut p = v2::Patch::read(track).map_err(Error::msg)?;
        let tap = |pre| {
            if pre {
                v2::Tap::PreFader
            } else {
                v2::Tap::PostFader
            }
        };
        let label = match intent.action {
            Action::Add(_) => unreachable!("add returns before patch merge"),
            Action::Send { index, value } => {
                if let Some(s) = value {
                    let send = v2::Send {
                        target: s.target,
                        db: s.db,
                        tap: tap(s.pre),
                    };
                    if index == p.sends.len() {
                        p.sends.push(send);
                    } else {
                        ensure!(index < p.sends.len(), "Send no longer exists");
                        p.sends[index] = send;
                    }
                } else {
                    ensure!(index < p.sends.len(), "Send no longer exists");
                    let removed = p.sends.remove(index);
                    if p.sends.is_empty() {
                        p.idle_send_db = removed.db.min(0.);
                    }
                }
                "Edit Send"
            }
            Action::Duck(d) => {
                p.duck_from = d.source;
                p.duck.amount_db = d.amount_db;
                p.duck.attack_ms = d.attack_ms;
                p.duck.release_ms = d.release_ms;
                p.duck.key_tap = tap(d.muted_trigger);
                "Edit Duck"
            }
            Action::Key { device, source } => {
                if let Some(source) = source {
                    if let Some(k) = p.device_keys.iter_mut().find(|k| k.device == device) {
                        k.source = source;
                    } else {
                        p.device_keys.push(v2::DeviceKey {
                            device,
                            source,
                            tap: v2::Tap::PostFader,
                        });
                    }
                } else {
                    p.device_keys.retain(|k| k.device != device);
                }
                "Edit Device Key"
            }
        };
        let mut tracks = doc.tracks().to_vec();
        tracks[index] = p.apply(track).map_err(Error::msg)?.into();
        let next = doc.as_ref().clone().with_tracks(tracks);
        self.commit_routing(label, next)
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
        let bus = v2::Patch {
            role: match role {
                Role::Track => unreachable!("track role rejected above"),
                Role::Group => v2::Role::Group,
                Role::Echo => v2::Role::Echo,
                Role::Room => v2::Role::Room,
            },
            ..Default::default()
        }
        .apply(&track)
        .map_err(Error::msg)?;
        let next = self.project().as_ref().clone().with_track(bus.into());
        self.commit_routing(&format!("Add {base}"), next)?;
        Ok(id)
    }

    /// Add a modern return. Reverb and delay returns are dry Role::Return
    /// buses whose first insert is explicitly 100% wet; classic Echo/Room
    /// roles remain available only through the legacy Mix Map buttons.
    pub fn add_return(&mut self, kind: ReturnKind) -> Result<TrackId> {
        let (base, role, color, effect) = match kind {
            ReturnKind::Reverb => (
                "Reverb",
                v2::Role::Return,
                Rgb::new(104, 177, 238),
                Some(BuiltinKind::Reverb),
            ),
            ReturnKind::Delay => (
                "Delay",
                v2::Role::Return,
                Rgb::new(183, 151, 246),
                Some(BuiltinKind::Delay),
            ),
            ReturnKind::Empty => ("Return", v2::Role::Return, Rgb::new(150, 164, 178), None),
            ReturnKind::Group => ("Group", v2::Role::Group, Rgb::new(84, 196, 180), None),
        };
        let names: std::collections::HashSet<_> =
            self.project().tracks().iter().map(|t| t.name()).collect();
        let mut number = 1;
        while names.contains(format!("{base} {number}").as_str()) {
            number += 1;
        }
        let id = TrackId::new();
        let mut track = Track::new(id, format!("{base} {number}"), color);
        if let Some(effect) = effect {
            let device = DeviceSlot::new(rizz_core::DeviceId::new(), DeviceKind::Builtin(effect))
                .with_params(ParamValues::new().with("mix", 100.0));
            track = track.with_devices(vec![Arc::new(device)]);
        }
        let patch = v2::Patch {
            role,
            ..Default::default()
        };
        let track = patch.apply(&track).map_err(Error::msg)?;
        let next = self.project().as_ref().clone().with_track(track.into());
        self.commit_routing(&format!("Add {base}"), next)?;
        Ok(id)
    }

    fn change_route(
        &mut self,
        id: TrackId,
        target: Option<TrackId>,
        change: impl FnOnce(&mut v2::Patch),
    ) -> Result<()> {
        let doc = self.project().clone();
        let index = self.editable_route_track(id)?;
        let track = &doc.tracks()[index];
        // The compiler tolerates dangling links in imported projects. Never
        // create one, but allow repairing them individually.
        if let Some(dest) = target {
            ensure!(doc.track(dest).is_some(), "Routing target no longer exists");
        }
        // Routing follows the frozen source. Only mutate the requested edge;
        // keep extra sends, device keys, automation, card position and
        // unrelated passthrough intact.
        let old = v2::Patch::read(track).map_err(Error::msg)?;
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
        // This is the legacy Mix Map editor: keep its v1 range even though
        // routing v2 strip rows may raise a send to +6 dB.
        ensure!((-60.0..=0.).contains(&db), "Unsupported routing settings");
        self.change_route(id, send, |p| {
            match (p.sends.first_mut(), send) {
                (Some(existing), Some(target)) => {
                    existing.target = target;
                    existing.db = db;
                }
                (None, Some(target)) => {
                    p.sends.push(v2::Send {
                        target,
                        db,
                        tap: v2::Tap::PostFader,
                    });
                    // The unassigned v1 knob moved into slot zero. Its parked
                    // value returns to the default rather than acting as an
                    // independent hidden control.
                    p.idle_send_db = -12.;
                }
                (Some(_), None) => {
                    let removed = p.sends.remove(0);
                    if p.sends.is_empty() {
                        p.idle_send_db = removed.db.min(0.);
                    }
                }
                (None, None) => p.idle_send_db = db,
            }
        })
    }

    pub fn set_mix_duck(&mut self, id: TrackId, source: Option<TrackId>, db: f32) -> Result<()> {
        self.change_route(id, source, |p| {
            p.duck_from = source;
            p.duck.amount_db = db;
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::Passthrough;
    use rizz_engine::mix::Point;
    use std::{fs, path::PathBuf};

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
        let original_json = track.passthrough().as_json().unwrap().to_owned();
        let doc = c.project().as_ref().clone().with_tracks(vec![track.into()]);
        c.commit_routing("Fixture", doc)?;
        let room = c.add_mix_bus(Role::Room)?;
        assert!(c.undo()?);
        assert!(c.project().track(room).is_none());
        assert!(c.redo()?);
        c.set_mix_send(id, Some(room), -12.)?;
        let mut reopened = DocumentController::open(c.save_copy()?, true)?;
        let read = |ctl: &DocumentController| {
            map_fields(&v2::Patch::read(ctl.project().track(id).unwrap()).unwrap())
        };
        assert_eq!(read(&reopened).send, Some(room));
        reopened.set_mix_send(id, None, -12.)?;
        let saved = DocumentController::open(reopened.save_copy()?, true)?;
        assert_eq!(read(&saved), original);
        assert_eq!(
            saved.project().track(id).unwrap().passthrough().as_json(),
            Some(original_json.as_str()),
            "v1 connect/disconnect must be bit-exact"
        );
        assert_eq!(
            saved.extensions().tracks[&id]["future"],
            serde_json::json!({"values":[1,"keep"]})
        );
        Ok(())
    }

    #[test]
    fn document_revision_advances_on_push_undo_and_redo() -> Result<()> {
        let (_dir, mut c, id) = song()?;
        let group = c.add_mix_bus(Role::Group)?;
        let initial = c.document_revision();
        c.set_mix_output(id, Some(group))?;
        let pushed = c.document_revision();
        assert!(pushed > initial);
        assert!(c.undo()?);
        let undone = c.document_revision();
        assert!(undone > pushed);
        assert!(c.redo()?);
        assert!(c.document_revision() > undone);
        Ok(())
    }

    #[test]
    fn strip_projection_and_intent_staleness_cover_v2_routes() -> Result<()> {
        let (_dir, mut c, id) = song()?;
        let room = c.add_return(ReturnKind::Reverb)?;
        let empty = c.add_return(ReturnKind::Empty)?;
        let strips = c.mixer_strips();
        let owner = strips.iter().find(|s| s.track == id).unwrap();
        assert_eq!(owner.revision, c.document_revision());
        assert!(owner.visible(false) <= 2);
        assert!(owner.visible(true) <= 8);
        assert!(owner.destinations.iter().any(|(target, _)| *target == room));
        let first = owner
            .intent(Action::Send {
                index: 0,
                value: Some(SendSlot {
                    target: room,
                    db: -9.,
                    pre: true,
                }),
            })
            .unwrap();
        c.apply_mixer_intent(first)?;
        assert!(c.apply_mixer_intent(first).is_err());
        let strips = c.mixer_strips();
        let owner = strips.iter().find(|s| s.track == id).unwrap();
        assert_eq!(owner.sends.len(), 1);
        assert!(owner.sends[0].pre);
        let second = owner
            .intent(Action::Send {
                index: 1,
                value: Some(SendSlot {
                    target: empty,
                    db: 2.,
                    pre: false,
                }),
            })
            .unwrap();
        c.apply_mixer_intent(second)?;
        let patch = v2::Patch::read(c.project().track(id).unwrap()).map_err(Error::msg)?;
        assert_eq!(patch.sends.len(), 2);
        assert_eq!(patch.sends[0].tap, v2::Tap::PreFader);
        assert_eq!(patch.sends[1].db, 2.);
        assert!(c.undo()?);
        assert!(c.apply_mixer_intent(second).is_err());
        Ok(())
    }

    #[test]
    fn duck_intent_commits_whole_detector_state_as_one_undo_step() -> Result<()> {
        let (_dir, mut c, id) = song()?;
        let source = c.project().tracks()[0].id();
        let room = c.add_return(ReturnKind::Empty)?;
        let strips = c.mixer_strips();
        let owner = strips.iter().find(|s| s.track == source).unwrap();
        let duck = Duck {
            source: Some(room),
            amount_db: 14.,
            attack_ms: 8.,
            release_ms: 320.,
            muted_trigger: true,
        };
        let intent = owner.intent(Action::Duck(duck)).unwrap();
        let before_undo = c.undo_stack().undo_len();
        c.apply_mixer_intent(intent)?;
        assert_eq!(c.undo_stack().undo_len(), before_undo + 1);
        let patch = v2::Patch::read(c.project().track(id).unwrap()).map_err(Error::msg)?;
        assert_eq!(patch.duck_from, Some(room));
        assert_eq!(patch.duck.amount_db, 14.);
        assert_eq!(patch.duck.attack_ms, 8.);
        assert_eq!(patch.duck.release_ms, 320.);
        assert_eq!(patch.duck.key_tap, v2::Tap::PreFader);
        assert!(c.undo()?);
        let patch = v2::Patch::read(c.project().track(id).unwrap()).map_err(Error::msg)?;
        assert_eq!(patch.duck_from, None);
        assert_eq!(patch.duck, v2::Duck::default());
        Ok(())
    }

    #[test]
    fn modern_returns_are_dry_buses_with_explicit_wet_inserts() -> Result<()> {
        let (_dir, mut c, _id) = song()?;
        for (kind, effect, devices) in [
            (ReturnKind::Reverb, Some(BuiltinKind::Reverb), 1),
            (ReturnKind::Delay, Some(BuiltinKind::Delay), 1),
            (ReturnKind::Empty, None, 0),
        ] {
            let id = c.add_return(kind)?;
            let track = c.project().track(id).unwrap();
            let patch = v2::Patch::read(track).map_err(Error::msg)?;
            assert_eq!(patch.role, v2::Role::Return);
            assert_eq!(track.devices().len(), devices);
            if let Some(effect) = effect {
                let device = track.devices()[0].as_ref();
                assert_eq!(device.kind(), &DeviceKind::Builtin(effect));
                assert_eq!(device.params().get("mix"), Some(100.));
            }
        }
        let group = c.add_return(ReturnKind::Group)?;
        let patch = v2::Patch::read(c.project().track(group).unwrap()).map_err(Error::msg)?;
        assert_eq!(patch.role, v2::Role::Group);
        assert!(c.project().track(group).unwrap().devices().is_empty());
        Ok(())
    }
}
