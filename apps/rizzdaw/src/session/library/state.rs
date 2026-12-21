//! Main-thread effect transfers. Only presets cross the filesystem; A/B and
//! copied chains are scoped to one open project, with no stored approvals.
use super::*;
use crate::project::DspCodec;
use rizz_core::document::Blob;
use rizz_persist::preset::Preset;
use rizz_plugin::FileKey;
use rizz_plugin_clap::host_service::RestoreOutcome;
use std::io::{Read, Write};

const STATE_LIMIT: usize = 8 * 1024 * 1024;
const PRESET_LIMIT: usize = 12 * 1024 * 1024;

pub(super) fn read_limited(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    if !path.is_file() {
        return Err("Choose a regular file".into());
    }
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut data))
        .map_err(|e| e.to_string())?;
    if data.len() > limit {
        return Err(format!("File exceeds {} KiB", limit / 1024));
    }
    Ok(data)
}

pub(super) fn write_new(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut file =
        std::fs::File::create_new(path).map_err(|e| format!("Choose a new filename · {e}"))?;
    file.write_all(data)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())
}

/// Resolve by unique class ID, never display name, registry order or a path
/// supplied by a preset. Do the disk check on action, not per paint.
fn effect(s: &Session, id: &str) -> Result<(PluginDescriptor, FileKey), String> {
    if s.host().scan_running() {
        return Err("Wait for scanning to finish".into());
    }
    let cache = s.host().cache();
    let mut matches = cache.plugins().filter(|d| d.id == id);
    let d = matches
        .next()
        .ok_or("Missing plugin · Rescan after installing it")?;
    if matches.next().is_some() || id.is_empty() {
        return Err("Ambiguous plugin ID · Remove duplicates and rescan".into());
    }
    if !supported(d) {
        return Err("Only stereo effects here · Enable instruments in Live plugins".into());
    }
    let entry = cache
        .entry_for_path(&d.path)
        .filter(|e| e.is_current() && e.key.path == d.path)
        .ok_or("Plugin unavailable or changed · Rescan before using it")?;
    let mut registry = s.host().registry().plugins().iter().filter(|p| p.id == id);
    if registry.next() != Some(d) || registry.next().is_some() {
        return Err("Registry changed · Rescan plugins".into());
    }
    Ok((d.clone(), entry.key.clone()))
}

fn ready(s: &Session) -> Result<(), String> {
    if s.read_only() {
        return Err("Read-only project".into());
    }
    if s.busy() || s.editor.undo_stack().in_gesture() || s.plugins.dirty() {
        return Err("Finish pending edits, saves and plugin updates first".into());
    }
    if let Some(id) = s.selection().track {
        rizz_engine::freeze::ensure_editable(s.document().track(id).ok_or("Track removed")?)?;
    }
    Ok(())
}

fn live(s: &Session, id: PluginInstanceId, plugin: &str) -> Result<(), String> {
    if s.host().instance_plugin_id(id).as_deref() != Some(plugin)
        || s.host().is_missing(id)
        || s.plugins.failed_restore(id)
        || s.host().is_instrument(id)
    {
        return Err("Effect unavailable · Original state preserved".into());
    }
    Ok(())
}

fn current(s: &Session, slot: &DeviceSlot) -> Result<(), String> {
    if !slots(s)?
        .iter()
        .any(|device| std::ptr::eq(device.as_ref(), slot))
    {
        return Err("Effect changed or removed · Select it again".into());
    }
    Ok(())
}

#[derive(Clone)]
pub(super) struct Snapshot {
    preset: Preset,
    enabled: bool,
    // In-session copies also require the exact scanned module generation.
    key: Option<FileKey>,
}

