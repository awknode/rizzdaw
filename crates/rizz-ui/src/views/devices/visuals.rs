//! Device-specific visual mathematics and painting (R-UI-04).
//!
//! The filter curve is computed directly from
//! `rizz_dsp::FilterSettings::magnitude_db`; it is not a hand-drawn
//! approximation. The compressor transfer curve uses
//! `rizz_dsp::static_curve_gain_db` over a dB grid.

use egui::{Color32, Pos2, Rect, Stroke, StrokeKind, Ui};

use rizz_core::params::ParamDesc;
use rizz_dsp::{FilterMode, FilterSettings, Slope, static_curve_gain_db};

use super::data::{CompressorLiveData, DeviceParamData};
use crate::theme::{
    self, ACCENT_A, BG, DANGER, RADIUS_CONTROL, STROKE, SUCCESS, TEXT, TEXT_DIM, WARNING,
    lerp_color,
};

/// Lowest display frequency (R-DSP-02 range).
pub const FILTER_MIN_HZ: f32 = 20.0;
/// Highest display frequency (R-DSP-02 range).
pub const FILTER_MAX_HZ: f32 = 20_000.0;
/// Top of the filter gain display in dB.
pub const FILTER_MAX_DB: f32 = 24.0;
/// Bottom of the filter gain display in dB.
pub const FILTER_MIN_DB: f32 = -24.0;
/// Maximum gain reduction shown by the compressor meter.
pub const GR_METER_MAX_DB: f32 = 24.0;

/// Log-frequency normalized position, 0 at 20 Hz and 1 at 20 kHz.
#[must_use]
pub fn freq_to_norm(freq_hz: f32) -> f32 {
    (freq_hz.clamp(FILTER_MIN_HZ, FILTER_MAX_HZ) / FILTER_MIN_HZ).log2()
        / (FILTER_MAX_HZ / FILTER_MIN_HZ).log2()
}

/// Inverse of [`freq_to_norm`].
#[must_use]
pub fn norm_to_freq(t: f32) -> f32 {
    FILTER_MIN_HZ * (FILTER_MAX_HZ / FILTER_MIN_HZ).powf(t.clamp(0.0, 1.0))
}

/// Maps filter dB to a normalized graph y coordinate (0 = top, 1 = bottom).
#[must_use]
pub fn filter_db_to_y(db: f32) -> f32 {
    (FILTER_MAX_DB - db.clamp(FILTER_MIN_DB, FILTER_MAX_DB)) / (FILTER_MAX_DB - FILTER_MIN_DB)
}

/// Inverse of [`filter_db_to_y`].
#[must_use]
pub fn filter_y_to_db(y: f32) -> f32 {
    FILTER_MAX_DB - y.clamp(0.0, 1.0) * (FILTER_MAX_DB - FILTER_MIN_DB)
}

/// Finds a parameter value by key, falling back to its descriptor default.
#[must_use]
pub fn param_value(params: &[DeviceParamData], key: &str) -> Option<f32> {
    params.iter().find(|p| p.desc.key == key).map(|p| p.value)
}

fn value_or_default(descs: &'static [ParamDesc], params: &[DeviceParamData], key: &str) -> f32 {
    param_value(params, key)
        .or_else(|| descs.iter().find(|d| d.key == key).map(|d| d.default))
        .unwrap_or(0.0)
}

/// Builds filter settings from card parameter data.
#[must_use]
pub fn filter_settings(params: &[DeviceParamData]) -> FilterSettings {
    let descs = rizz_dsp::filter_params();
    FilterSettings {
        mode: FilterMode::from_index(value_or_default(descs, params, "mode")),
        freq_hz: value_or_default(descs, params, "freq_hz"),
        q: value_or_default(descs, params, "q"),
        gain_db: value_or_default(descs, params, "gain_db"),
        slope: Slope::from_index(value_or_default(descs, params, "slope")),
    }
}

/// Whether the current filter mode uses its `gain_db` parameter.
#[must_use]
pub fn filter_uses_gain(mode: FilterMode) -> bool {
    matches!(
        mode,
        FilterMode::Peak | FilterMode::LowShelf | FilterMode::HighShelf
    )
}

/// The exact magnitude used by the filter response curve at `freq_hz`.
///
/// This function deliberately delegates to `FilterSettings::magnitude_db`; the
/// acceptance test samples it at five frequencies and compares against the DSP
/// crate, guarding against a visual approximation drifting from the processor.
#[must_use]
pub fn filter_curve_db(settings: &FilterSettings, freq_hz: f32, sample_rate: u32) -> f32 {
    settings.magnitude_db(freq_hz, sample_rate.max(1))
}

