//! Session-local external effects. Opening a project never loads native code.
use super::*;
use rizz_core::{
    DeviceId, DeviceKind, DeviceSlot, PluginInstanceId as Id, document::Blob, edit::DeviceTarget,
};
use rizz_plugin::{FileKey, PluginDescriptor, ScanCache};
use rizz_plugin_clap::host_service::{PluginHostEvent, PluginHostService, RestoreOutcome};
use std::collections::{HashMap, HashSet};

fn slots(doc: &Document) -> impl Iterator<Item = &DeviceSlot> {
    doc.tracks()
        .iter()
        .flat_map(|t| t.devices())
        .chain(doc.master().devices())
        .map(AsRef::as_ref)
}

pub(super) struct Rack {
    pub host: PluginHostService,
    // The user authorizes a particular instance from a particular scan,
    // never an arbitrary binary path embedded in a project.
    grants: HashMap<Id, (String, FileKey)>,
    loaded: HashSet<Id>,
}
impl Default for Rack {
    fn default() -> Self {
        Self {
            host: PluginHostService::new_with_clap(ScanCache::new()),
            grants: HashMap::new(),
            loaded: HashSet::new(),
        }
    }
}

fn check(cache: &ScanCache, id: &str) -> Result<FileKey> {
    let mut matches = cache.plugins().filter(|d| d.id == id);
    let desc = matches
        .next()
        .context("Scan the folder containing this effect first")?;
    ensure!(matches.next().is_none(), "Ambiguous plugin ID");
    ensure!(
        !desc.is_instrument && desc.is_effect && desc.is_supported(),
        "Requires a supported stereo effect"
    );
    let key = FileKey::from_file(&desc.path)?;
    ensure!(
        cache.lookup(&key).is_some_and(|entry| entry.is_current()),
        "Module changed; rescan first"
    );
    Ok(key)
}

impl Rack {
    pub fn prepare(&mut self, doc: &Document) -> Result<()> {
        for slot in slots(doc) {
            let DeviceKind::Clap {
                plugin_id,
                plugin_name,
                instance,
                state,
            } = slot.kind()
            else {
                continue;
            };
            let Some((approved, key)) = self.grants.get(instance) else {
                continue;
            };
            ensure!(approved == plugin_id, "Plugin identity changed");
            if self.loaded.contains(instance) {
                continue;
            }
            ensure!(
                &check(self.host.cache(), plugin_id)? == key,
                "Plugin module changed"
            );
            let outcome = self.host.restore_instance(
                plugin_id,
                plugin_name,
                *instance,
                state.as_ref().map(Blob::as_bytes),
            );
            if outcome != RestoreOutcome::Restored {
                self.host.remove_instance(*instance);
                anyhow::bail!("Could not restore {plugin_name}: {outcome:?}");
            }
            self.loaded.insert(*instance);
        }
        Ok(())
    }
    pub fn validate(&self, doc: &Document, plan: &rizz_engine::RenderPlan) -> Result<()> {
        for slot in slots(doc) {
            if let DeviceKind::Clap {
                instance,
                plugin_name,
                ..
            } = slot.kind()
                && self.loaded.contains(instance)
            {
                ensure!(
                    plan.device_available(slot.id()) == Some(true),
                    "Cannot activate {plugin_name}"
                );
            }
        }
        Ok(())
    }
    pub fn retire(&mut self, doc: &Document) {
        self.loaded.retain(|id| {
            if slots(doc).any(|d| matches!(d.kind(),DeviceKind::Clap{instance,..} if instance==id))
            {
                return true;
            }
            self.host.remove_instance(*id);
            false
        });
    }
}

