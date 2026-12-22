//! Offline native-key journeys. No scanner, installed module or audio device.
use super::*;
use rizz_core::{Passthrough, Rgb, Track};
use rizz_engine::{
    automation::{Lane, Lanes, Parameter, Point, Shape},
    mix::v2::{DeviceKey, Patch, Tap},
};
use rizzdaw_cli::Staging;

const CLASS: &str = "vst3:0123456789abcdef0123456789abcdef";

#[derive(Clone, Copy)]
struct Insert {
    owner: TrackId,
    device: DeviceId,
    instance: Id,
    source: TrackId,
}

impl Insert {
    fn track(self, automated: bool) -> Result<Track> {
        let slot = DeviceSlot::new(
            self.device,
            DeviceKind::Clap {
                plugin_id: CLASS.into(),
                plugin_name: "Unavailable detector".into(),
                instance: self.instance,
                state: Some(Blob::new(vec![0, 7, 255, 2])),
            },
        );
        let track = Track::new(self.owner, "Return", Rgb::new(12, 32, 45))
            .with_devices(vec![slot.into()])
            .with_passthrough(Passthrough::from_json(
                r#"{"future":{"id":9007199254740993}}"#,
            ));
        let mut patch = Patch::default();
        patch.device_keys.push(DeviceKey {
            device: self.device,
            source: self.source,
            tap: Tap::PreFader,
        });
        let track = patch.apply(&track).map_err(anyhow::Error::msg)?;
        if !automated {
            return Ok(track);
        }
        let mut bank = Lanes::default();
        bank.lanes.push(Lane {
            device: self.device,
            parameter: Parameter::Plugin {
                plugin_id: CLASS.into(),
                id: 1,
            },
            points: vec![Point {
                tick: 120,
                value: 0.375,
                shape: Shape::Step,
            }],
        });
        let data = bank.apply(&track).map_err(anyhow::Error::msg)?;
        Ok(track.with_passthrough(data))
    }

    fn disconnect(self, ctl: &mut Controller, revision: u64) -> Result<()> {
        ctl.set_effect_key(
            revision,
            self.owner,
            self.device,
            self.instance,
            None,
            Tap::PostFader,
        )
    }

    fn assert_key(self, doc: &Document, connected: bool) {
        let track = doc.track(self.owner).unwrap();
        let keys = Patch::read(track).unwrap().device_keys;
        if connected {
            assert_eq!(
                keys,
                [DeviceKey {
                    device: self.device,
                    source: self.source,
                    tap: Tap::PreFader
                }]
            );
        } else {
            assert!(keys.is_empty());
        }
    }
}

fn session(root: &Staging) -> Result<(Controller, Insert, Insert)> {
    let path = Controller::create(&root.path().join("Base.rizz"))?;
    let base = Controller::open(path, true)?;
    let mut tracks = base.project().tracks().to_vec();
    // Repeated track names and class IDs are intentional. Only UUIDs bind.
    tracks.push(Track::new(TrackId::new(), "Audio 1", Rgb::new(1, 2, 3)).into());
    let make = |source| Insert {
        owner: TrackId::new(),
        device: DeviceId::new(),
        instance: Id::new(),
        source,
    };
    let a = make(tracks[0].id());
    let b = make(tracks[1].id());
    tracks.push(a.track(true)?.into());
    tracks.push(b.track(false)?.into());
    let doc = base.project().as_ref().clone().with_tracks(tracks);
    let saved = project::publish(
        base.source(),
        &root.path().join("Keys.rizz"),
        &doc,
        base.extensions(),
    )?;
    Ok((Controller::open_preserving(&saved, true)?, a, b))
}

// Yesterday's approved module is absent from today's empty scan. There is no
// actual module at this path and nothing to execute, even on a failing test.
fn expired() -> Grant {
    Grant {
        plugin: CLASS.into(),
        instrument: false,
        key: FileKey {
            path: PathBuf::from("missing.vst3"),
            size: 1,
            mtime_ns: 1,
        },
    }
}