impl Snapshot {
    pub(super) fn capture(s: &Session, slot: &DeviceSlot) -> Result<Self, String> {
        ready(s)?;
        current(s, slot)?;
        let mut preset = Preset::from_device(slot, label(slot));
        let mut key = None;
        if let DeviceKind::Clap {
            instance,
            plugin_id,
            ..
        } = slot.kind()
        {
            live(s, *instance, plugin_id)?;
            key = Some(effect(s, plugin_id)?.1);
            let bytes = s
                .host()
                .capture_state(*instance)
                .map_err(|_| "Plugin capture failed · Wait for edits and retry")?
                .ok_or("Plugin returned no state")?;
            preset.state = Some(Blob::new(bytes));
        }
        let snapshot = Self {
            preset,
            enabled: slot.enabled(),
            key,
        };
        snapshot.validate(slot)?;
        Ok(snapshot)
    }

    pub(super) fn name(&self) -> &str {
        &self.preset.name
    }

    pub(super) fn read(path: &Path) -> Result<Self, String> {
        let bytes = read_limited(path, PRESET_LIMIT)?;
        // Never repeat a parser message containing untrusted state in the UI.
        let (preset, warnings) = Preset::from_json(&bytes, &DspCodec)
            .map_err(|_| "Invalid or unsupported RizzDAW preset")?;
        if !warnings.is_empty() || !preset.extra.is_empty() || !preset.raw_params.is_empty() {
            return Err("Preset includes unsupported fields or values".into());
        }
        Ok(Self {
            preset,
            enabled: true,
            key: None,
        })
    }

    pub(super) fn save(&self, path: &Path) -> Result<(), String> {
        let bytes = self
            .preset
            .to_json(&DspCodec)
            .map_err(|_| "Cannot encode preset")?;
        if bytes.len() > PRESET_LIMIT {
            return Err("Preset exceeds 12 MiB".into());
        }
        write_new(path, &bytes)
    }

    fn validate(&self, slot: &DeviceSlot) -> Result<(), String> {
        let p = &self.preset;
        let applied = p
            .apply_to(slot)
            .map_err(|_| "Choose a preset for this exact effect")?;
        match slot.kind() {
            DeviceKind::Builtin(_) => {
                if p.state.is_some() || p.plugin_id.is_some() || p.params.is_none() {
                    return Err("Invalid built-in preset".into());
                }
                // Same DSP bounds, choice rules and tempo exclusions as FX chains.
                rizzdaw_cli::chains::Chain::capture(std::iter::once(&applied))?;
            }
            DeviceKind::Clap { .. } => {
                if p.state
                    .as_ref()
                    .is_none_or(|b| b.as_bytes().len() > STATE_LIMIT)
                    || p.params.as_ref().is_some_and(|params| !params.is_empty())
                {
                    return Err("Expected opaque plugin state up to 8 MiB".into());
                }
            }
        }
        Ok(())
    }
}

pub(super) fn copy_chain(s: &Session) -> Result<Vec<Snapshot>, String> {
    let slots = slots(s)?;
    if !(1..=32).contains(&slots.len()) {
        return Err("Choose a chain with 1–32 effects".into());
    }
    let mut total = 0;
    let mut chain = Vec::new();
    for slot in slots {
        let snapshot = Snapshot::capture(s, slot)?;
        total += snapshot
            .preset
            .state
            .as_ref()
            .map_or(0, |b| b.as_bytes().len());
        if total > 32 * 1024 * 1024 {
            return Err("Chain exceeds 32 MiB of state".into());
        }
        chain.push(snapshot);
    }
    Ok(chain)
}

/// A one-use review. Keep the exact bytes and immutable document being
/// reviewed, rather than reopening a file or resolving a row index later.
pub(super) struct Plan {
    pub(super) title: String,
    pub(super) modules: Vec<(PluginDescriptor, FileKey)>,
    document: Arc<Document>,
    target: DeviceTarget,
    edits: Vec<EditCommand>,
    retry: Option<PluginInstanceId>,
}

impl Plan {
    fn new(s: &Session, title: String) -> Result<Self, String> {
        ready(s)?;
        Ok(Self {
            title,
            modules: Vec::new(),
            document: s.document().clone(),
            target: target(s),
            edits: Vec::new(),
            retry: None,
        })
    }