/// Samples the filter response curve at `count` log-spaced frequencies.
///
/// Returned tuples are `(frequency_hz, exact_db, x_norm, y_norm)`.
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
            let db = filter_curve_db(settings, f, sample_rate);
            (f, db, x, filter_db_to_y(db))
        })
        .collect()
}

/// Normalized filter handle position: horizontal = frequency, vertical = gain.
#[must_use]
pub fn filter_handle_norm(settings: &FilterSettings) -> Pos2 {
    Pos2::new(
        freq_to_norm(settings.freq_hz),
        filter_db_to_y(settings.gain_db),
    )
}

/// Paints the filter response curve and its drag handle.
pub fn paint_filter_curve(
    ui: &Ui,
    rect: Rect,
    settings: &FilterSettings,
    sample_rate: u32,
    enabled: bool,
) {
    let p = ui.painter();
    p.rect(
        rect,
        RADIUS_CONTROL,
        BG,
        Stroke::new(1.0, STROKE),
        StrokeKind::Inside,
    );
    for f in [100.0f32, 1000.0, 10_000.0] {
        let x = rect.left() + rect.width() * freq_to_norm(f);
        p.vline(
            theme::snap(p, x),
            rect.y_range(),
            Stroke::new(1.0, Color32::from_white_alpha(8)),
        );
    }
    for db in [12.0f32, 0.0, -12.0] {
        let y = rect.top() + rect.height() * filter_db_to_y(db);
        p.hline(
            rect.x_range(),
            theme::snap(p, y),
            Stroke::new(
                1.0,
                if db == 0.0 {
                    Color32::from_white_alpha(18)
                } else {
                    Color32::from_white_alpha(7)
                },
            ),
        );
    }
    let pts: Vec<Pos2> = filter_curve_samples(settings, sample_rate, 128)
        .into_iter()
        .map(|(_, _, x, y)| {
            Pos2::new(
                rect.left() + x * rect.width(),
                rect.top() + y * rect.height(),
            )
        })
        .collect();
    theme::paint_gradient_polyline(p, &pts, 2.0, if enabled { 1.0 } else { 0.28 });

    let h = filter_handle_norm(settings);
    let pos = Pos2::new(
        rect.left() + h.x * rect.width(),
        rect.top() + h.y * rect.height(),
    );
    let fill = if enabled {
        TEXT
    } else {
        TEXT_DIM.gamma_multiply(0.45)
    };
    p.circle(pos, 5.5, fill, Stroke::new(2.0, ACCENT_A));
    if !filter_uses_gain(settings.mode) {
        // In pass/notch modes vertical gain has no meaning; show that the
        // handle is frequency-only with a small horizontal tick.
        p.line_segment(
            [pos + egui::vec2(-8.0, 0.0), pos + egui::vec2(8.0, 0.0)],
            Stroke::new(1.0, TEXT_DIM.gamma_multiply(0.55)),
        );
    }
}

/// Compressor static output level in dB (before makeup) for input `x_db`.
#[must_use]
pub fn compressor_static_output_db(x_db: f32, threshold_db: f32, ratio: f32, knee_db: f32) -> f32 {
    x_db + static_curve_gain_db(x_db, threshold_db, ratio, knee_db)
}

/// Reads compressor parameters with descriptor defaults as fallback.
#[must_use]
pub fn compressor_knobs(params: &[DeviceParamData]) -> (f32, f32, f32, f32) {
    let descs = rizz_dsp::compressor_params();
    (
        value_or_default(descs, params, "threshold_db"),
        value_or_default(descs, params, "ratio"),
        value_or_default(descs, params, "knee_db"),
        value_or_default(descs, params, "makeup_db"),
    )
}

/// Samples the compressor static transfer curve over the `[-60, 0]` dB grid.
#[must_use]
pub fn compressor_transfer_samples(
    threshold_db: f32,
    ratio: f32,
    knee_db: f32,
    count: usize,
) -> Vec<(f32, f32)> {
    let count = count.max(2);
    (0..count)
        .map(|i| {
            let x = -60.0 + 60.0 * i as f32 / (count - 1) as f32;
            (
                x,
                compressor_static_output_db(x, threshold_db, ratio, knee_db),
            )
        })
        .collect()
}

fn transfer_map(rect: Rect, input_db: f32, output_db: f32) -> Pos2 {
    Pos2::new(
        rect.left() + rect.width() * (input_db + 60.0).clamp(0.0, 60.0) / 60.0,
        rect.bottom() - rect.height() * (output_db + 60.0).clamp(0.0, 60.0) / 60.0,
    )
}

