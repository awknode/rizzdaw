//! In-process CLAP hosting for RizzDAW (SPEC §3.6, R-PLUG-01..06), built on
//! `clack-host` / `clack-extensions` (D-5).
//!
//! - [`scan_one`]: the probe that runs **inside the scan child process**
//!   (`rizzdaw-cli scan-plugins --one <path> --out <json>`, R-PLUG-01). The
//!   parent side lives in [`rizz_plugin::scan`].
//! - [`ClapFormat`]: the [`PluginFormat`] backend (in-process scan helper and
//!   instantiation).
//! - [`ClapInstance`]: the main-thread instance (lifecycle, parameters, state,
//!   latency, editor, main-thread callbacks).
//! - [`ClapProcessor`]: the RT-side processor moved into the render plan.
//! - [`editor`]: Win32 and X11 host-created editor windows.
//!
//! # Threading
//!
//! `ClapInstance` must be created, used, and dropped on the UI (main) thread,
//! which also runs the native message loop that plugin GUIs need. The
//! processor is `Send` and runs on the audio thread; drop it off the audio
//! thread (the engine's collector thread), then call
//! [`PluginInstance::deactivate`].

use std::path::{Path, PathBuf};

use rizz_core::plugin_api::{
    InstantiateConfig, PluginDescriptor, PluginError, PluginFormat, PluginFormatId, PluginInstance,
};

pub mod editor;
mod host;
pub mod host_service;
mod instance;
mod instrument;
mod native;
pub mod param_ui;
mod processor;
mod transport;
mod vst3;

pub use instance::{CHANGE_QUEUE_CAPACITY, ClapInstance, PARAM_QUEUE_CAPACITY};
pub use instrument::{
    InstrumentChange, InstrumentParameter, InstrumentPrint, InstrumentSequence,
    MAX_INSTRUMENT_CHANGES, MAX_INSTRUMENT_PARAMETERS, MAX_INSTRUMENT_STATE_BYTES,
    instrument_parameters, render_instrument, render_instrument_with_state,
};
pub use processor::{ClapProcessor, InstrumentEvents, MAX_EVENTS_PER_BLOCK, ProcessorStats};
pub use transport::PluginTransport;

/// File extension of CLAP plugins.
pub const CLAP_EXTENSION: &str = "clap";

/// CLAP feature tag of instruments.
pub const FEATURE_INSTRUMENT: &str = "instrument";
/// CLAP feature tag of audio effects.
pub const FEATURE_AUDIO_EFFECT: &str = "audio-effect";

/// Host-generated capability, never accepted from a native feature list.
pub const CLAP_KEY_FEATURE: &str = "rizz:clap-key";

/// Width advertised by an opted-in physical CLAP scan. This is a discovery
/// hint, not authorization; use `PluginHostService::key_input_width` after
/// activation. Enable with `RIZZ_CLAP_KEY=1` and `RIZZ_MAIN_ONLY` unset.
#[must_use]
pub fn clap_key_width(desc: &PluginDescriptor) -> Option<usize> {
    let ports = desc.audio_ports.as_ref()?;
    if desc.is_instrument
        || !desc.is_effect
        || desc.id.is_empty()
        || desc
            .id
            .get(..5)
            .is_some_and(|s| s.eq_ignore_ascii_case("vst3:"))
        || !desc.features.iter().any(|tag| tag == CLAP_KEY_FEATURE)
        || desc.features.iter().any(|tag| {
            tag == "rizz:main-only"
                || tag.starts_with("rizz:unsupported:")
                || tag.starts_with("rizz:probe-failed:")
        })
        || ports.outputs != [2]
    {
        return None;
    }
    match ports.inputs.as_slice() {
        [2, width @ (1 | 2)] => Some(*width as usize),
        _ => None,
    }
}

