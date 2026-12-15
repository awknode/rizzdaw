//! Plain input data for the device-chain view.
//!
//! T-22 projects `Document` device slots, engine `ParamBlock` values, latency
//! reports and per-device meter slots into these structs. The view itself does
//! not depend on `rizz_engine` or on the Wave-2 UI model.

use rizz_core::document::{BuiltinKind, DeviceKind};
use rizz_core::edit::{DeviceTarget, EditCommand};
use rizz_core::ids::{DeviceId, PluginInstanceId};
use rizz_core::params::ParamDesc;

/// One UI snapshot for a device. Absence means no host reading. Traces
/// contain simultaneous (bipolar LFO, cutoff Hz) pairs, oldest first.
#[derive(Clone, Debug, PartialEq)]
pub enum BassReading {
    SquashDb([f32; 3]),
    PumpTick(f64),
    AutoFilter(std::sync::Arc<[(f32, f32)]>),
    CrushWet(f32),
}

/// One live parameter: its immutable descriptor plus its current plain value.
///
/// `value` must be the same value the audio thread is moving towards (normally
/// read from the device's atomic `ParamBlock` slot), not a stale document-only
/// copy. Descriptor order is significant because it is the chain/card order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceParamData {
    /// Normalized lower limit, pre-modulation base and upper limit from the active plan.
    pub modulation: Option<[f32; 3]>,
    /// Static parameter descriptor (range, unit, scale, choices).
    pub desc: ParamDesc,
    /// Current plain value.
    pub value: f32,
}

/// Live compressor-only meter data (R-UI-04).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompressorLiveData {
    /// Current detector input level in dBFS, used for the operating-point dot.
    pub detector_input_db: f32,
    /// Current gain reduction in dB, positive (the compressor meter slot).
    pub gain_reduction_db: f32,
}

/// One device card in a chain.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceCardData {
    /// Stable document/device-instance id.
    pub id: DeviceId,
    /// Stable type string (`builtin.filter`, or a UI-facing plugin type such
    /// as `clap:<plugin-id>`). Builtins use [`BuiltinKind::type_str`].
    pub type_id: String,
    /// Display title.
    pub title: String,
    /// Enabled means not bypassed. Bypass emits `EditCommand::SetDeviceEnabled`.
    pub enabled: bool,
    /// Live parameter descriptors and values.
    pub params: Vec<DeviceParamData>,
    /// Reported device latency in samples (R-DSP-04). Builtins are zero in
    /// Phase 1; plugins can be non-zero. The UI displays but never compensates.
    pub latency_samples: u32,
    /// Compressor live meter data, present for compressor devices.
    pub compressor: Option<CompressorLiveData>,
    /// Actual aligned key input: source identity and stereo peak in linear units.
    /// An absent reading is distinct from a connected but silent source.
    pub key_peak: Option<(rizz_core::TrackId, f32)>,
}

impl DeviceCardData {
    /// Builds a card for a built-in kind using its descriptor table.
    #[must_use]
    pub fn builtin(id: DeviceId, kind: BuiltinKind, values: &[(String, f32)]) -> Self {
        let params = rizz_dsp::builtin_params(kind)
            .iter()
            .filter(|p| kind != BuiltinKind::Delay || p.key != "bpm")
            .map(|desc| {
                let value = values
                    .iter()
                    .find(|(k, _)| k == desc.key)
                    .map_or(desc.default, |(_, v)| desc.clamp(*v));
                DeviceParamData {
                    desc: *desc,
                    value,
                    modulation: None,
                }
            })
            .collect();
        let title = match kind {
            BuiltinKind::GainPan => "Gain / Pan",
            kind => kind.label(),
        }
        .to_owned();
        Self {
            id,
            type_id: kind.type_str().to_owned(),
            title,
            enabled: true,
            params,
            latency_samples: 0,
            key_peak: None,
            compressor: (kind == BuiltinKind::Compressor).then_some(CompressorLiveData {
                detector_input_db: -60.0,
                gain_reduction_db: 0.0,
            }),
        }
    }

    /// Looks up a parameter by key.
    #[must_use]
    pub fn param(&self, key: &str) -> Option<&DeviceParamData> {
        self.params.iter().find(|p| p.desc.key == key)
    }