/// Paints the compressor transfer curve, operating point and gain-reduction meter.
pub fn paint_compressor_visual(
    ui: &Ui,
    curve_rect: Rect,
    meter_rect: Rect,
    params: &[DeviceParamData],
    live: Option<CompressorLiveData>,
    enabled: bool,
) {
    let (threshold, ratio, knee, _makeup) = compressor_knobs(params);
    let p = ui.painter();
    p.rect(
        curve_rect,
        RADIUS_CONTROL,
        BG,
        Stroke::new(1.0, STROKE),
        StrokeKind::Inside,
    );
    p.line_segment(
        [
            transfer_map(curve_rect, -60.0, -60.0),
            transfer_map(curve_rect, 0.0, 0.0),
        ],
        Stroke::new(1.0, Color32::from_white_alpha(14)),
    );
    for db in [-45.0f32, -30.0, -15.0] {
        let a = transfer_map(curve_rect, db, -60.0);
        let b = transfer_map(curve_rect, db, 0.0);
        p.vline(
            theme::snap(p, a.x),
            curve_rect.y_range(),
            Stroke::new(1.0, Color32::from_white_alpha(7)),
        );
        p.hline(
            curve_rect.x_range(),
            theme::snap(p, b.y),
            Stroke::new(1.0, Color32::from_white_alpha(7)),
        );
    }
    let pts: Vec<Pos2> = compressor_transfer_samples(threshold, ratio, knee, 96)
        .into_iter()
        .map(|(x, y)| transfer_map(curve_rect, x, y))
        .collect();
    theme::paint_gradient_polyline(p, &pts, 2.0, if enabled { 1.0 } else { 0.3 });

    if let Some(live) = live {
        let x = live.detector_input_db.clamp(-60.0, 0.0);
        let y = compressor_static_output_db(x, threshold, ratio, knee);
        let dot = transfer_map(curve_rect, x, y);
        p.circle_filled(dot, 3.5, if enabled { TEXT } else { TEXT_DIM });
        p.circle_stroke(dot, 5.5, Stroke::new(1.0, ACCENT_A));

        // Gain-reduction meter: positive dB downward reduction, shown as a
        // falling-style vertical bar with a warning colour at large reduction.
        p.rect(
            meter_rect,
            2,
            BG,
            Stroke::new(1.0, STROKE),
            StrokeKind::Inside,
        );
        let amount = (live.gain_reduction_db.max(0.0) / GR_METER_MAX_DB).clamp(0.0, 1.0);
        if amount > 0.0 {
            let fill_h = meter_rect.height() * amount;
            let fill = Rect::from_min_max(
                Pos2::new(meter_rect.left(), meter_rect.bottom() - fill_h),
                meter_rect.max,
            );
            let c = if live.gain_reduction_db > 12.0 {
                DANGER
            } else if live.gain_reduction_db > 6.0 {
                WARNING
            } else {
                lerp_color(SUCCESS, theme::ACCENT_B, amount * 0.6)
            };
            p.rect_filled(fill, 2, c.gamma_multiply(if enabled { 0.9 } else { 0.3 }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_frequency_mapping_round_trips() {
        for f in [20.0f32, 100.0, 1000.0, 6324.0, 20_000.0] {
            let back = norm_to_freq(freq_to_norm(f));
            assert!((back - f).abs() / f < 1e-4, "{f} -> {back}");
        }
        assert!((freq_to_norm(632.455_5) - 0.5).abs() < 1e-3);
    }

    #[test]
    fn filter_curve_matches_dsp_magnitude_at_five_points() {
        let settings = FilterSettings {
            mode: FilterMode::Peak,
            freq_hz: 1250.0,
            q: 1.2,
            gain_db: 5.0,
            slope: Slope::Db12,
        };
        let samples = filter_curve_samples(&settings, 48_000, 5);
        assert_eq!(samples.len(), 5);
        for (freq, db, _, _) in samples {
            let expected = settings.magnitude_db(freq, 48_000);
            assert!(
                (db - expected).abs() < 1e-5,
                "{freq} Hz: curve {db}, dsp {expected}"
            );
        }
    }

    #[test]
    fn compressor_curve_uses_dsp_static_curve() {
        for x in [-60.0f32, -30.0, -20.0, -10.0, 0.0] {
            let y = compressor_static_output_db(x, -20.0, 4.0, 6.0);
            let expected = x + static_curve_gain_db(x, -20.0, 4.0, 6.0);
            assert!((y - expected).abs() < 1e-6);
        }
    }
}
