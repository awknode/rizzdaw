//! Main-thread only. Processors leave this module through ClapPluginProvider.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rizz_core::document::Blob;
use rizz_core::edit::EditCommand;
use rizz_core::{DeviceKind, DeviceSlot, Document, PluginInstanceId as Id};
use rizz_engine::plugin_node::without_plugin_instances;
use rizz_plugin::{ChildScanner, ScanCache, SearchPaths};
use rizz_plugin_clap::host_service::{
    PluginHostEvent as Event, PluginHostService, RemoveInstanceResult, RestartRequestResult,
    RestoreOutcome,
};
use rizz_ui::model::{DocumentController, ModelAction, UiModel};

const QUIET: Duration = Duration::from_millis(500);

pub(crate) fn slots(doc: &Document) -> impl Iterator<Item = &DeviceSlot> {
    doc.tracks()
        .iter()
        .flat_map(|t| t.devices())
        .chain(doc.master().devices())
        .map(AsRef::as_ref)
}

pub(crate) struct Plugins {
    pub host: PluginHostService,
    cache: PathBuf,
    pub(crate) scanner: PathBuf,
    live: BTreeMap<Id, DeviceKind>,
    failed_restore: BTreeSet<Id>,
    requested: BTreeMap<(Id, u32), f64>,
    retiring: BTreeSet<Id>,
    restarting: BTreeSet<Id>,
    dirty: BTreeMap<Id, Instant>,
    gestures: BTreeSet<(Id, u32)>,
    pub warnings: Vec<String>,
}

impl Plugins {
    pub fn new(cache: PathBuf, scanner: PathBuf, folders: &[PathBuf]) -> Self {
        let host = PluginHostService::new_with_clap(ScanCache::load(&cache).unwrap_or_default());
        let mut plugins = Self {
            host,
            cache,
            scanner,
            live: BTreeMap::new(),
            failed_restore: BTreeSet::new(),
            requested: BTreeMap::new(),
            retiring: BTreeSet::new(),
            restarting: BTreeSet::new(),
            dirty: BTreeMap::new(),
            gestures: BTreeSet::new(),
            warnings: vec![],
        };
        plugins.scan(folders);
        plugins
    }

    pub fn scan(&mut self, folders: &[PathBuf]) {
        if self.host.scan_running() {
            return;
        }
        // Do not poison the failure cache if the CLI wasn't installed.
        if !self.scanner.is_file() {
            tracing::warn!("Missing plugin scanner {}", self.scanner.display());
            return;
        }
        self.host.configure_scanning(
            ChildScanner::new(&self.scanner),
            SearchPaths::new().user_folders(folders),
            &self.cache,
        );
        if let Err(e) = self.host.start_scan() {
            self.warnings.push(e.to_string());
        }
    }

    pub fn pending(&self) -> bool {
        !self.restarting.is_empty() || !self.retiring.is_empty()
    }
    pub fn dirty(&self) -> bool {
        !self.dirty.is_empty()
    }
    pub fn active(&self) -> bool {
        !self.live.is_empty() || self.pending() || self.host.scan_running()
    }

    pub fn transition(&self, doc: &Document) -> Option<Document> {
        self.pending()
            .then(|| without_plugin_instances(doc, self.restarting.union(&self.retiring).copied()))
    }

    fn remove(&mut self, id: Id) {
        self.live.remove(&id);
        self.failed_restore.remove(&id);
        self.requested.retain(|(instance, _), _| *instance != id);
        self.dirty.remove(&id);
        self.gestures.retain(|(instance, _)| *instance != id);
        self.restarting.remove(&id);
        self.host.close_editor(id);
        if self.host.remove_instance(id) == RemoveInstanceResult::PendingRetirement {
            self.retiring.insert(id);
        }
    }

    fn report(&mut self, instance: Id, outcome: RestoreOutcome) {
        match outcome {
            RestoreOutcome::Restored => (),
            RestoreOutcome::Missing(reason) => {
                self.warnings.push(format!("Missing plugin: {reason}"))
            }
            RestoreOutcome::StateError(reason) => {
                self.failed_restore.insert(instance);
                self.warnings
                    .push(format!("Plugin could not restore its state: {reason}"));
            }
        }
    }

    pub fn failed_restore(&self, id: Id) -> bool {
        self.failed_restore.contains(&id)
    }