    /// Mutable parameter lookup used by the demo adapter.
    #[must_use]
    pub fn param_mut(&mut self, key: &str) -> Option<&mut DeviceParamData> {
        self.params.iter_mut().find(|p| p.desc.key == key)
    }
}

/// What kind of device a picker entry inserts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DevicePickerKind {
    /// A built-in processor.
    Builtin(BuiltinKind),
    /// A CLAP plugin. The model may scan/enumerate these; the view treats the
    /// id as opaque data.
    Clap {
        /// Published CLAP plugin id.
        plugin_id: String,
    },
}

/// One entry in the "+" insertion picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevicePickerEntry {
    /// Display name.
    pub name: String,
    /// Insertable device kind.
    pub kind: DevicePickerKind,
}

impl DevicePickerEntry {
    /// A built-in picker entry.
    #[must_use]
    pub fn builtin(kind: BuiltinKind) -> Self {
        let name = match kind {
            BuiltinKind::GainPan => "Gain / Pan",
            kind => kind.label(),
        }
        .to_owned();
        Self {
            name,
            kind: DevicePickerKind::Builtin(kind),
        }
    }

    /// A CLAP picker entry.
    #[must_use]
    pub fn clap(plugin_id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: DevicePickerKind::Clap {
                plugin_id: plugin_id.into(),
            },
        }
    }

    /// Creates a fresh `AddDevice` command for this entry. The command carries
    /// freshly generated device and plugin-instance ids, keeping `apply` pure.
    #[must_use]
    pub fn add_command(&self, target: DeviceTarget, index: usize) -> EditCommand {
        let id = DeviceId::new();
        let kind = match &self.kind {
            DevicePickerKind::Builtin(kind) => DeviceKind::Builtin(*kind),
            DevicePickerKind::Clap { plugin_id } => DeviceKind::Clap {
                plugin_id: plugin_id.clone(),
                plugin_name: self.name.clone(),
                instance: PluginInstanceId::new(),
                state: None,
            },
        };
        EditCommand::AddDevice {
            target,
            index,
            id,
            kind,
        }
    }
}

/// Complete input snapshot of one device chain.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceChainData {
    /// Chain owner in the document.
    pub target: DeviceTarget,
    /// Human-readable owner label (`None` for master).
    pub owner_name: Option<String>,
    /// Engine sample rate used for response curves.
    pub sample_rate: u32,
    /// Devices in chain order.
    pub devices: Vec<DeviceCardData>,
    /// Builtins plus scanned plugin entries offered by the "+" picker.
    pub available_devices: Vec<DevicePickerEntry>,
}

/// Deterministic fake data used by demos, snapshots and interaction tests.
///
/// This is intentionally data generation only; it is not a model and performs
/// no undo/document behaviour. The ids are stable for a given seed so egui
/// widget state and tests remain deterministic.
pub struct FakeDeviceData;

impl FakeDeviceData {
    /// A realistic three-device chain: Gain/Pan → peak Filter → Compressor.
    #[must_use]
    pub fn chain(target: DeviceTarget, seed: u128) -> DeviceChainData {
        let gain = DeviceCardData::builtin(
            DeviceId::from_u128(seed.wrapping_add(1)),
            BuiltinKind::GainPan,
            &[("gain_db".to_owned(), -1.5), ("pan".to_owned(), 0.15)],
        );
        let filter = DeviceCardData::builtin(
            DeviceId::from_u128(seed.wrapping_add(2)),
            BuiltinKind::Filter,
            &[
                ("mode".to_owned(), 4.0),
                ("freq_hz".to_owned(), 1250.0),
                ("q".to_owned(), 1.2),
                ("gain_db".to_owned(), 5.0),
            ],
        );
        let mut compressor = DeviceCardData::builtin(
            DeviceId::from_u128(seed.wrapping_add(3)),
            BuiltinKind::Compressor,
            &[
                ("threshold_db".to_owned(), -20.0),
                ("ratio".to_owned(), 4.0),
                ("knee_db".to_owned(), 6.0),
                ("attack_ms".to_owned(), 10.0),
                ("release_ms".to_owned(), 120.0),
                ("makeup_db".to_owned(), 2.0),
            ],
        );
        compressor.compressor = Some(CompressorLiveData {
            detector_input_db: -14.0,
            gain_reduction_db: 3.2,
        });
        DeviceChainData {
            target,
            owner_name: Some("Demo track".to_owned()),
            sample_rate: 48_000,
            devices: vec![gain, filter, compressor],
            available_devices: vec![
                DevicePickerEntry::builtin(BuiltinKind::GainPan),
                DevicePickerEntry::builtin(BuiltinKind::Filter),
                DevicePickerEntry::builtin(BuiltinKind::Compressor),
                DevicePickerEntry::clap("com.example.demo-delay", "Demo Delay"),
            ],
        }
    }

