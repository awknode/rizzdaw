//! Format-agnostic plugin registry (SPEC §2.3, R-PLUG-01/02).
//!
//! The registry knows the format backends and the plugins found by scanning
//! (normally loaded from the [`ScanCache`]). It is `Send + Sync` so the plan
//! compiler can consult it, but instances it creates are main-thread objects
//! (`PluginInstance` is not `Send`, CR-draft-T-16).

use std::path::Path;
use std::sync::Arc;

use crate::cache::{CacheEntry, ScanCache, descriptor_matches};
use rizz_core::ids::PluginInstanceId;
use rizz_core::plugin_api::{
    InstantiateConfig, PluginDescriptor, PluginError, PluginFormat, PluginFormatId, PluginInstance,
};

/// A plugin file that failed to scan, as shown in the plugin browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedPlugin {
    /// The file.
    pub path: std::path::PathBuf,
    /// Why it failed.
    pub reason: String,
    /// Whether a retry is pending for the next scan.
    pub retry: bool,
}

/// Known formats and plugins.
#[derive(Default)]
pub struct PluginRegistry {
    formats: Vec<Arc<dyn PluginFormat>>,
    plugins: Vec<PluginDescriptor>,
    failed: Vec<FailedPlugin>,
}

impl std::fmt::Debug for PluginRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginRegistry")
            .field(
                "formats",
                &self
                    .formats
                    .iter()
                    .map(|x| x.format_id())
                    .collect::<Vec<_>>(),
            )
            .field("plugins", &self.plugins.len())
            .field("failed", &self.failed.len())
            .finish()
    }
}

impl PluginRegistry {
    /// Empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds (or replaces) the backend for its format.
    pub fn register_format(&mut self, format: Arc<dyn PluginFormat>) {
        let id = format.format_id();
        self.formats.retain(|f| f.format_id() != id);
        self.formats.push(format);
    }

    /// The backend for a format.
    #[must_use]
    pub fn format(&self, id: PluginFormatId) -> Option<&Arc<dyn PluginFormat>> {
        self.formats.iter().find(|f| f.format_id() == id)
    }

    /// Replaces the plugin list with the contents of a scan cache.
    pub fn load_from_cache(&mut self, cache: &ScanCache) {
        self.plugins = cache.plugins().cloned().collect();
        self.failed = cache
            .failed()
            .filter_map(|e: &CacheEntry| match &e.status {
                crate::EntryStatus::Failed { reason, retry } => Some(FailedPlugin {
                    path: e.key.path.clone(),
                    reason: reason.clone(),
                    retry: *retry,
                }),
                crate::EntryStatus::Ok { .. } => None,
            })
            .collect();
    }

    /// Replaces the plugin list directly (tests, or in-process scans).
    pub fn set_plugins(&mut self, mut plugins: Vec<PluginDescriptor>) {
        plugins.retain(|d| descriptor_matches(&d.path, d));
        self.plugins = plugins;
    }

    /// All known plugins.
    #[must_use]
    pub fn plugins(&self) -> &[PluginDescriptor] {
        &self.plugins
    }

    /// Files that failed to scan.
    #[must_use]
    pub fn failed(&self) -> &[FailedPlugin] {
        &self.failed
    }

    /// Finds a plugin by format and id. If the same id exists in several
    /// files, the first one wins.
    #[must_use]
    pub fn find(&self, format: PluginFormatId, id: &str) -> Option<&PluginDescriptor> {
        self.plugins
            .iter()
            .find(|d| d.format == format && d.id == id)
    }

