//! Static target response of the built-in eight-band Equalizer. Schedule on a
//! worker when the slot or engine rate changes. Publish the finished points
//! to the view; never compute in a view or audio callback.

use rizz_core::{BuiltinKind, DeviceKind, DeviceSlot};
use rizz_dsp::equalizer;

pub const POINTS: usize = 64;

/// Worker only. Returns log-spaced `(Hz, dB)` pairs from 20 Hz through the
/// lesser of 20 kHz and Nyquist. A bypassed slot has unity response. Returns
/// `None` for a different device, an empty frequency range or non-finite output.
/// The DSP owns parameter defaults, mode decoding, band bypass and solo mixing.
#[must_use]
pub fn compute(slot: &DeviceSlot, sample_rate: u32) -> Option<[(f32, f32); POINTS]> {
    let top = (f64::from(sample_rate) * 0.5).min(20_000.0);
    if top <= 20.0 || !matches!(slot.kind(), DeviceKind::Builtin(BuiltinKind::Equalizer)) {
        return None;
    }

    let response = slot.enabled().then(|| {
        let bands = equalizer::bands(|_, desc| slot.params().get(desc.key));
        equalizer::Response::new(&bands, sample_rate)
    });
    let mut points = [(0.0, 0.0); POINTS];
    for (i, point) in points.iter_mut().enumerate() {
        let t = i as f64 / (POINTS - 1) as f64;
        let hz = (20.0 * (top / 20.0).powf(t)) as f32;
        let db = response.as_ref().map_or(0.0, |eq| eq.magnitude_db(hz));
        if !db.is_finite() {
            return None;
        }
        *point = (hz, db);
    }
    Some(points)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{DeviceId, ParamValues};

    fn eq() -> DeviceSlot {
        DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Equalizer))
    }

    #[test]
    fn neutral_curve_spans_three_decades_or_stops_at_nyquist() {
        let points = compute(&eq(), 48_000).unwrap();
        assert_eq!(points.len(), 64);
        assert_eq!(points[0].0, 20.0);
        assert_eq!(points[21].0, 200.0);
        assert_eq!(points[42].0, 2_000.0);
        assert_eq!(points[63].0, 20_000.0);
        assert!(points.iter().all(|&(_, db)| db.abs() < 1e-5));

        let low_rate = compute(&eq(), 22_050).unwrap();
        assert_eq!(low_rate[63].0, 11_025.0);
        assert!(low_rate.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn bell_peak_and_slot_bypass() {
        let slot = eq().with_params(
            ParamValues::new()
                .with("band5_freq_hz", 2_000.0)
                .with("band5_gain_db", 6.0),
        );
        let points = compute(&slot, 48_000).unwrap();
        let peak = points.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        assert_eq!(peak.0, 2_000.0);
        assert!((peak.1 - 6.0).abs() < 0.01);
        let bypass = compute(&slot.with_enabled(false), 48_000).unwrap();
        assert!(bypass.iter().all(|&(_, db)| db == 0.0));
    }

    #[test]
    fn last_band_solo_auditions_its_region_unless_disabled() {
        let params = ParamValues::new().with("band8_solo", 1.0);
        let solo = compute(&eq().with_params(params.clone()), 48_000).unwrap();
        assert!(solo[0].1 < -40.0);
        let disabled = eq().with_params(params.with("band8_enabled", 0.0));
        assert!(compute(&disabled, 48_000).unwrap()[0].1.abs() < 1e-5);
    }

    #[test]
    fn unavailable_curves_are_distinct_from_unity() {
        assert!(compute(&eq(), 0).is_none());
        assert!(compute(&eq(), 40).is_none());
        let filter = eq().with_kind(DeviceKind::Builtin(BuiltinKind::Filter));
        assert!(compute(&filter, 48_000).is_none());
    }
}