    /// A single built-in card with deterministic id `seed`.
    #[must_use]
    pub fn card(kind: BuiltinKind, seed: u128) -> DeviceCardData {
        DeviceCardData::builtin(DeviceId::from_u128(seed), kind, &[])
    }
}

/// Applies a device-chain edit to view-local data.
///
/// This helper exists for demos and interaction tests while T-22 owns the real
/// document application. It is not an undo implementation and performs no
/// validation beyond ignoring commands that do not address this chain.
pub fn apply_command_to_data(chain: &mut DeviceChainData, cmd: &EditCommand) {
    match cmd {
        EditCommand::AddDevice {
            target,
            index,
            id,
            kind,
        } if *target == chain.target => {
            let at = (*index).min(chain.devices.len());
            let card = match kind {
                DeviceKind::Builtin(kind) => DeviceCardData::builtin(*id, *kind, &[]),
                DeviceKind::Clap {
                    plugin_id,
                    plugin_name,
                    ..
                } => DeviceCardData {
                    id: *id,
                    type_id: format!("clap:{plugin_id}"),
                    title: plugin_name.clone(),
                    enabled: true,
                    params: Vec::new(),
                    latency_samples: 0,
                    compressor: None,
                    key_peak: None,
                },
            };
            chain.devices.insert(at, card);
        }
        EditCommand::RemoveDevice { device } => {
            chain.devices.retain(|d| d.id != *device);
        }
        EditCommand::MoveDevice {
            device,
            target,
            index,
        } if *target == chain.target => {
            if let Some(from) = chain.devices.iter().position(|d| d.id == *device) {
                let d = chain.devices.remove(from);
                chain.devices.insert((*index).min(chain.devices.len()), d);
            }
        }
        EditCommand::SetDeviceEnabled { device, enabled } => {
            if let Some(d) = chain.devices.iter_mut().find(|d| d.id == *device) {
                d.enabled = *enabled;
            }
        }
        EditCommand::SetParam { device, key, value } => {
            if let Some(d) = chain.devices.iter_mut().find(|d| d.id == *device)
                && let Some(p) = d.param_mut(key)
            {
                p.value = p.desc.clamp(*value);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::ids::TrackId;

    #[test]
    fn fake_chain_has_builtins_picker_and_live_compressor_data() {
        let c = FakeDeviceData::chain(DeviceTarget::Track(TrackId::from_u128(9)), 100);
        assert_eq!(c.devices.len(), 3);
        assert_eq!(c.devices[1].type_id, "builtin.filter");
        assert!(c.devices[2].compressor.is_some());
        assert!(c.available_devices.len() >= 4);
    }

    #[test]
    fn local_adapter_applies_param_enable_move_remove() {
        let mut c = FakeDeviceData::chain(DeviceTarget::Master, 100);
        let filter = c.devices[1].id;
        apply_command_to_data(
            &mut c,
            &EditCommand::SetParam {
                device: filter,
                key: "freq_hz".to_owned(),
                value: 500.0,
            },
        );
        assert_eq!(c.devices[1].param("freq_hz").unwrap().value, 500.0);
        apply_command_to_data(
            &mut c,
            &EditCommand::SetDeviceEnabled {
                device: filter,
                enabled: false,
            },
        );
        assert!(!c.devices[1].enabled);
        apply_command_to_data(
            &mut c,
            &EditCommand::MoveDevice {
                device: filter,
                target: DeviceTarget::Master,
                index: 0,
            },
        );
        assert_eq!(c.devices[0].id, filter);
        apply_command_to_data(&mut c, &EditCommand::RemoveDevice { device: filter });
        assert_eq!(c.devices.len(), 2);
    }
}