#[test]
fn unrelated_rebuild_cannot_retire_a_dirty_keyed_processor() -> Result<()> {
    let root = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, a, b) = session(&root)?;
    let before = ctl.project().clone();
    let revision = ctl.document_revision();
    let plan = ctl.audio.plan.clone();
    // Reproduce the rack state after one poll reports both an editor change
    // and a restart. No native checkout is needed to exercise retirement.
    let kind = before.track(a.owner).unwrap().devices()[0].kind().clone();
    let rack = &mut ctl.audio.plugins;
    rack.loaded.insert(a.instance, kind);
    rack.dirty.insert(a.instance, std::time::Instant::now());
    rack.restart.insert(a.instance);
    let projection = rack.transition(&before).context("Missing restart plan")?;
    a.assert_key(&projection, false);
    b.assert_key(&projection, true);

    let error = ctl.set_mute(b.owner, true).unwrap_err();
    assert!(error.to_string().contains("before retiring"), "{error}");
    assert!(Arc::ptr_eq(ctl.project(), &before));
    assert!(Arc::ptr_eq(&ctl.audio.plan, &plan));
    assert_eq!(ctl.document_revision(), revision);
    assert!(ctl.plugin_live(a.instance));
    assert!(ctl.audio.plugins.dirty.contains_key(&a.instance));
    assert!(ctl.audio.plugins.restart.contains(&a.instance));
    assert!(!ctl.audio.plugins.retiring.contains(&a.instance));
    assert!(ctl.save_copy().is_err());

    // Once capture has cleared the pending edit, the same rebuild can retire
    // the old processor without removing the saved slot, lane or routing.
    // An empty registry supplies a host placeholder with the unchanged blob.
    // Exercise the real capture path rather than clearing the guard by hand.
    assert!(matches!(
        ctl.audio.plugins.host.restore_instance(
            CLASS,
            "Unavailable detector",
            a.instance,
            Some(&[0, 7, 255, 2]),
        ),
        RestoreOutcome::Missing(_)
    ));
    ctl.commit_plugin_changes()?;
    assert!(!ctl.plugin_changes_pending());
    assert!(Arc::ptr_eq(ctl.project(), &before));
    ctl.set_mute(b.owner, true)?;
    assert!(ctl.audio.plugins.retiring.contains(&a.instance));
    assert_eq!(ctl.project().track(a.owner), before.track(a.owner));
    assert_eq!(ctl.audio.plan.device_available(a.device), None);
    assert!(ctl.poll_plugins().is_some());
    assert_eq!(ctl.audio.plan.device_available(a.device), Some(false));
    a.assert_key(ctl.project(), true);
    b.assert_key(ctl.project(), true);
    Ok(())
}

#[test]
fn poll_and_forced_save_capture_changed_state_before_keyed_restart() -> Result<()> {
    use std::time::{Duration, Instant};

    for forced in [false, true] {
        let root = Staging::new(&std::env::temp_dir())?;
        let (mut ctl, a, b) = session(&root)?;
        let original = ctl.project().clone();
        let depth = ctl.undo_stack().undo_len();
        let changed = [42, 0, 9, 255];
        let rack = &mut ctl.audio.plugins;
        // The service's missing placeholder returns these bytes through
        // capture_state. No scanner or external module participates.
        assert!(matches!(
            rack.host
                .restore_instance(CLASS, "Detector", a.instance, Some(&changed)),
            RestoreOutcome::Missing(_)
        ));
        let kind = original.track(a.owner).unwrap().devices()[0].kind().clone();
        rack.loaded.insert(a.instance, kind);
        rack.restart.insert(a.instance);
        rack.dirty
            .insert(a.instance, Instant::now() - Duration::from_secs(1));
        let path = root.path().join("Captured.rizz");
        if forced {
            // Save As forces capture but cannot publish during restart.
            assert!(ctl.save_as(&path).is_err());
            assert!(!path.exists());
            assert!(!ctl.plugin_changes_pending());
            assert!(ctl.plugin_live(a.instance));
        }
        assert!(ctl.poll_plugins().is_some());
        assert!(!ctl.plugin_changes_pending());
        assert!(ctl.audio.plugins.retiring.contains(&a.instance));
        assert_eq!(ctl.undo_stack().undo_len(), depth + 1);
        let captured = ctl.project().clone();
        let owner = captured.track(a.owner).unwrap();
        assert!(
            matches!(owner.devices()[0].kind(), DeviceKind::Clap { state: Some(blob), .. }
            if blob.as_bytes() == changed)
        );
        assert_eq!(
            Lanes::read(owner).unwrap(),
            Lanes::read(original.track(a.owner).unwrap()).unwrap()
        );
        a.assert_key(&captured, true);
        b.assert_key(&captured, true);
        assert!(ctl.poll_plugins().is_some());
        assert!(!ctl.needs_plugin_poll());
        assert!(Arc::ptr_eq(ctl.project(), &captured));
        ctl.save_as(&path)?;
        let reopened = Controller::open_preserving(&path, true)?;
        assert_eq!(reopened.project().tracks(), captured.tracks());
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(ctl.project(), &original));
    }
    Ok(())
}

