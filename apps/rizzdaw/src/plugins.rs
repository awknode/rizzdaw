//! Main-thread only. Processors leave this module through ClapPluginProvider.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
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
// Give an enabled processor several callbacks to consume its queue. A
// bypassed processor won't consume anything, so retire it immediately.
const PROCESS_GRACE: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Capture {
    Quiet,
    Checkpoint,
    Save,
}

struct Dirty {
    changed: Instant,
    waiting_since: Option<Instant>,
    failed: bool,
    slider_released: bool,
}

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
    isolated: Option<Vec<PathBuf>>,
    pub(crate) scanner: PathBuf,
    live: BTreeMap<Id, DeviceKind>,
    failed_restore: BTreeSet<Id>,
    requested: BTreeMap<(Id, u32), f64>,
    retiring: BTreeSet<Id>,
    restarting: BTreeSet<Id>,
    dirty: BTreeMap<Id, Dirty>,
    gestures: BTreeSet<(Id, u32)>,
    slider_drag: Option<Id>,
    pub(crate) last_touched: Option<(Id, u32)>,
    rebuild: bool,
    routing_changed: bool,
    pub warnings: Vec<String>,
}

impl Plugins {
    pub fn new(
        directory: PathBuf,
        scanner: PathBuf,
        folders: &[PathBuf],
        isolated: Option<Vec<PathBuf>>,
    ) -> Result<Self, String> {
        let (cache, initial) = if let Some(files) = &isolated {
            if !directory.is_absolute() || !scanner.is_absolute() || !scanner.is_file() {
                return Err("Expected absolute private profile and installed scanner".into());
            }
            Self::check_files(files)?;
            let cache = directory.join("isolated-clap-cache.json");
            if cache.is_symlink() {
                return Err("Expected a private plugin cache, not a symlink".into());
            }
            let mut initial = ScanCache::load(&cache).map_err(|e| e.to_string())?;
            // Restore can run before the worker publishes its results. Never
            // register a foreign or stale descriptor, even momentarily.
            initial.retain_paths(files);
            initial.entries.retain(|entry| {
                files.contains(&entry.key.path) && (entry.is_failed() || entry.is_current())
            });
            (cache, initial)
        } else {
            let cache = directory.join("clap-cache.json");
            let initial = ScanCache::load(&cache).unwrap_or_default();
            (cache, initial)
        };
        let host = PluginHostService::new_with_clap(initial);
        let mut plugins = Self {
            host,
            cache,
            isolated,
            scanner,
            live: BTreeMap::new(),
            failed_restore: BTreeSet::new(),
            requested: BTreeMap::new(),
            retiring: BTreeSet::new(),
            restarting: BTreeSet::new(),
            dirty: BTreeMap::new(),
            gestures: BTreeSet::new(),
            slider_drag: None,
            last_touched: None,
            rebuild: false,
            routing_changed: true,
            warnings: vec![],
        };
        let result = plugins.scan_with(folders, ChildScanner::new(&plugins.scanner).for_startup());
        if let Err(e) = result {
            if plugins.isolated.is_some() {
                return Err(e);
            }
            plugins.warnings.push(e);
        }
        Ok(plugins)
    }

    fn check_files(files: &[PathBuf]) -> Result<(), String> {
        for file in files {
            if !file.is_absolute()
                || file.to_str().is_none()
                || file.extension().is_none_or(|e| e != "clap")
                || !file.symlink_metadata().is_ok_and(|m| m.is_file())
            {
                return Err(format!(
                    "Expected absolute CLAP fixture file: {}",
                    file.display()
                ));
            }
        }
        Ok(())
    }

    pub fn scan(&mut self, folders: &[PathBuf]) {
        if let Err(e) = self.scan_with(folders, ChildScanner::new(&self.scanner)) {
            self.warnings.push(e);
        }
    }

    fn scan_with(&mut self, folders: &[PathBuf], scanner: ChildScanner) -> Result<(), String> {
        if self.host.scan_running() {
            return Ok(());
        }
        if let Some(files) = &self.isolated {
            Self::check_files(files)?;
            if !self.scanner.is_file() {
                return Err("Missing isolated plugin scanner".into());
            }
            self.host
                .configure_scanning(scanner, SearchPaths::new(), &self.cache);
            return self
                .host
                .start_scan_in_roots(files)
                .map_err(|e| e.to_string());
        }
        // Do not poison the failure cache if the CLI wasn't installed.
        if !self.scanner.is_file() {
            tracing::warn!("Missing plugin scanner {}", self.scanner.display());
            return Ok(());
        }
        self.host.configure_scanning(
            scanner,
            SearchPaths::new()
                .with_vst3_defaults()
                .user_folders(folders),
            &self.cache,
        );
        self.host.start_scan().map_err(|e| e.to_string())
    }

    pub fn pending(&self) -> bool {
        !self.restarting.is_empty() || !self.retiring.is_empty()
    }