impl DocumentController {
    pub fn plugin_cache(&self) -> &ScanCache {
        self.audio.plugins.host.cache()
    }
    pub fn adopt_scan(&mut self, cache: ScanCache) {
        self.audio.plugins.host.adopt_cache(cache);
    }
    pub fn catalog(&self) -> Vec<&PluginDescriptor> {
        self.plugin_cache().plugins().collect()
    }
    pub fn plugin_live(&self, id: Id) -> bool {
        self.audio.plugins.loaded.contains(&id)
    }
    pub fn offline_inserts(&self) -> usize {
        slots(self.project()).filter(|s|matches!(s.kind(),DeviceKind::Clap{instance,..} if !self.plugin_live(*instance))).count()
    }
    pub fn poll_plugins(&mut self) -> Option<String> {
        let mut notice = None;
        for event in self.audio.plugins.host.poll() {
            if matches!(
                event,
                PluginHostEvent::RestartRequested { .. } | PluginHostEvent::LatencyChanged { .. }
            ) {
                notice =
                    Some("Effect configuration changed. Save and reopen before rendering.".into());
            }
        }
        notice
    }
    pub fn plugins_active(&self) -> bool {
        !self.audio.plugins.loaded.is_empty()
    }

    pub fn activate_effect(&mut self, id: DeviceId) -> Result<()> {
        let slot = slots(self.project())
            .find(|s| s.id() == id)
            .context("Select an effect")?;
        let DeviceKind::Clap {
            instance,
            plugin_id,
            ..
        } = slot.kind()
        else {
            anyhow::bail!("Not an external insert")
        };
        let instance = *instance;
        ensure!(!self.plugin_live(instance), "Already loaded");
        let grant = (plugin_id.clone(), check(self.plugin_cache(), plugin_id)?);
        self.audio.plugins.grants.insert(instance, grant);
        if let Err(err) = self.audio.rebuild(self.history.current()) {
            self.audio.plugins.grants.remove(&instance);
            self.audio.plugins.loaded.remove(&instance);
            self.audio.plugins.host.remove_instance(instance);
            return Err(err);
        }
        Ok(())
    }
    pub fn add_effect(&mut self, target: DeviceTarget, plugin_id: &str) -> Result<DeviceId> {
        let index = self.editable_chain(target)?.len();
        let key = check(self.plugin_cache(), plugin_id)?;
        let instance = self.audio.plugins.host.instantiate(plugin_id)?;
        let id = DeviceId::new();
        let result = (|| {
            let state = self
                .audio
                .plugins
                .host
                .capture_state(instance)?
                .context("No serializable plugin state")?;
            let plugin_name = self
                .audio
                .plugins
                .host
                .instance_name(instance)
                .context("Missing effect name")?;
            self.audio
                .plugins
                .grants
                .insert(instance, (plugin_id.to_owned(), key));
            self.audio.plugins.loaded.insert(instance);
            self.edit(EditCommand::AddDevice {
                target,
                index,
                id,
                kind: DeviceKind::Clap {
                    plugin_id: plugin_id.to_owned(),
                    plugin_name,
                    instance,
                    state: Some(Blob::new(state)),
                },
            })
        })();
        if let Err(err) = result {
            self.audio.plugins.grants.remove(&instance);
            self.audio.plugins.loaded.remove(&instance);
            self.audio.plugins.host.remove_instance(instance);
            return Err(err);
        }
        Ok(id)
    }
    pub fn change_effect(
        &mut self,
        target: DeviceTarget,
        id: DeviceId,
        enabled: Option<bool>,
    ) -> Result<()> {
        let device = self
            .editable_chain(target)?
            .iter()
            .find(|d| d.id() == id)
            .context("Missing insert")?;
        ensure!(
            matches!(device.kind(), DeviceKind::Clap { .. }),
            "Select an external effect"
        );
        if let Some(enabled) = enabled {
            return self.edit(EditCommand::SetDeviceEnabled {
                device: id,
                enabled,
            });
        }
        ensure!(
            device.passthrough().is_empty()
                && device.params().iter().next().is_none()
                && !self.extensions.params.contains_key(&id),
            "Opaque fields present; use bypass"
        );
        for track in self.project().tracks() {
            let lanes = rizz_engine::automation::Lanes::read(track).map_err(anyhow::Error::msg)?;
            ensure!(
                !lanes.lanes.iter().any(|l| l.device == id),
                "Effect has automation; use bypass"
            );
        }
        self.edit(EditCommand::RemoveDevice { device: id })
    }
    pub fn effect_params(
        &self,
        instance: Id,
    ) -> Result<Vec<rizz_plugin_clap::param_ui::GenericParam>> {
        Ok(self.audio.plugins.host.generic_params(instance)?)
    }