    /// Only a deliberate retry can take a rejected blob out of quarantine.
    /// The document, including the blob, is never modified by a retry.
    pub fn retry_restore(&mut self, id: Id, doc: &Document) -> Result<(), String> {
        if !self.host.is_missing(id) || !self.live.contains_key(&id) {
            return Err("This plugin is not awaiting restore".into());
        }
        self.remove(id);
        self.reconcile(doc);
        if self.host.is_missing(id) {
            return Err(
                "Plugin still unavailable or rejected its state. Original state preserved.".into(),
            );
        }
        Ok(())
    }

    /// Picker and browser insertions must support saving *before* we record
    /// the edit. Unknown IDs and pre-populated slots use the restoring path
    /// instead, which supports offline placeholders.
    pub fn prepare_insert(&mut self, kind: &DeviceKind) -> Result<(), String> {
        if let DeviceKind::Clap {
            plugin_id,
            instance,
            state: None,
            ..
        } = kind
            && self
                .host
                .registry()
                .plugins()
                .iter()
                .any(|p| p.id == *plugin_id)
        {
            self.host
                .instantiate_with_id(plugin_id, *instance)
                .map_err(|e| format!("Cannot insert {plugin_id}: {e}"))?;
            if let Err(e) = self.host.capture_state(*instance) {
                self.host.remove_instance(*instance);
                return Err(format!("Cannot save state for {plugin_id}: {e}"));
            }
            self.live.insert(*instance, kind.clone());
        }
        Ok(())
    }

    pub fn load(&mut self, doc: &Document) {
        for id in self.live.keys().copied().collect::<Vec<_>>() {
            self.remove(id);
        }
        // Reopening the same project can reuse instance IDs. Defer only those
        // checkouts until the previous plan has actually been collected.
        let ready = self.transition(doc);
        let ready = ready.as_ref().unwrap_or(doc);
        for report in self.host.restore_instances_from_document(ready) {
            self.report(report.instance, report.outcome);
        }
        for slot in slots(ready) {
            if let DeviceKind::Clap { instance, .. } = slot.kind() {
                self.live.insert(*instance, slot.kind().clone());
            }
        }
    }

    /// Reconcile against the *current* undo snapshot, including undo-while-
    /// retiring. Only replaced blobs or removed devices relinquish processors.
    pub fn reconcile(&mut self, doc: &Document) {
        let mut want = BTreeMap::new();
        for slot in slots(doc) {
            if let DeviceKind::Clap { instance, .. } = slot.kind() {
                want.insert(*instance, slot.kind());
            }
        }
        for id in self
            .live
            .iter()
            .filter_map(|(id, kind)| (want.get(id) != Some(&kind)).then_some(*id))
            .collect::<Vec<_>>()
        {
            self.remove(id);
        }
        for (id, kind) in want {
            if self.live.contains_key(&id) || self.retiring.contains(&id) {
                continue;
            }
            if let DeviceKind::Clap {
                plugin_id,
                plugin_name,
                state,
                ..
            } = kind
            {
                let outcome = self.host.restore_instance(
                    plugin_id,
                    plugin_name,
                    id,
                    state.as_ref().map(Blob::as_bytes),
                );
                self.report(id, outcome);
                self.live.insert(id, kind.clone());
            }
        }
    }

    pub fn poll(&mut self, now: Instant) -> bool {
        let mut rebuild = false;
        for event in self.host.poll() {
            match event {
                Event::RestartRequested { instance } | Event::LatencyChanged { instance, .. }
                    if self.live.contains_key(&instance) =>
                {
                    if self.restarting.contains(&instance) {
                        continue;
                    }
                    match self.host.restart_instance(instance) {
                        Ok(RestartRequestResult::PendingRetirement) => {
                            self.restarting.insert(instance);
                        }
                        Ok(RestartRequestResult::Ready) => (),
                        Err(e) => self.warnings.push(e.to_string()),
                    }
                    rebuild = true;
                }
                Event::RestartReady { instance } => {
                    self.restarting.remove(&instance);
                    rebuild = true;
                }
                Event::InstanceRemoved { instance } => {
                    self.retiring.remove(&instance);
                    rebuild = true;
                }
                Event::StateDirty { instance } | Event::ParamValueChanged { instance, .. }
                    if self.live.contains_key(&instance) =>
                {
                    self.dirty.insert(instance, now);
                }
                Event::ParamGestureBegin { instance, param } => {
                    self.gestures.insert((instance, param));
                }
                Event::ParamGestureEnd { instance, param } => {
                    self.gestures.remove(&(instance, param));
                }
                Event::ScanFinished {
                    cache_save_error, ..
                } => {
                    if let Some(e) = cache_save_error {
                        self.warnings.push(e);
                    }
                    // A project can open before the initial background scan finishes.
                    for id in self
                        .live
                        .keys()
                        .copied()
                        .filter(|id| self.host.is_missing(*id) && !self.failed_restore(*id))
                        .collect::<Vec<_>>()
                    {
                        self.remove(id);
                        rebuild = true;
                    }
                }
                Event::ScanWorkerLost => self
                    .warnings
                    .push("Plugin scan stopped. Retry in Settings.".into()),
                _ => (), // ProcessRequested: the stream already processes at device cadence.
            }
        }
        rebuild
    }