    /// Undo can request an instance again after its removal plan has
    /// already been submitted. The dry predecessor alone cannot tell us.
    pub(crate) fn omits_requested_device(&self, doc: &Document) -> bool {
        self.pending()
            && slots(doc).any(|slot| {
                matches!(slot.kind(), DeviceKind::Clap { instance, .. }
                if self.restarting.contains(instance) || self.retiring.contains(instance))
            })
    }
    pub fn dirty(&self) -> bool {
        !self.dirty.is_empty()
    }
    pub fn take_rebuild(&mut self) -> bool {
        std::mem::take(&mut self.rebuild)
    }

    /// A restore can change which inserts accept key requests without
    /// changing any saved document fields or its edit generation.
    pub(crate) fn take_routing_change(&mut self) -> bool {
        std::mem::take(&mut self.routing_changed)
    }
    pub fn active(&self) -> bool {
        !self.live.is_empty() || self.pending() || self.host.scan_running()
    }

    pub fn transition(&self, doc: &Document) -> Option<Document> {
        self.pending()
            .then(|| without_plugin_instances(doc, self.restarting.union(&self.retiring).copied()))
    }

    fn remove(&mut self, id: Id) {
        self.routing_changed = true;
        self.live.remove(&id);
        self.failed_restore.remove(&id);
        self.requested.retain(|(instance, _), _| *instance != id);
        self.dirty.remove(&id);
        self.gestures.retain(|(instance, _)| *instance != id);
        if self.slider_drag == Some(id) {
            self.slider_drag = None;
        }
        self.restarting.remove(&id);
        self.host.close_editor(id);
        if self.host.remove_instance(id) == RemoveInstanceResult::PendingRetirement {
            self.retiring.insert(id);
        }
    }