/// Probes one CLAP file and returns its plugins (R-PLUG-01).
///
/// Loads the binary, reads every descriptor from its plugin factory, and
/// instantiates each plugin once (without activating it) to read its audio
/// port layout (R-PLUG-02). A plugin that fails to instantiate is still
/// listed, with `audio_ports: None` (shown disabled).
///
/// This runs arbitrary plugin code in the calling process: the app calls it
/// only inside the scan child process (`scan-plugins --one`).
///
/// # Errors
/// [`PluginError::LoadFailed`] if the file is not a loadable CLAP binary or
/// has no plugin factory.
pub fn scan_one(path: &Path) -> Result<Vec<PluginDescriptor>, PluginError> {
    if rizz_plugin::is_vst3_binary(path) {
        return vst3::scan_one(path);
    }
    let entry = instance::load_entry(path)?;
    let factory = entry
        .get_plugin_factory()
        .ok_or_else(|| PluginError::LoadFailed(format!("{}: no plugin factory", path.display())))?;
    let lossy = |s: Option<&std::ffi::CStr>| {
        s.map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let mut out = Vec::new();
    for d in factory.plugin_descriptors() {
        let Some(id) = d.id().and_then(|s| s.to_str().ok()) else {
            continue;
        };
        if id.starts_with("vst3:") {
            return Err(PluginError::Unsupported(
                "Reserved VST3 identifier in CLAP module".into(),
            ));
        }
        let features: Vec<String> = d
            .features()
            .map(|f| f.to_string_lossy().into_owned())
            .filter(|f| !f.starts_with("rizz:"))
            .collect();
        let has = |tag: &str| features.iter().any(|f| f == tag);
        let name = lossy(d.name());
        out.push(PluginDescriptor {
            format: PluginFormatId::Clap,
            id: id.to_string(),
            name: if name.is_empty() {
                id.to_string()
            } else {
                name
            },
            vendor: lossy(d.vendor()),
            version: lossy(d.version()),
            path: path.to_path_buf(),
            is_instrument: has(FEATURE_INSTRUMENT),
            is_effect: has(FEATURE_AUDIO_EFFECT),
            features,
            audio_ports: None,
        });
    }
    for desc in &mut out {
        let probe = if desc.is_instrument {
            probe_instrument(&entry, &desc.id)
        } else {
            ClapInstance::from_entry(&entry, path, &desc.id)
                .map(|i| (i.audio_port_layout().clone(), i.main_only()))
        };
        match probe {
            Ok((layout, main_only)) => {
                if desc.is_effect && !desc.is_instrument && layout.inputs.len() == 2 {
                    desc.features.push(CLAP_KEY_FEATURE.into());
                }
                desc.audio_ports = Some(layout);
                if main_only {
                    desc.features.push("rizz:main-only".into());
                }
            }
            Err(PluginError::Unsupported(reason)) => {
                desc.audio_ports = Some(Default::default());
                desc.features.push(format!("rizz:unsupported:{reason}"));
            }
            Err(_) => {} // Probe failure, not a layout verdict.
        }
    }
    Ok(out)
}

// Scan with the usual host, once, while inactive. The shared print probe
// validates the same instrument layout as live, plus the lone mono main
// exception. Preserve [1] verbatim: only the print renderer duplicates it.
fn probe_instrument(
    entry: &clack_host::prelude::PluginEntry,
    id: &str,
) -> Result<(rizz_plugin::AudioPortLayout, bool), PluginError> {
    use crate::host::{HostFlags, HostMainThread, HostShared, RizzHost, host_info};
    use std::sync::Arc;

    let id = std::ffi::CString::new(id).map_err(|_| PluginError::NotFound(id.into()))?;
    let info = host_info().map_err(|e| PluginError::Other(e.to_string()))?;
    let flags = Arc::new(HostFlags::default());
    let mut instance = clack_host::prelude::PluginInstance::<RizzHost>::new(
        |_| HostShared {
            flags: flags.clone(),
        },
        |_| HostMainThread {
            flags: flags.clone(),
        },
        entry,
        &id,
        &info,
    )
    .map_err(|e| PluginError::InstantiateFailed(e.to_string()))?;
    let ports = instance::ports::Ports::print(&instance.plugin_handle(), &flags, 1)?;
    let main_only = ports.main_only();
    Ok((ports.effective, main_only))
}

/// The CLAP [`PluginFormat`] backend.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClapFormat;

#[cfg(test)]
#[test]
#[ignore = "requires the T-193 mono Pulse fixture in RIZZ_MONO_PULSE"]
fn mono_scan_keeps_print_only_instrument() {
    use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
    let path = PathBuf::from(std::env::var_os("RIZZ_MONO_PULSE").unwrap());
    let id = "org.rizzdaw.test-pulse";
    let mut cache = ScanCache::new();
    let plugins = scan_one(&path).unwrap();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&path).unwrap(),
        status: EntryStatus::Ok { plugins },
    });
    let d = cache.plugins().find(|d| d.id == id).unwrap();
    assert!(d.is_instrument && !d.is_supported_phase1());
    let ports = d.audio_ports.as_ref().unwrap();
    assert!(ports.inputs.is_empty());
    assert_eq!(ports.outputs, [1]);
    assert!(cache.trusted_instrument(id).is_err());
    assert!(ClapInstance::load(&path, id).is_err());
    let audio = render_instrument(&path, id, &[(0, 24, 60, 127)], 24, 120., 48_000).unwrap();
    assert_eq!(audio.len(), 605);
    assert_eq!(audio[..600], [[1., 1.]; 600]);
    assert_eq!(audio[600..], [[0.125, 0.125]; 5]);
}

impl ClapFormat {
    /// New backend.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Creates a concrete [`ClapInstance`] (same as
    /// [`PluginFormat::instantiate`] without boxing).
    ///
    /// # Errors
    /// See [`ClapInstance::load`].
    pub fn instantiate_clap(
        &self,
        plugin_id: &str,
        cfg: &InstantiateConfig,
    ) -> Result<ClapInstance, PluginError> {
        ClapInstance::load(&cfg.path, plugin_id)
    }
}

impl PluginFormat for ClapFormat {
    fn format_id(&self) -> PluginFormatId {
        PluginFormatId::Clap
    }

    /// In-process scan of files/folders (recursing like the app scanner).
    /// Files that fail are skipped. **Not crash-isolated**: the app uses
    /// [`rizz_plugin::ChildScanner`] instead; this is for tools and tests.
    fn scan(&self, paths: &[PathBuf]) -> Vec<PluginDescriptor> {
        rizz_plugin::find_hosted_plugin_files(paths)
            .iter()
            .filter_map(|p| scan_one(p).ok())
            .flatten()
            .collect()
    }

    fn instantiate(
        &self,
        plugin_id: &str,
        cfg: &InstantiateConfig,
    ) -> Result<Box<dyn PluginInstance>, PluginError> {
        if plugin_id.starts_with("vst3:") {
            if !rizz_plugin::is_vst3_binary(&cfg.path) {
                return Err(PluginError::Unsupported("Invalid VST3 module path".into()));
            }
            return Ok(Box::new(vst3::VstInstance::load(&cfg.path, plugin_id)?));
        }
        Ok(Box::new(self.instantiate_clap(plugin_id, cfg)?))
    }
}