    pub(super) fn insert(s: &Session, source: Source<'_>) -> Result<Self, String> {
        let mut plan = Self::new(s, format!("Insert {}", source.name()))?;
        let kind = match source {
            Source::Builtin(kind) => DeviceKind::Builtin(kind),
            Source::Plugin(d) => {
                let module = effect(s, &d.id)?;
                if &module.0 != d {
                    return Err("Plugin changed · Rescan".into());
                }
                plan.modules.push(module);
                DeviceKind::Clap {
                    plugin_id: d.id.clone(),
                    plugin_name: d.name.clone(),
                    instance: PluginInstanceId::new(),
                    state: None,
                }
            }
        };
        plan.edits.push(EditCommand::AddDevice {
            target: plan.target,
            index: slots(s)?.len(),
            id: DeviceId::new(),
            kind,
        });
        Ok(plan)
    }

    pub(super) fn retry(s: &Session, slot: &DeviceSlot) -> Result<Self, String> {
        current(s, slot)?;
        let mut plan = Self::new(
            s,
            format!("Retry {} with the original project state", label(slot)),
        )?;
        let DeviceKind::Clap {
            instance,
            plugin_id,
            ..
        } = slot.kind()
        else {
            return Err("No plugin".into());
        };
        if !s.host().is_missing(*instance) {
            return Err("Already restored".into());
        }
        plan.modules.push(effect(s, plugin_id)?);
        plan.retry = Some(*instance);
        Ok(plan)
    }

    pub(super) fn recall(
        s: &Session,
        slot: &DeviceSlot,
        snap: &Snapshot,
        from: &str,
    ) -> Result<Self, String> {
        current(s, slot)?;
        let mut plan = Self::new(s, format!("Restore {} from {from}", label(slot)))?;
        snap.validate(slot)?;
        let device = slot.id();
        match slot.kind() {
            DeviceKind::Builtin(kind) => {
                // A sparse preset means defaults for omitted controls, not
                // the previous effect's settings. Preserve unknown slot data.
                let params = snap.preset.params.as_ref().ok_or("Missing parameters")?;
                for d in rizz_dsp::builtin_params(*kind) {
                    if *kind == BuiltinKind::Delay && d.key == "bpm" {
                        continue;
                    }
                    let value = params.get(d.key).unwrap_or(d.default);
                    if slot.params().get(d.key).unwrap_or(d.default) != value {
                        plan.edits.push(EditCommand::SetParam {
                            device,
                            key: d.key.into(),
                            value,
                        });
                    }
                }
            }
            DeviceKind::Clap {
                instance,
                plugin_id,
                ..
            } => {
                live(s, *instance, plugin_id)?;
                plan.module(s, plugin_id, snap)?;
                plan.edits.push(EditCommand::SetPluginState {
                    device,
                    state: snap.preset.state.clone(),
                });
            }
        }
        Ok(plan)
    }

    fn module(&mut self, s: &Session, id: &str, snap: &Snapshot) -> Result<String, String> {
        let module = effect(s, id)?;
        if snap.key.as_ref().is_some_and(|key| key != &module.1) {
            return Err("Plugin changed since capture · Make a fresh copy".into());
        }
        let name = module.0.name.clone();
        self.modules.push(module);
        Ok(name)
    }