    pub fn set_param(&mut self, instance: Id, param: u32, value: f64) -> Result<(), String> {
        self.host
            .set_param(instance, param, value)
            .map_err(|e| e.to_string())?;
        self.dirty.insert(instance, Instant::now());
        self.requested.insert((instance, param), value);
        Ok(())
    }

    /// Export directly from the live instance, including changes that have
    /// not crossed the undo debounce. Never render a stale/default blob.
    pub fn capture_export(&self, doc: &Document) -> Result<Document, String> {
        if self.pending() || !self.gestures.is_empty() {
            return Err("Plugins are changing. Retry export shortly.".into());
        }
        for slot in slots(doc) {
            if let DeviceKind::Clap {
                instance,
                plugin_id,
                ..
            } = slot.kind()
            {
                if self.live.get(instance) != Some(slot.kind()) {
                    return Err(format!(
                        "Waiting for CLAP plugin {plugin_id}. Retry export shortly."
                    ));
                }
                if self.failed_restore.contains(instance) || self.host.is_missing(*instance) {
                    return Err(format!(
                        "Cannot export: CLAP plugin {plugin_id} is missing or its state could not be restored."
                    ));
                }
            }
        }
        // Active host edits enter the processor at the next block. A click
        // before that boundary must not silently capture the old value.
        for (&(instance, param), &value) in &self.requested {
            let params = self
                .host
                .generic_params(instance)
                .map_err(|e| e.to_string())?;
            if !params
                .iter()
                .any(|p| p.info.id == param && p.value == Some(value))
            {
                return Err("Waiting for plugin parameters. Retry export shortly.".into());
            }
        }
        let capture = self.host.capture_states_into_document(doc);
        if let Some(failure) = capture.failures.first() {
            return Err(format!("Cannot capture plugin state: {}", failure.error));
        }
        Ok(capture.document)
    }

    pub fn capture(
        &mut self,
        editor: &mut DocumentController,
        now: Instant,
        save: bool,
    ) -> Result<(), String> {
        if save && self.pending() {
            return Err("Plugins are restarting. Please retry the save shortly.".into());
        }
        if !save
            && (editor.undo_stack().in_gesture()
                || !self.dirty.iter().any(|(id, t)| {
                    now.saturating_duration_since(*t) >= QUIET
                        && !self.gestures.iter().any(|(g, _)| g == id)
                }))
        {
            return Ok(());
        }
        let old = editor.document().clone();
        let captured = self.host.capture_states_into_document(&old);
        if let Some(failure) = captured.failures.first() {
            return Err(format!("Cannot capture plugin state: {}", failure.error));
        }
        for (before, after) in slots(&old).zip(slots(&captured.document)) {
            let DeviceKind::Clap {
                instance, state, ..
            } = after.kind()
            else {
                continue;
            };
            if !save
                && (self
                    .dirty
                    .get(instance)
                    .is_none_or(|t| now.saturating_duration_since(*t) < QUIET)
                    || self.gestures.iter().any(|(id, _)| id == instance))
            {
                continue;
            }
            if before.kind() != after.kind() {
                editor.apply(ModelAction::Edit(EditCommand::SetPluginState {
                    device: before.id(),
                    state: state.clone(),
                }))?;
                self.live.insert(*instance, after.kind().clone());
            }
            self.dirty.remove(instance);
            self.requested.retain(|(id, _), _| id != instance);
        }
        Ok(())
    }
}

impl Drop for Plugins {
    fn drop(&mut self) {
        self.host.cancel_scan();
        // Session drops Audio (including its collector) before reaching here.
        loop {
            let _ = self.host.poll();
            if self.host.checked_out_instances().is_empty() {
                break;
            }
            std::thread::yield_now();
        }
        for id in self.live.keys() {
            self.host.close_editor(*id);
        }
    }
}