    /// Creates an inactive instance (non-RT; call on the UI/main thread, which
    /// then owns the instance).
    ///
    /// # Errors
    /// [`PluginError::NotFound`] if the plugin or its format is unknown, plus
    /// whatever the backend reports.
    pub fn instantiate(
        &self,
        format: PluginFormatId,
        id: &str,
        instance_id: PluginInstanceId,
    ) -> Result<Box<dyn PluginInstance>, PluginError> {
        let desc = self
            .find(format, id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;
        self.instantiate_from(desc, instance_id)
    }

    /// Creates an instance from a descriptor.
    ///
    /// # Errors
    /// See [`Self::instantiate`].
    pub fn instantiate_from(
        &self,
        desc: &PluginDescriptor,
        instance_id: PluginInstanceId,
    ) -> Result<Box<dyn PluginInstance>, PluginError> {
        if !descriptor_matches(&desc.path, desc) {
            return Err(PluginError::Unsupported("Invalid plugin identity".into()));
        }
        let backend = self
            .format(desc.format)
            .ok_or_else(|| PluginError::NotFound(format!("no backend for {:?}", desc.format)))?;
        backend.instantiate(
            &desc.id,
            &InstantiateConfig {
                instance_id,
                path: desc.path.clone(),
            },
        )
    }

    /// Whether `path` is a known plugin binary.
    #[must_use]
    pub fn contains_path(&self, path: &Path) -> bool {
        self.plugins
            .iter()
            .any(|d| crate::paths::same_path(&d.path, path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::{EntryStatus, FileKey};
    use rizz_core::plugin_api::{
        EditorParent, HostRequests, ParamEvent, PluginParamId, PluginParamInfo, PluginProcessor,
    };
    use std::path::PathBuf;

    fn desc(id: &str) -> PluginDescriptor {
        PluginDescriptor {
            format: PluginFormatId::Clap,
            id: id.into(),
            name: id.into(),
            vendor: String::new(),
            version: String::new(),
            path: PathBuf::from(format!("{id}.clap")),
            features: vec![],
            is_instrument: false,
            is_effect: true,
            audio_ports: None,
        }
    }

    struct Fake;
    struct FakeInstance(String);

    impl PluginInstance for FakeInstance {
        fn activate(&mut self, _: u32, _: u32) -> Result<(), PluginError> {
            Ok(())
        }
        fn deactivate(&mut self) {}
        fn audio_processor(&mut self) -> Result<Box<dyn PluginProcessor>, PluginError> {
            Err(PluginError::NotActivated)
        }
        fn params(&self) -> Vec<PluginParamInfo> {
            vec![]
        }
        fn param_value(&self, _: PluginParamId) -> Option<f64> {
            None
        }
        fn param_value_text(&self, _: PluginParamId, _: f64) -> Option<String> {
            Some(self.0.clone())
        }
        fn set_param(&self, _: PluginParamId, _: f64) {}
        fn latency_samples(&self) -> u32 {
            0
        }
        fn save_state(&mut self) -> Result<Vec<u8>, PluginError> {
            Ok(vec![])
        }
        fn load_state(&mut self, _: &[u8]) -> Result<(), PluginError> {
            Ok(())
        }
        fn poll_main_thread(&mut self) -> HostRequests {
            HostRequests::default()
        }
        fn has_editor(&self) -> bool {
            false
        }
        fn open_editor(&mut self, _: EditorParent) -> Result<(), PluginError> {
            Err(PluginError::Unsupported("no editor".into()))
        }
        fn close_editor(&mut self) {}
    }

    impl PluginFormat for Fake {
        fn format_id(&self) -> PluginFormatId {
            PluginFormatId::Clap
        }
        fn scan(&self, _: &[PathBuf]) -> Vec<PluginDescriptor> {
            vec![]
        }
        fn instantiate(
            &self,
            id: &str,
            cfg: &InstantiateConfig,
        ) -> Result<Box<dyn PluginInstance>, PluginError> {
            Ok(Box::new(FakeInstance(format!(
                "{id}@{}",
                cfg.path.display()
            ))))
        }
    }

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn registry_finds_and_instantiates() {
        assert_send_sync::<PluginRegistry>();
        let mut cache = ScanCache::new();
        cache.upsert(CacheEntry {
            key: FileKey {
                path: "a.clap".into(),
                size: 1,
                mtime_ns: 1,
            },
            status: EntryStatus::Ok {
                plugins: vec![desc("a")],
            },
        });
        cache.upsert(CacheEntry {
            key: FileKey {
                path: "bad.clap".into(),
                size: 1,
                mtime_ns: 1,
            },
            status: EntryStatus::Failed {
                reason: "crashed".into(),
                retry: false,
            },
        });
        let mut reg = PluginRegistry::new();
        reg.load_from_cache(&cache);
        assert_eq!(reg.plugins().len(), 1);
        assert_eq!(reg.failed()[0].reason, "crashed");
        assert!(reg.contains_path(Path::new("a.clap")));
        let id = PluginInstanceId::new();
        assert!(matches!(
            reg.instantiate(PluginFormatId::Clap, "a", id),
            Err(PluginError::NotFound(_))
        ));
        reg.register_format(Arc::new(Fake));
        let inst = reg.instantiate(PluginFormatId::Clap, "a", id).unwrap();
        assert_eq!(inst.param_value_text(0, 0.0).unwrap(), "a@a.clap");
        assert!(matches!(
            reg.instantiate(PluginFormatId::Clap, "zzz", id),
            Err(PluginError::NotFound(_))
        ));
        // Unused trait items are exercised by the engine; keep the type alive.
        let _ = ParamEvent {
            sample_offset: 0,
            param_id: 0,
            value: 0.0,
        };
    }
}
