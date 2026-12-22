//! CLAP plug-in glue between `rizz-plugin-clap` and plan compilation.
//!
//! [`ClapPluginProvider`] is deliberately a very small adapter: all plugin
//! lifetime rules live in [`rizz_plugin_clap::host_service::PluginHostService`],
//! while all device carry-over and processor-retirement rules live in the
//! engine's plan compiler. Keeping those responsibilities separate is what
//! preserves plugin instances across recompiles instead of tearing them down.

use std::collections::BTreeSet;
use std::sync::Arc;

use rizz_core::plugin_api::PluginProcessor;
use rizz_core::{DeviceKind, DeviceSlot, Document, PluginInstanceId};
use rizz_plugin_clap::host_service::{PluginHostError, PluginHostService};

use crate::adapters::{PluginCheckoutError, PluginDevice, PluginProvider};

/// Engine-facing provider backed by the UI-thread [`PluginHostService`].
///
/// Construct it as a short-lived borrow of the app's service and pass it as
/// `&provider` to [`crate::compile`] or [`crate::recompile`]. Plan compilation
/// must run on the UI thread: CLAP instances are `!Send` and activation is a
/// main-thread operation. The borrow ends when compilation returns, so the app
/// can keep owning and mutating the service normally.
///
/// For an unchanged device, use [`crate::recompile`]. The compiler carries the
/// existing processor forward and does not call this provider again. Calling
/// full [`crate::compile`] or undoing a removal before retirement can fail
/// with [`crate::CompileIssueKind::ProcessorBusy`]. Keep the last submitted
/// plan and retry after the host reports `ProcessorReleased` for the instance.
#[derive(Clone, Copy)]
pub struct ClapPluginProvider<'a> {
    host: &'a PluginHostService,
}

impl std::fmt::Debug for ClapPluginProvider<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClapPluginProvider").finish_non_exhaustive()
    }
}

impl<'a> ClapPluginProvider<'a> {
    /// Creates a provider borrowing `host` for one compilation.
    #[must_use]
    pub fn new(host: &'a PluginHostService) -> Self {
        Self { host }
    }

    /// The backing host service.
    #[must_use]
    pub fn host(&self) -> &'a PluginHostService {
        self.host
    }

    /// Activates if needed and checks out the processor for `instance`.
    ///
    /// This is a convenience wrapper around the host service used by tests
    /// and by callers that need the structured error type rather than the
    /// stringified [`PluginProvider`] error.
    pub fn processor(
        &self,
        instance: PluginInstanceId,
        sample_rate: u32,
        max_block: usize,
    ) -> Result<(Box<dyn PluginProcessor>, u32), rizz_plugin_clap::host_service::PluginHostError>
    {
        self.host
            .processor_for_instance(instance, sample_rate, max_block)
            .map(|device| device.into_parts())
    }
}

impl PluginProvider for ClapPluginProvider<'_> {
    fn instrument_host(&self) -> Option<&PluginHostService> {
        Some(self.host)
    }

    fn processor(
        &self,
        slot: &DeviceSlot,
        sample_rate: u32,
        max_block: usize,
    ) -> Result<PluginDevice, String> {
        self.checkout(slot, sample_rate, max_block)
            .map_err(|err| match err {
                PluginCheckoutError::Busy(why) | PluginCheckoutError::Unavailable(why) => why,
            })
    }

    fn checkout(
        &self,
        slot: &DeviceSlot,
        sample_rate: u32,
        max_block: usize,
    ) -> Result<PluginDevice, PluginCheckoutError> {
        match slot.kind() {
            DeviceKind::Clap {
                instance,
                plugin_id,
                ..
            } => self
                .host
                .processor_for_instance(*instance, sample_rate, max_block)
                .map(|device| PluginDevice {
                    processor: device.processor,
                    latency_samples: device.latency_samples,
                })
                .map_err(|e| {
                    let message = format!("CLAP plugin '{plugin_id}' ({instance}): {e}");
                    match e {
                        PluginHostError::ProcessorBusy(_) => PluginCheckoutError::Busy(message),
                        _ => PluginCheckoutError::Unavailable(message),
                    }
                }),
            other => Err(PluginCheckoutError::Unavailable(format!(
                "unsupported plugin device kind {other:?}"
            ))),
        }
    }
}

/// Returns a copy of `doc` with every CLAP device slot whose instance is in
/// `instances` removed. This is the transitional document used by the plugin
/// restart workflow: compile/install it to make the engine retire the old
/// processor, wait for the host service's `RestartReady` event, then compile
/// the original/full document again.
///
/// Device removal is the correct transitional representation because the
/// compiler never carries a removed device forward. It does **not** discard
/// project state; use the original document for the final compile.
#[must_use]
pub fn without_plugin_instances(
    doc: &Document,
    instances: impl IntoIterator<Item = PluginInstanceId>,
) -> Document {
    let wanted: BTreeSet<PluginInstanceId> = instances.into_iter().collect();
    let keep = |slot: &Arc<DeviceSlot>| match slot.kind() {
        DeviceKind::Clap { instance, .. } => !wanted.contains(instance),
        _ => true,
    };
    let tracks = doc
        .tracks()
        .iter()
        .map(|track| {
            let devices: Vec<Arc<DeviceSlot>> = track
                .devices()
                .iter()
                .filter(|slot| keep(slot))
                .map(Arc::clone)
                .collect();
            if devices.len() == track.devices().len() {
                Arc::clone(track)
            } else {
                // A retirement plan temporarily hides the insert. Remove its
                // edge from this private projection before dropping the slot;
                // an orphan key would invalidate the plan. The project keeps
                // the original route for the replacement processor.
                let cleaned = crate::mix::v2::Patch::read(track)
                    .ok()
                    .and_then(|mut patch| {
                        let count = patch.device_keys.len();
                        for slot in track.devices().iter().filter(|slot| !keep(slot)) {
                            patch.disconnect_key(slot.id());
                        }
                        if patch.device_keys.len() == count {
                            return None;
                        }
                        patch.apply(track).ok()
                    });
                Arc::new(
                    cleaned
                        .unwrap_or_else(|| track.as_ref().clone())
                        .with_devices(devices),
                )
            }
        })
        .collect();
    let master_devices: Vec<Arc<DeviceSlot>> = doc
        .master()
        .devices()
        .iter()
        .filter(|slot| keep(slot))
        .map(Arc::clone)
        .collect();
    let mut out = doc.clone().with_tracks(tracks);
    if master_devices.len() != doc.master().devices().len() {
        out = out.with_master(Arc::new(
            doc.master().as_ref().clone().with_devices(master_devices),
        ));
    }
    out
}