    pub(super) fn export_host(&self) -> Result<PluginHostService> {
        ensure!(
            self.offline_inserts() == 0,
            "Activate offline plugins before rendering"
        );
        let mut host = PluginHostService::new_with_clap(self.plugin_cache().clone());
        for slot in slots(self.project()) {
            if let DeviceKind::Clap {
                plugin_id,
                instance,
                ..
            } = slot.kind()
            {
                let (_, key) = self
                    .audio
                    .plugins
                    .grants
                    .get(instance)
                    .context("Effect authorization expired")?;
                ensure!(
                    &check(self.plugin_cache(), plugin_id)? == key,
                    "Effect module changed"
                );
            }
        }
        for report in host.restore_instances_from_document(self.project()) {
            ensure!(
                report.outcome == RestoreOutcome::Restored,
                "Effect restore failed: {:?}",
                report.outcome
            );
        }
        Ok(host)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_plugin::{CacheEntry, EntryStatus};
    use std::fs;
    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    #[ignore = "requires RIZZ_TEST_PLUGIN pointing to the built project-owned CLAP fixture"]
    fn approved_effect_survives_reopen_and_reactivation() -> Result<()> {
        let root = Dir(std::env::temp_dir().join(format!("rune-host-{}", Id::new())));
        fs::create_dir(&root.0)?;
        let path = root.0.join("effect.clap");
        fs::copy(
            std::env::var_os("RIZZ_TEST_PLUGIN").context("RIZZ_TEST_PLUGIN")?,
            &path,
        )?;
        let plugins = rizz_plugin_clap::scan_one(&path)?;
        let mut cache = ScanCache::new();
        cache.upsert(CacheEntry {
            key: FileKey::from_file(&path)?,
            status: EntryStatus::Ok { plugins },
        });
        let source = Controller::create(&root.0.join("Fixture.rizz"))?;
        let mut ctl = Controller::open(&source, true)?;
        let track = ctl.project().tracks()[0].id();
        ctl.import_audio(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow/break.wav"),
            track,
            0,
        )?;
        let target = DeviceTarget::Track(track);
        let plugin = "org.rizzdaw.test-plugin";
        assert!(ctl.add_effect(target, plugin).is_err());
        ctl.adopt_scan(cache.clone());
        let id = ctl.add_effect(target, plugin)?;
        let slot = ctl.project().tracks()[0].devices()[0].clone();
        let DeviceKind::Clap { instance, .. } = slot.kind() else {
            unreachable!()
        };
        assert!(ctl.plugin_live(*instance));
        assert!(!ctl.effect_params(*instance)?.is_empty());
        ctl.change_effect(target, id, Some(false))?;
        ctl.undo()?;
        assert!(ctl.project().tracks()[0].devices()[0].enabled());
        let saved = ctl.save_copy()?;
        drop(ctl);
        let mut ctl = Controller::open_preserving(&saved, true)?;
        assert_eq!(ctl.offline_inserts(), 1);
        assert!(ctl.activate_effect(id).is_err());
        assert!(ctl.export_wav().is_err());
        ctl.adopt_scan(cache);
        ctl.activate_effect(id)?;
        assert_eq!(ctl.offline_inserts(), 0);
        assert_eq!(slot.kind(), ctl.project().tracks()[0].devices()[0].kind());
        assert!(ctl.export_wav()?.metadata()?.len() > 44);
        ctl.change_effect(target, id, None)?;
        assert!(ctl.project().tracks()[0].devices().is_empty());
        Ok(())
    }
}
