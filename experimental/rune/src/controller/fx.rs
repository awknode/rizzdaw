//! Built-in inserts. Resolve the owner again at edit time; a stale selection must
//! never move a device between chains or bypass a frozen track's lock.

use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use rizz_core::edit::{DeviceTarget, EditCommand};
use rizz_core::params::find_param;
use rizz_core::{BuiltinKind, DeviceId, DeviceKind, DeviceSlot, Document};
use rizz_dsp::builtin_params;
use rizz_engine::{automation::Lanes, freeze};

use super::DocumentController;

impl DocumentController {
    pub(super) fn editable_chain(&self, target: DeviceTarget) -> Result<&[Arc<DeviceSlot>]> {
        match target {
            DeviceTarget::Master => Ok(self.project().master().devices()),
            DeviceTarget::Track(id) => {
                let track = self.project().track(id).context("Track no longer exists")?;
                freeze::ensure_editable(track).map_err(anyhow::Error::msg)?;
                Ok(track.devices())
            }
        }
    }

    fn builtin_slot(
        &self,
        target: DeviceTarget,
        device: DeviceId,
    ) -> Result<(usize, &DeviceSlot, BuiltinKind)> {
        let (index, slot) = self
            .editable_chain(target)?
            .iter()
            .enumerate()
            .find(|(_, slot)| slot.id() == device)
            .context("Device not found in this chain")?;
        let DeviceKind::Builtin(kind) = slot.kind() else {
            bail!("External devices are read-only");
        };
        Ok((index, slot, *kind))
    }

    pub fn insert_builtin(
        &mut self,
        target: DeviceTarget,
        index: usize,
        kind: BuiltinKind,
    ) -> Result<DeviceId> {
        self.editable_chain(target)?;
        let id = DeviceId::new();
        self.edit(EditCommand::AddDevice {
            target,
            index,
            id,
            kind: DeviceKind::Builtin(kind),
        })?;
        Ok(id)
    }

    /// `index` is the final position within the same chain.
    pub fn move_builtin(
        &mut self,
        target: DeviceTarget,
        device: DeviceId,
        index: usize,
    ) -> Result<()> {
        let (old, ..) = self.builtin_slot(target, device)?;
        if index == old {
            return self.audio.ensure_ready();
        }
        self.edit(EditCommand::MoveDevice {
            device,
            target,
            index,
        })
    }

    pub fn remove_builtin(&mut self, target: DeviceTarget, device: DeviceId) -> Result<()> {
        let (_, slot, kind) = self.builtin_slot(target, device)?;
        // Unknown fields belong to the slot, so deleting it would also drop
        // them at the next save. Unknown numeric keys may be in ParamValues.
        ensure!(
            slot.passthrough().is_empty()
                && slot
                    .params()
                    .iter()
                    .all(|(key, _)| find_param(builtin_params(kind), key).is_some()),
            "Device contains unrecognized data · bypass it instead"
        );
        // Master lanes can be stored on a track too. Never strand a lane.
        for track in self.project().tracks() {
            let automation = Lanes::read(track).map_err(anyhow::Error::msg)?;
            ensure!(
                !automation.lanes.iter().any(|lane| lane.device == device),
                "Device has automation · bypass it instead"
            );
        }
        self.edit(EditCommand::RemoveDevice { device })
    }

    pub fn set_builtin_enabled(
        &mut self,
        target: DeviceTarget,
        device: DeviceId,
        enabled: bool,
    ) -> Result<()> {
        let (_, slot, _) = self.builtin_slot(target, device)?;
        if slot.enabled() == enabled {
            return self.audio.ensure_ready();
        }
        self.edit(EditCommand::SetDeviceEnabled { device, enabled })
    }

    /// Roll back a live drag before `end_gesture`. Writing the default on
    /// cancellation would materialize an absent key and invalidate redo.
    pub fn cancel_builtin_drag(
        &mut self,
        start: &Arc<Document>,
        device: DeviceId,
        key: &str,
    ) -> Result<()> {
        if !self.history.in_gesture() || Arc::ptr_eq(start, self.project()) {
            return Ok(());
        }
        let previous = self
            .history
            .clone()
            .undo()
            .context("Gesture already ended")?;
        ensure!(Arc::ptr_eq(&previous, start), "Gesture changed during drag");
        let slot = previous
            .tracks()
            .iter()
            .flat_map(|t| t.devices())
            .chain(previous.master().devices())
            .find(|d| d.id() == device)
            .context("Device no longer present")?;
        let DeviceKind::Builtin(kind) = slot.kind() else {
            bail!("Expected built-in device");
        };
        let (_, desc) = find_param(builtin_params(*kind), key).context("Unknown parameter")?;
        let value = slot.params().get(key).unwrap_or(desc.default);
        if !self.audio.write_param(device, key, value) {
            self.audio.rebuild(&previous)?;
        }
        self.history.push("Cancel adjustment", previous);
        Ok(())
    }