    pub(super) fn append(s: &Session, chain: &[Snapshot]) -> Result<Self, String> {
        let mut plan = Self::new(s, format!("Append {} effects", chain.len()))?;
        let base = slots(s)?.len();
        for (i, snap) in chain.iter().enumerate() {
            let p = &snap.preset;
            let id = DeviceId::new();
            let kind = if let Some(plugin) = &p.plugin_id {
                DeviceKind::Clap {
                    plugin_id: plugin.clone(),
                    plugin_name: plan.module(s, plugin, snap)?,
                    instance: PluginInstanceId::new(),
                    state: p.state.clone(),
                }
            } else {
                DeviceKind::Builtin(
                    BuiltinKind::from_type_str(&p.device_type)
                        .filter(|&kind| !rizz_dsp::builtin_params(kind).is_empty())
                        .ok_or("Unknown or unavailable effect")?,
                )
            };
            snap.validate(&DeviceSlot::new(id, kind.clone()))?;
            plan.edits.push(EditCommand::AddDevice {
                target: plan.target,
                index: base + i,
                id,
                kind,
            });
            if !snap.enabled {
                plan.edits.push(EditCommand::SetDeviceEnabled {
                    device: id,
                    enabled: false,
                });
            }
            if let Some(params) = &p.params {
                for (key, value) in params.iter() {
                    plan.edits.push(EditCommand::SetParam {
                        device: id,
                        key: key.into(),
                        value,
                    });
                }
            }
        }
        Ok(plan)
    }

    pub(super) fn commit(self, s: &mut Session) -> Result<String, String> {
        ready(s)?;
        if !self.modules.is_empty() {
            // No queued edit may outlive the identity/consent check below.
            let now = Instant::now();
            s.poll_plugins(now);
            s.plugins.reconcile(s.editor.document());
            ready(s)?;
            if s.plugins
                .capture(&mut s.editor, now, Capture::Checkpoint)?
                .is_none()
            {
                return Err("Finish the plugin gesture and retry".into());
            }
        }
        if self.target != target(s) || !Arc::ptr_eq(&self.document, s.document()) {
            return Err("Project or target changed · Review again".into());
        }
        for module in &self.modules {
            if effect(s, &module.0.id)? != *module {
                return Err("Plugin changed · Review again".into());
            }
        }
        if let Some(id) = self.retry {
            s.retry_plugin_restore(id)?;
            return Ok("Effect restored".into());
        }
        if self.edits.is_empty() {
            return Ok("Settings already match".into());
        }
        if let [
            cmd @ EditCommand::AddDevice {
                kind: DeviceKind::Clap { state: None, .. },
                ..
            },
        ] = self.edits.as_slice()
        {
            // Standard insertion checks live instantiation and save support.
            s.apply(ModelAction::Edit(cmd.clone()))?;
        } else {
            for cmd in &self.edits {
                s.check_frozen(&ModelAction::Edit(cmd.clone()))?;
                match cmd {
                    EditCommand::SetPluginState {
                        device,
                        state: Some(blob),
                    } => {
                        let slot = slots(s)?
                            .iter()
                            .find(|slot| slot.id() == *device)
                            .ok_or("Effect removed")?;
                        let DeviceKind::Clap {
                            plugin_id,
                            instance,
                            ..
                        } = slot.kind()
                        else {
                            return Err("Effect changed".into());
                        };
                        live(s, *instance, plugin_id)?;
                        let id = plugin_id.clone();
                        preflight(s, &id, blob)?;
                    }
                    EditCommand::AddDevice {
                        kind:
                            DeviceKind::Clap {
                                plugin_id,
                                state: Some(blob),
                                ..
                            },
                        ..
                    } => preflight(s, plugin_id, blob)?,
                    _ => (),
                }
            }
            s.editor
                .edit_batch(&self.edits)
                .map_err(|e| e.to_string())?;
            s.plugins.reconcile(s.editor.document());
            s.audio.rebuild = true;
        }
        Ok(format!("{} · Undo available", self.title))
    }
}

/// Never ask the user's live processor to try unverified state. Reject an
/// unsuccessful load or save before creating a document/undo entry.
fn preflight(s: &mut Session, id: &str, blob: &Blob) -> Result<(), String> {
    let host = &mut s.plugins.host;
    let test = PluginInstanceId::new();
    let outcome = host.restore_instance(id, "", test, Some(blob.as_bytes()));
    let valid = matches!(outcome, RestoreOutcome::Restored)
        && matches!(host.capture_state(test), Ok(Some(_)));
    host.remove_instance(test);
    if valid {
        Ok(())
    } else {
        Err("Plugin rejected the state or could not save · Original unchanged".into())
    }
}
