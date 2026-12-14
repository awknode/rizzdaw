//! Filter graph coordinates, independent of pixels and the DSP implementation.

pub const FILTER_MIN_HZ: f32 = 20.0;
pub const FILTER_MAX_HZ: f32 = 20_000.0;
pub const FILTER_MAX_DB: f32 = 24.0;
pub const FILTER_MIN_DB: f32 = -24.0;

#[must_use]
pub fn freq_to_norm(freq: f32) -> f32 {
    (freq.clamp(FILTER_MIN_HZ, FILTER_MAX_HZ) / FILTER_MIN_HZ).log2()
        / (FILTER_MAX_HZ / FILTER_MIN_HZ).log2()
}

#[must_use]
pub fn norm_to_freq(x: f32) -> f32 {
    FILTER_MIN_HZ * (FILTER_MAX_HZ / FILTER_MIN_HZ).powf(x.clamp(0.0, 1.0))
}

#[must_use]
pub fn filter_db_to_y(db: f32) -> f32 {
    (FILTER_MAX_DB - db.clamp(FILTER_MIN_DB, FILTER_MAX_DB)) / (FILTER_MAX_DB - FILTER_MIN_DB)
}

#[must_use]
pub fn filter_y_to_db(y: f32) -> f32 {
    FILTER_MAX_DB - y.clamp(0.0, 1.0) * (FILTER_MAX_DB - FILTER_MIN_DB)
}

/// One pointer sample may change either axis, both, or neither. Preserve the
/// existing drag dead zones so a stationary pointer doesn't churn undo.
pub(crate) fn changes(
    [x, y]: [f32; 2],
    hz: f32,
    gain: Option<f32>,
) -> [Option<(&'static str, f32)>; 2] {
    if !x.is_finite() || !y.is_finite() {
        return [None, None];
    }
    let freq = norm_to_freq(x);
    let db = filter_y_to_db(y);
    [
        ((freq - hz).abs() / hz.max(1.0) > 0.0005).then_some(("freq_hz", freq)),
        gain.filter(|old| (db - old).abs() > 0.03)
            .map(|_| ("gain_db", db)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logarithmic_decades_and_inverted_db() {
        assert!((norm_to_freq(1.0 / 3.0) - 200.0).abs() < 0.001);
        assert!((freq_to_norm(2000.0) - 2.0 / 3.0).abs() < 0.00001);
        assert_eq!(filter_db_to_y(12.0), 0.25);
        assert_eq!(filter_y_to_db(0.75), -12.0);
    }

    #[test]
    fn outside_drag_clamps_and_preserves_command_order() {
        assert_eq!(
            changes([2.0, -1.0], 440.0, Some(0.0)),
            [Some(("freq_hz", 20_000.0)), Some(("gain_db", 24.0))]
        );
        assert_eq!(
            changes([-0.1, 1.0], 440.0, None),
            [Some(("freq_hz", 20.0)), None]
        );
    }

    #[test]
    fn dead_zones_are_independent_and_bad_input_is_atomic() {
        assert_eq!(changes([0.0, 0.5], 20.009, Some(0.02)), [None, None]);
        assert_eq!(
            changes([0.0, 0.5], 20.0, Some(0.04)),
            [None, Some(("gain_db", 0.0))]
        );
        assert_eq!(changes([1.0, f32::NAN], 440.0, Some(6.0)), [None, None]);
    }
}