#[test]
fn offline_clap_key_repair_and_removal_preserve_neighbor_and_history() -> Result<()> {
    use rizz_engine::mix::v2::ClapKeyBinding;
    let root = Staging::new(&std::env::temp_dir())?;
    let (base, a, b) = session(&root)?;
    let clap = Insert {
        owner: a.owner,
        device: DeviceId::new(),
        instance: Id::new(),
        source: b.source,
    };
    let binding = ClapKeyBinding {
        device: clap.device,
        instance: clap.instance,
        plugin_id: "org.rizzdaw.missing-detector".into(),
    };
    let mut tracks = base.project().tracks().to_vec();
    let owner = tracks.iter_mut().find(|t| t.id() == a.owner).unwrap();
    let mut chain = owner.devices().to_vec();
    chain.push(
        DeviceSlot::new(
            clap.device,
            DeviceKind::Clap {
                plugin_id: binding.plugin_id.clone(),
                plugin_name: "Unavailable CLAP detector".into(),
                instance: clap.instance,
                state: Some(Blob::new(vec![1, 4, 7])),
            },
        )
        .into(),
    );
    let neighbor = Patch::read(owner).unwrap();
    let mut patch = neighbor.clone();
    patch.clap_keys.push(binding);
    patch.device_keys.push(DeviceKey {
        device: clap.device,
        source: clap.source,
        tap: Tap::PostFader,
    });
    *owner = patch
        .apply(&owner.as_ref().clone().with_devices(chain))
        .map_err(anyhow::Error::msg)?
        .into();
    let doc = base.project().as_ref().clone().with_tracks(tracks);
    let saved = project::publish(
        base.source(),
        &root.path().join("Keyed.rizz"),
        &doc,
        base.extensions(),
    )?;
    let mut ctl = Controller::open_preserving(&saved, true)?;
    let before = ctl.project().clone();
    let rev = ctl.document_revision();
    let stale = Insert {
        instance: a.instance,
        ..clap
    };
    assert!(stale.disconnect(&mut ctl, rev).is_err());
    assert!(
        ctl.set_effect_key(
            rev,
            clap.owner,
            clap.device,
            clap.instance,
            Some(a.source),
            Tap::PreFader
        )
        .is_err()
    );
    assert!(Arc::ptr_eq(&before, ctl.project()));
    clap.disconnect(&mut ctl, rev)?;
    let repaired = ctl.project().clone();
    let track = repaired.track(a.owner).unwrap();
    assert_eq!(Patch::read(track).unwrap(), neighbor);
    assert_eq!(track.devices(), before.track(a.owner).unwrap().devices());
    assert!(ctl.undo()?);
    assert_eq!(
        Patch::read(ctl.project().track(a.owner).unwrap()).unwrap(),
        patch
    );
    assert!(clap.disconnect(&mut ctl, rev).is_err());
    assert!(ctl.redo()?);
    let reopened = Controller::open_preserving(&ctl.save_copy()?, true)?;
    assert_eq!(reopened.project().tracks(), repaired.tracks());
    assert!(ctl.undo()?);
    ctl.change_effect(DeviceTarget::Track(a.owner), clap.device, None)?;
    let removed = ctl.project().track(a.owner).unwrap();
    assert_eq!(Patch::read(removed).unwrap(), neighbor);
    assert_eq!(
        removed.devices(),
        base.project().track(a.owner).unwrap().devices()
    );
    assert!(ctl.undo()?);
    assert_eq!(ctl.project().tracks(), before.tracks());
    Ok(())
}

