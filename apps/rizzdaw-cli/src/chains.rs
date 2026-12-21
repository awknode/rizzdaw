//! Portable, native-only chains shared by desktop and agent edits. No plugin
//! state, file paths or source track IDs can be smuggled into an insert.
use rizz_core::{
    BuiltinKind, DeviceId, DeviceKind, DeviceSlot,
    edit::{DeviceTarget, EditCommand},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    #[serde(rename = "type")]
    kind: String,
    enabled: bool,
    params: BTreeMap<String, f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chain {
    version: u32,
    stages: Vec<Stage>,
}

impl Chain {
    pub fn factory(name: &str) -> Result<Self, String> {
        let (_, _, recipe) = rizz_dsp::chains::FACTORY
            .iter()
            .find(|(_, n, _)| *n == name)
            .ok_or("Unknown factory chain")?;
        let stages = recipe
            .iter()
            .map(|(k, settings)| Stage {
                kind: k.type_str().into(),
                enabled: true,
                params: settings.iter().map(|&(key, v)| (key.into(), v)).collect(),
            })
            .collect();
        Ok(Self { version: 1, stages })
    }

    pub fn capture<'a>(slots: impl Iterator<Item = &'a DeviceSlot>) -> Result<Self, String> {
        let mut stages = Vec::new();
        for slot in slots {
            let DeviceKind::Builtin(kind) = slot.kind() else {
                return Err(
                    "Choose a native device or a chain containing only built-in effects".into(),
                );
            };
            stages.push(Stage {
                kind: kind.type_str().into(),
                enabled: slot.enabled(),
                params: slot.params().iter().map(|(k, v)| (k.into(), v)).collect(),
            });
        }
        let chain = Self { version: 1, stages };
        chain.validate()?;
        Ok(chain)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 || !(1..=32).contains(&self.stages.len()) {
            return Err("Expected a v1 chain with 1–32 effects".into());
        }
        for stage in &self.stages {
            let kind = BuiltinKind::from_type_str(&stage.kind)
                .filter(|&kind| !rizz_dsp::builtin_params(kind).is_empty())
                .ok_or("Unsupported effect")?;
            for (key, &value) in &stage.params {
                let d = rizz_dsp::builtin_params(kind)
                    .iter()
                    .find(|d| d.key == key)
                    .ok_or_else(|| format!("Unknown {} control: {key}", kind.label()))?;
                if !value.is_finite()
                    || value != d.clamp(value)
                    || (d.is_discrete() && value.fract() != 0.)
                    || (kind == BuiltinKind::Delay && key == "bpm")
                {
                    return Err(format!("Invalid value for {} · {key}", kind.label()));
                }
            }
        }
        Ok(())
    }

    pub fn append(&self, target: DeviceTarget, base: usize) -> Result<Vec<EditCommand>, String> {
        self.validate()?;
        let mut edits = Vec::new();
        for (index, stage) in self.stages.iter().enumerate() {
            let kind = BuiltinKind::from_type_str(&stage.kind).ok_or("Unknown effect")?;
            let id = DeviceId::new();
            edits.push(EditCommand::AddDevice {
                target,
                index: base + index,
                id,
                kind: DeviceKind::Builtin(kind),
            });
            if !stage.enabled {
                edits.push(EditCommand::SetDeviceEnabled {
                    device: id,
                    enabled: false,
                });
            }
            for (key, &value) in &stage.params {
                edits.push(EditCommand::SetParam {
                    device: id,
                    key: key.clone(),
                    value,
                });
            }
        }
        Ok(edits)
    }

    pub fn recipe(&self, track: Option<&str>) -> Result<serde_json::Value, String> {
        self.validate()?;
        let mut actions = Vec::new();
        for stage in &self.stages {
            let mut action =
                serde_json::json!({"op":"insert","type":stage.kind,"enabled":stage.enabled});
            action["track"] = serde_json::json!(track);
            if !stage.params.is_empty() {
                action["params"] = serde_json::json!(stage.params);
            }
            actions.push(action);
        }
        Ok(serde_json::json!({"version":1,"actions":actions}))
    }
}