    fn report(&mut self, instance: Id, outcome: RestoreOutcome) {
        self.routing_changed = true;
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
            self.routing_changed = true;
        }
        Ok(())
    }

    pub fn load(&mut self, doc: &Document) {
        self.last_touched = None;
        self.host.clear_instrument_authorizations();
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
        self.remember_states(ready);
    }

    // Collect replaces the editor document with the serialized snapshot. A
    // metadata refresh is not a reason to retire its still-live processors.
    pub fn remember_states(&mut self, doc: &Document) {
        for slot in slots(doc) {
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

    pub(crate) fn restart(&mut self, id: Id) -> Result<(), String> {
        if !self.live.contains_key(&id) || self.retiring.contains(&id) {
            return Ok(());
        }
        if !self.restarting.contains(&id) {
            if self.host.restart_instance(id).map_err(|e| e.to_string())?
                == RestartRequestResult::PendingRetirement
            {
                self.restarting.insert(id);
            }
            self.rebuild = true;
        }
        Ok(())
    }

    fn changed(&mut self, id: Id, now: Instant) {
        let revision = self.dirty.entry(id).or_insert(Dirty {
            changed: now,
            waiting_since: None,
            failed: false,
            slider_released: false,
        });
        revision.changed = now;
        revision.failed = false;
    }

    // Generic sliders have explicit gesture boundaries independent of the
    // native editor's CLAP notifications. A pause mid-drag isn't an edit end.
    pub fn slider_drag(&mut self, active: Option<Id>) {
        if self.slider_drag != active
            && let Some(id) = self.slider_drag
            && let Some(revision) = self.dirty.get_mut(&id)
        {
            revision.slider_released = true;
        }
        self.slider_drag = active;
    }

    pub fn requested_value(&self, id: Id, param: u32) -> Option<f64> {
        self.requested.get(&(id, param)).copied()
    }

    fn in_gesture(&self) -> bool {
        self.slider_drag.is_some() || !self.gestures.is_empty()
    }

    pub fn poll(&mut self, now: Instant) {
        for event in self.host.poll() {
            match event {
                Event::RestartRequested { instance } | Event::LatencyChanged { instance, .. }
                    if self.live.contains_key(&instance) =>
                {
                    if let Err(e) = self.restart(instance) {
                        self.warnings.push(e);
                    }
                }
                Event::RestartReady { instance } => {
                    self.restarting.remove(&instance);
                    self.rebuild = true;
                }
                Event::ProcessorReleased { instance } if !self.host.is_active(instance) => {
                    // Deactivation flushed the complete outstanding FIFO. Keep
                    // the revision dirty until capture *also* succeeds.
                    self.requested.retain(|(id, _), _| *id != instance);
                }
                Event::InstanceRemoved { instance }
                    if self.host.instance_plugin_id(instance).is_none() =>
                {
                    self.retiring.remove(&instance);
                    self.rebuild = true;
                }
                Event::StateDirty { instance } | Event::ParamValueChanged { instance, .. }
                    if self.live.contains_key(&instance) =>
                {
                    self.changed(instance, now);
                }
                Event::ParamGestureBegin { instance, param }
                    if self.live.contains_key(&instance) =>
                {
                    self.gestures.insert((instance, param));
                    self.last_touched = Some((instance, param));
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
                        self.rebuild = true;
                    }
                }
                Event::ScanWorkerLost => self
                    .warnings
                    .push("Plugin scan stopped. Retry in Settings.".into()),
                _ => (), // ProcessRequested: the stream already processes at device cadence.
            }
        }
    }

    pub fn set_param(&mut self, instance: Id, param: u32, value: f64) -> Result<(), String> {
        if !self.live.contains_key(&instance) {
            return Err("Plugin is being replaced. Retry shortly.".into());
        }
        self.host
            .set_param(instance, param, value)
            .map_err(|e| e.to_string())?;
        self.changed(instance, Instant::now());
        self.requested.insert((instance, param), value);
        self.last_touched = Some((instance, param));
        Ok(())
    }

    /// Export directly from the live instance, including changes that have
    /// not crossed the undo debounce. Never render a stale/default blob.
    pub fn capture_export(&self, doc: &Document) -> Result<Document, String> {
        if self.pending() || self.in_gesture() {
            return Err("Plugins are changing. Retry export shortly.".into());
        }
        for slot in slots(doc) {
            if let DeviceKind::Clap {
                instance,
                plugin_id,
                ..
            } = slot.kind()
            {
                let format = if plugin_id.starts_with("vst3:") {
                    "VST3"
                } else {
                    "CLAP"
                };
                if self.live.get(instance) != Some(slot.kind()) {
                    return Err(format!(
                        "Waiting for {format} plugin {plugin_id}. Retry export shortly."
                    ));
                }
                if self.failed_restore.contains(instance) || self.host.is_missing(*instance) {
                    return Err(format!(
                        "Cannot export: {format} plugin {plugin_id} is missing or its state could not be restored."
                    ));
                }
            }
        }
        // Only T-36's queue acknowledgement can tell us whether *all* edits
        // landed. Reading one parameter can miss overflow or a repeated value.
        let capture = self.host.capture_states_into_document(doc);
        if let Some(failure) = capture.failures.first() {
            return Err(format!("Cannot capture plugin state: {}", failure.error));
        }
        Ok(capture.document)
    }

    /// A pending result retains the entire edit set. Never keep a partial
    /// snapshot across frames: retry against the latest revisions, on this
    /// thread, with no poll or UI input between capture and commit.
    pub fn capture(
        &mut self,
        editor: &mut DocumentController,
        now: Instant,
        mode: Capture,
    ) -> Result<Option<Arc<Document>>, String> {
        let save = mode == Capture::Save;
        if mode != Capture::Quiet && self.in_gesture() {
            return Ok(None);
        }
        if !save && !self.dirty() {
            return Ok(Some(editor.document().clone()));
        }
        if self.pending() || (self.dirty() && editor.undo_stack().in_gesture()) {
            return Ok(None);
        }
        let due: BTreeSet<_> = self
            .dirty
            .iter()
            .filter_map(|(id, revision)| {
                (mode != Capture::Quiet
                    || (!revision.failed
                        && (revision.slider_released
                            || now.saturating_duration_since(revision.changed) >= QUIET)
                        && self.slider_drag != Some(*id)
                        && !self.gestures.iter().any(|(g, _)| g == id)))
                .then_some(*id)
            })
            .collect();
        if !save && due.is_empty() {
            return Ok(Some(editor.document().clone()));
        }
        let old = editor.document().clone();
        let captured = self.host.capture_states_into_document(&old);
        let mut waiting = false;
        for failure in &captured.failures {
            let id = failure.instance;
            if !save && !due.contains(&id) {
                continue;
            }
            // State errors do not distinguish pending edits. Only retry
            // while a real processor can have outstanding UI events. Once
            // retired, a further failure is a real save error, not a loop.
            if let Some(revision) = self.dirty.get_mut(&id) {
                if self.host.is_active(id) && self.requested.keys().any(|(i, _)| *i == id) {
                    let since = *revision.waiting_since.get_or_insert(now);
                    if now.saturating_duration_since(since) >= PROCESS_GRACE
                        || slots(&old).any(|slot| slot.id() == failure.device && !slot.enabled())
                    {
                        self.restart(id)?;
                    }
                    waiting = true;
                    continue;
                }
                revision.failed = true;
            }
            return Err(format!("Cannot capture plugin state: {}", failure.error));
        }
        if waiting {
            return Ok(None);
        }
        for (before, after) in slots(&old).zip(slots(&captured.document)) {
            let DeviceKind::Clap {
                instance, state, ..
            } = after.kind()
            else {
                continue;
            };
            // A save also refreshes runtime metadata (e.g. block counters).
            // Only user edits create history and invalidate redo.
            if !due.contains(instance) {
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
        Ok(Some(if save && captured.captured != 0 {
            Arc::new(captured.document)
        } else {
            editor.document().clone()
        }))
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
