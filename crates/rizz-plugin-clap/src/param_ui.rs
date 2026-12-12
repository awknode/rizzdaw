//! Format-independent, UI-consumable views of plugin parameters (R-PLUG-03).
//!
//! This module is **not** an egui view (those live in `rizz-ui`). It only
//! turns the plugin API into plain data that a generic device-panel control
//! can consume: metadata, current plain value, normalized control position,
//! and the plugin's own display text.
//!
//! CLAP does not expose a control taper for every parameter, so normalized
//! positions use a linear mapping. Stepped parameters are rounded when
//! denormalizing. Hosts that learn a better taper from a plugin-specific UI
//! should use that instead.

use rizz_core::plugin_api::{PluginInstance, PluginParamInfo};

/// Plain-data snapshot of one plugin parameter for a generic UI.
#[derive(Debug, Clone, PartialEq)]
pub struct GenericParam {
    /// Static metadata reported by the plugin.
    pub info: PluginParamInfo,
    /// Current plain value, if the plugin reports one.
    pub value: Option<f64>,
    /// Plugin-provided display text for [`Self::value`], if available.
    pub value_text: Option<String>,
    /// Linear normalized control position in `[0, 1]`.
    pub normalized: Option<f64>,
}

impl GenericParam {
    /// Whether the control should be editable in a generic UI.
    #[must_use]
    pub fn is_editable(&self) -> bool {
        !self.info.is_read_only
    }
}

/// Linear plain → normalized mapping, clamped to `[0, 1]`.
#[must_use]
pub fn normalize_param(info: &PluginParamInfo, value: f64) -> Option<f64> {
    if !(info.min.is_finite() && info.max.is_finite() && info.max > info.min && value.is_finite()) {
        return None;
    }
    Some(((value - info.min) / (info.max - info.min)).clamp(0.0, 1.0))
}

/// Linear normalized → plain mapping. Non-finite or out-of-range input is
/// clamped; stepped parameters are rounded to the nearest step.
#[must_use]
pub fn denormalize_param(info: &PluginParamInfo, normalized: f64) -> f64 {
    if !(info.min.is_finite() && info.max.is_finite() && info.max > info.min) {
        return info.default;
    }
    let n = if normalized.is_finite() {
        normalized.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut value = info.min + n * (info.max - info.min);
    if info.is_stepped {
        value = value.round();
    }
    value.clamp(info.min, info.max)
}

/// Snapshots every parameter reported by `instance` in the plugin's order.
/// Hidden parameters are included; their `info.is_hidden` flag lets the view
/// filter them without losing the plugin's ordering or ids.
#[must_use]
pub fn generic_params(instance: &dyn PluginInstance) -> Vec<GenericParam> {
    instance
        .params()
        .into_iter()
        .map(|info| {
            let value = instance.param_value(info.id);
            let value_text = value.and_then(|v| instance.param_value_text(info.id, v));
            let normalized = value.and_then(|v| normalize_param(&info, v));
            GenericParam {
                info,
                value,
                value_text,
                normalized,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(stepped: bool) -> PluginParamInfo {
        PluginParamInfo {
            id: 7,
            name: "Gain".into(),
            module: String::new(),
            min: 0.0,
            max: 2.0,
            default: 1.0,
            is_stepped: stepped,
            is_hidden: false,
            is_read_only: false,
        }
    }

    #[test]
    fn linear_mapping_clamps_and_rounds() {
        let i = info(false);
        assert_eq!(normalize_param(&i, 1.0), Some(0.5));
        assert_eq!(normalize_param(&i, -1.0), Some(0.0));
        assert_eq!(normalize_param(&i, 3.0), Some(1.0));
        assert_eq!(denormalize_param(&i, 0.5), 1.0);
        assert_eq!(denormalize_param(&i, -1.0), 0.0);
        assert_eq!(denormalize_param(&i, 2.0), 2.0);
        let stepped = info(true);
        assert_eq!(denormalize_param(&stepped, 0.26), 1.0);
        assert_eq!(denormalize_param(&stepped, 0.24), 0.0);
        let invalid = PluginParamInfo {
            max: f64::INFINITY,
            ..info(false)
        };
        assert_eq!(normalize_param(&invalid, 1.0), None);
        assert_eq!(denormalize_param(&invalid, 0.5), 1.0);
    }
}