#[test]
fn missing_clap_effect_does_not_block_undo_or_neighboring_key_repair() -> Result<()> {
    let root = Staging::new(&std::env::temp_dir())?;
    let (base, a, b) = session(&root)?;
    let device = DeviceId::new();
    let instance = Id::new();
    let plugin = "org.rizzdaw.missing-effect";
    let effect = DeviceSlot::new(
        device,
        DeviceKind::Clap {
            plugin_id: plugin.into(),
            plugin_name: "Missing CLAP effect".into(),
            instance,
            state: Some(Blob::new(vec![7, 0, 9, 255])),
        },
    );
    let mut tracks = base.project().tracks().to_vec();
    let owner = tracks.iter_mut().find(|t| t.id() == a.owner).unwrap();
    let mut chain = owner.devices().to_vec();
    chain.push(effect.into());
    *owner = owner.as_ref().clone().with_devices(chain).into();
    let doc = base.project().as_ref().clone().with_tracks(tracks);
    let path = project::publish(
        base.source(),
        &root.path().join("Mixed.rizz"),
        &doc,
        base.extensions(),
    )?;
    let mut ctl = Controller::open_preserving(&path, true)?;
    let original = ctl.project().clone();
    ctl.change_effect(DeviceTarget::Track(a.owner), device, None)?;
    // The effect was approved before removal, but its module has since
    // disappeared. An empty cache makes the restore fail before any load.
    let mut grant = expired();
    grant.plugin = plugin.into();
    grant.key.path = PathBuf::from("missing.clap");
    ctl.audio.plugins.approve(instance, grant)?;
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(ctl.project(), &original));
    assert!(!ctl.audio.plugins.grants.contains_key(&instance));
    assert_eq!(ctl.audio.plan.device_available(device), Some(false));
    assert!(ctl.activate_effect(device).is_err());
    assert_eq!(ctl.offline_inserts(), 3);
    let revision = ctl.document_revision();
    a.disconnect(&mut ctl, revision)?;
    a.assert_key(ctl.project(), false);
    b.assert_key(ctl.project(), true);
    let saved = Controller::open_preserving(&ctl.save_copy()?, true)?;
    let old = original.track(a.owner).unwrap();
    let new = saved.project().track(a.owner).unwrap();
    assert_eq!(new.devices(), old.devices());
    assert_eq!(Lanes::read(new).unwrap(), Lanes::read(old).unwrap());
    assert_eq!(saved.offline_inserts(), 3);
    a.assert_key(saved.project(), false);
    b.assert_key(saved.project(), true);
    Ok(())
}

#[test]
fn retirement_is_per_instance_and_failed_rebind_does_not_block_repair() -> Result<()> {
    let root = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, a, b) = session(&root)?;
    let before = ctl.project().clone();
    let rev = ctl.document_revision();
    let rack = &mut ctl.audio.plugins;
    rack.approve(a.instance, expired())?;
    rack.release(a.instance);
    let projection = rack
        .transition(&before)
        .context("Missing retirement plan")?;
    a.assert_key(&projection, false);
    b.assert_key(&projection, true);
    assert!(projection.track(a.owner).unwrap().devices().is_empty());
    assert_eq!(projection.track(b.owner), before.track(b.owner));
    a.assert_key(&before, true);
    // Poll retires the old checkout; the missing module must not leave a
    // poisoned grant that blocks every subsequent recompile.
    let notice = ctl.poll_plugins().context("No retirement result")?;
    assert!(notice.contains("activate again"), "{notice}");
    assert!(!ctl.audio.plugins.grants.contains_key(&a.instance));
    assert!(!ctl.audio.plugins.retiring.contains(&a.instance));
    assert_eq!(ctl.document_revision(), rev);
    assert!(Arc::ptr_eq(ctl.project(), &before));
    assert_eq!(ctl.offline_inserts(), 2);
    assert!(
        ctl.set_effect_key(
            rev,
            a.owner,
            a.device,
            a.instance,
            Some(b.source),
            Tap::PostFader
        )
        .is_err()
    );
    assert!(
        Insert {
            instance: b.instance,
            ..a
        }
        .disconnect(&mut ctl, rev)
        .is_err()
    );
    assert!(
        Insert {
            owner: b.owner,
            ..a
        }
        .disconnect(&mut ctl, rev)
        .is_err()
    );
    let depth = ctl.undo_stack().undo_len();
    a.disconnect(&mut ctl, rev)?;
    let repaired = ctl.project().clone();
    assert_eq!(ctl.undo_stack().undo_len(), depth + 1);
    a.assert_key(&repaired, false);
    b.assert_key(&repaired, true);
    assert_eq!(before.track(b.owner), repaired.track(b.owner));
    let old = before.track(a.owner).unwrap();
    let new = repaired.track(a.owner).unwrap();
    assert_eq!(old.devices(), new.devices());
    assert_eq!(Lanes::read(old).unwrap(), Lanes::read(new).unwrap());
    assert!(
        new.passthrough()
            .as_json()
            .unwrap()
            .contains("9007199254740993")
    );
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(ctl.project(), &before));
    assert!(b.disconnect(&mut ctl, rev).is_err());
    assert!(ctl.redo()?);
    assert!(Arc::ptr_eq(ctl.project(), &repaired));
    let reopened = Controller::open_preserving(&ctl.save_copy()?, true)?;
    assert_eq!(reopened.project().tracks(), repaired.tracks());
    assert_eq!(reopened.offline_inserts(), 2);
    Ok(())
}

