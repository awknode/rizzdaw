//! Filter card projection. Rebuild from live plain values each frame.

mod curve;

pub use curve::{
    FILTER_MAX_DB, FILTER_MAX_HZ, FILTER_MIN_DB, FILTER_MIN_HZ, filter_db_to_y, filter_y_to_db,
    freq_to_norm, norm_to_freq,
};
use rizz_core::{edit::EditCommand, ids::DeviceId, params::ParamDesc};
use rizz_dsp::{FilterMode, FilterSettings, Slope, filter_params};

/// Coordinates are fractions of the graph, measured from the upper left.
#[derive(Debug, Clone, Copy)]
pub enum Intent<'a> {
    Drag([f32; 2]),
    Set { key: &'a str, value: f32 },
}

/// Immutable for the lifetime of one view pass. No drag or undo state here.
#[derive(Debug)]
pub struct FilterCard {
    device: DeviceId,
    enabled: bool,
    controls: Vec<(ParamDesc, f32)>,
}

impl FilterCard {
    #[must_use]
    pub fn new(device: DeviceId, enabled: bool, read: impl Fn(&str) -> Option<f32>) -> Self {
        let controls = filter_params()
            .iter()
            .map(|d| (*d, d.clamp(read(d.key).unwrap_or(d.default))))
            .collect();
        Self {
            device,
            enabled,
            controls,
        }
    }

    /// Descriptor order is also tab order.
    #[must_use]
    pub fn controls(&self) -> &[(ParamDesc, f32)] {
        &self.controls
    }

    #[must_use]
    pub fn settings(&self) -> FilterSettings {
        settings_from(|key| {
            self.controls
                .iter()
                .find(|(d, _)| d.key == key)
                .map(|(_, v)| *v)
        })
    }

    /// Forward all commands from a sample together to the existing gesture tracker.
    #[must_use]
    pub fn commands(&self, intent: Intent<'_>) -> Vec<EditCommand> {
        if !self.enabled {
            return Vec::new();
        }
        let set = |key: &str, value| EditCommand::SetParam {
            device: self.device,
            key: key.to_owned(),
            value,
        };
        match intent {
            Intent::Drag(point) => {
                let s = self.settings();
                let gain = filter_uses_gain(s.mode).then_some(s.gain_db);
                curve::changes(point, s.freq_hz, gain)
                    .into_iter()
                    .flatten()
                    .map(|(key, value)| set(key, value))
                    .collect()
            }
            Intent::Set { key, value } => {
                let Some((desc, old)) = self.controls.iter().find(|(d, _)| d.key == key) else {
                    return Vec::new();
                };
                let next = desc.clamp(value);
                if value.is_finite() && next != *old {
                    vec![set(key, next)]
                } else {
                    Vec::new()
                }
            }
        }
    }
}

pub(crate) fn settings_from(read: impl Fn(&str) -> Option<f32>) -> FilterSettings {
    let value = |key: &str| {
        filter_params()
            .iter()
            .find(|d| d.key == key)
            .map_or(0.0, |d| d.clamp(read(key).unwrap_or(d.default)))
    };
    FilterSettings {
        mode: FilterMode::from_index(value("mode")),
        freq_hz: value("freq_hz"),
        q: value("q"),
        gain_db: value("gain_db"),
        slope: Slope::from_index(value("slope")),
    }
}

#[must_use]
pub fn filter_uses_gain(mode: FilterMode) -> bool {
    matches!(
        mode,
        FilterMode::Peak | FilterMode::LowShelf | FilterMode::HighShelf
    )
}

/// (Hz, exact dB, normalized x, normalized y) for the existing painter.
#[must_use]
pub fn filter_curve_samples(
    settings: &FilterSettings,
    sample_rate: u32,
    count: usize,
) -> Vec<(f32, f32, f32, f32)> {
    let count = count.max(2);
    (0..count)
        .map(|i| {
            let x = i as f32 / (count - 1) as f32;
            let f = norm_to_freq(x);
            let db = settings.magnitude_db(f, sample_rate.max(1));
            (f, db, x, filter_db_to_y(db))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_mode_controls_axes_and_commands_keep_identity() {
        let id = DeviceId::from_u128(7);
        for mode in 0..7 {
            let card = FilterCard::new(id, true, |key| (key == "mode").then_some(mode as f32));
            let edits = card.commands(Intent::Drag([0.0, 0.25]));
            let mut expected = vec![EditCommand::SetParam {
                device: id,
                key: "freq_hz".into(),
                value: 20.0,
            }];
            if mode >= 4 {
                expected.push(EditCommand::SetParam {
                    device: id,
                    key: "gain_db".into(),
                    value: 12.0,
                });
            }
            assert_eq!(edits, expected);
        }
    }

    #[test]
    fn descriptor_defaults_clamping_and_bypass() {
        let id = DeviceId::from_u128(8);
        let card = FilterCard::new(id, true, |_| None);
        assert_eq!(card.settings(), FilterSettings::default());
        let set = Intent::Set {
            key: "q",
            value: 30.0,
        };
        assert_eq!(
            card.commands(set),
            [EditCommand::SetParam {
                device: id,
                key: "q".into(),
                value: 18.0
            }]
        );
        for (key, value) in [("unknown", 1.0), ("q", f32::NAN), ("mode", 0.1)] {
            assert!(card.commands(Intent::Set { key, value }).is_empty());
        }
        let off = FilterCard::new(id, false, |_| None);
        assert!(off.commands(set).is_empty());
        assert!(off.commands(Intent::Drag([0.0, 0.0])).is_empty());
    }
}