    /// Plain descriptor units, including exact choice indices. Do not replace an
    /// uninterpreted token stored under a key this version happens to recognize.
    pub fn set_builtin_param(
        &mut self,
        target: DeviceTarget,
        device: DeviceId,
        key: &str,
        value: f32,
    ) -> Result<()> {
        let (_, slot, kind) = self.builtin_slot(target, device)?;
        let (_, desc) =
            find_param(builtin_params(kind), key).context("Unknown device parameter")?;
        ensure!(
            !self
                .extensions()
                .params
                .get(&device)
                .is_some_and(|raw| raw.contains_key(key)),
            "Unrecognized saved value · parameter is read-only"
        );
        ensure!(
            value.is_finite() && desc.clamp(value) == value,
            "Invalid value for {}",
            desc.name
        );
        if slot.params().get(key).unwrap_or(desc.default) == value {
            return self.audio.ensure_ready();
        }
        self.edit(EditCommand::SetParam {
            device,
            key: key.into(),
            value,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::{fs, path::PathBuf};

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn opaque_and_frozen_values_survive_chain_edits_and_reopen() -> Result<()> {
        let dir = Folder(std::env::temp_dir().join(format!("fx-{}", rizz_core::ProjectId::new())));
        fs::create_dir(&dir.0)?;
        let path = dir.0.join("test.rizz.json");
        let mut file: Value = serde_json::from_str(include_str!(
            "../../../../examples/afterglow/Afterglow.rizz.json"
        ))?;
        let project = &mut file["project"];
        project["tracks"] = json!([project["tracks"][0]]);
        project["media"] = json!([project["media"][0]]);
        project["tracks"][0]["clips"][0]["org.rizzdaw.freeze"] = json!({});
        let device = DeviceId::new();
        project["master"]["devices"] = json!([{
            "type": "builtin.filter", "enabled": true, "id": device.to_string(),
            "future": [1, 2], "params": {"mode": "future_mode", "extra": 9007199254740993_u64}
        }]);
        fs::write(
            dir.0.join("break.wav"),
            include_bytes!("../../../../examples/afterglow/break.wav"),
        )?;
        fs::write(&path, serde_json::to_vec(&file)?)?;
        let mut ctl = DocumentController::open(&path, true)?;
        let frozen = DeviceTarget::Track(ctl.project().tracks()[0].id());
        let master = DeviceTarget::Master;
        assert!(ctl.insert_builtin(frozen, 0, BuiltinKind::Filter).is_err());
        assert!(ctl.move_builtin(frozen, device, 0).is_err());
        assert!(ctl.remove_builtin(master, device).is_err());
        for (key, value) in [
            ("mode", 1.),
            ("extra", 1.),
            ("q", f32::NAN),
            ("freq_hz", 19.),
        ] {
            assert!(ctl.set_builtin_param(master, device, key, value).is_err());
        }
        assert!(!ctl.undo_stack().can_undo());
        let added = ctl.insert_builtin(master, 0, BuiltinKind::Filter)?;
        assert!(ctl.set_builtin_param(master, added, "mode", 1.5).is_err());
        ctl.set_builtin_param(master, added, "mode", 2.)?;
        ctl.set_builtin_enabled(master, device, false)?;
        ctl.move_builtin(master, device, 0)?;
        ctl.set_builtin_param(master, device, "freq_hz", 800.)?;
        let before = ctl.project().clone();
        ctl.remove_builtin(master, added)?;
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(ctl.project(), &before));
        ctl.set_builtin_param(master, device, "freq_hz", 800.)?;
        assert!(ctl.undo_stack().can_redo());
        let reopened = DocumentController::open(ctl.save_copy()?, true)?;
        assert_eq!(reopened.project().master(), before.master());
        assert_eq!(reopened.extensions().params, ctl.extensions().params);
        assert_eq!(reopened.extensions().devices, ctl.extensions().devices);
        Ok(())
    }
}