#[test]
fn repair_during_retirement_saves_the_document_and_poll_obeys_latest_redo() -> Result<()> {
    let root = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, a, b) = session(&root)?;
    let rev = ctl.document_revision();
    for slot in [a, b] {
        ctl.audio.plugins.approve(slot.instance, expired())?;
        ctl.audio.plugins.release(slot.instance);
    }
    b.disconnect(&mut ctl, rev)?;
    let repaired = ctl.project().clone();
    // Both processors are absent from the transient graph, but both saved
    // slots and A's key must still be visible to save, history and reopen.
    assert_eq!(ctl.audio.plan.device_available(a.device), None);
    assert_eq!(ctl.audio.plan.device_available(b.device), None);
    let saved = ctl.save_copy()?;
    assert!(ctl.undo()?);
    b.assert_key(ctl.project(), true);
    assert!(ctl.redo()?);
    let latest = ctl.document_revision();
    assert!(ctl.poll_plugins().is_some());
    assert!(Arc::ptr_eq(ctl.project(), &repaired));
    assert_eq!(ctl.document_revision(), latest);
    assert_eq!(ctl.audio.plan.device_available(a.device), Some(false));
    assert_eq!(ctl.audio.plan.device_available(b.device), Some(false));
    assert_eq!(
        ctl.audio.plan.device_key_peak(a.device).map(|p| p.0),
        Some(a.source)
    );
    assert!(ctl.audio.plan.device_key_peak(b.device).is_none());
    assert!(!ctl.needs_plugin_poll());
    let reopened = Controller::open_preserving(&saved, true)?;
    a.assert_key(reopened.project(), true);
    b.assert_key(reopened.project(), false);
    assert_eq!(reopened.project().tracks(), repaired.tracks());
    Ok(())
}

#[test]
fn keyed_removal_redo_and_missing_module_undo_preserve_other_inserts() -> Result<()> {
    let root = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, a, b) = session(&root)?;
    let remove =
        |ctl: &mut Controller| ctl.change_effect(DeviceTarget::Track(b.owner), b.device, None);
    ctl.set_track_locked(b.owner, true)?;
    let locked = ctl.project().clone();
    assert!(remove(&mut ctl).is_err());
    assert!(Arc::ptr_eq(&locked, ctl.project()));
    assert!(ctl.undo()?);
    let before = ctl.project().clone();
    let rev = ctl.document_revision();
    ctl.begin_gesture("Other control");
    assert!(remove(&mut ctl).is_err());
    ctl.end_gesture();
    assert!(Arc::ptr_eq(&before, ctl.project()));
    let depth = ctl.undo_stack().undo_len();
    remove(&mut ctl)?;
    let removed = ctl.project().clone();
    assert_eq!(ctl.undo_stack().undo_len(), depth + 1);
    assert!(removed.track(b.owner).unwrap().devices().is_empty());
    b.assert_key(&removed, false);
    a.assert_key(&removed, true);
    ctl.audio.plugins.approve(b.instance, expired())?;
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(ctl.project(), &before));
    b.assert_key(ctl.project(), true);
    assert!(b.disconnect(&mut ctl, rev).is_err());
    assert!(ctl.activate_effect(b.device).is_err());
    assert!(ctl.redo()?);
    assert!(Arc::ptr_eq(ctl.project(), &removed));
    let reopened = Controller::open_preserving(&ctl.save_copy()?, true)?;
    assert_eq!(reopened.project().tracks(), removed.tracks());
    assert_eq!(reopened.offline_inserts(), 1);
    Ok(())
}
