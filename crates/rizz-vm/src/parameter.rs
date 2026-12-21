//! Stateless projections of the current device frame. No smoothing or DSP simulation.
use rizz_core::{DeviceId, document::BuiltinKind, params::ParamDesc};

#[cfg(feature = "engine")]
pub mod telemetry;

/// One UI snapshot for a device. Absence means no host reading. Traces
/// contain simultaneous (bipolar LFO, cutoff Hz) pairs, oldest first.
#[derive(Clone, Debug, PartialEq)]
pub enum BassReading {
    SquashDb([f32; 3]),
    PumpTick(f64),
    AutoFilter(std::sync::Arc<[(f32, f32)]>),
    CrushWet(f32),
}

impl BassReading {
    /// Accept only the bounded window used by the Auto Filter trace.
    pub fn cutoff_trace(&self) -> Option<&[(f32, f32)]> {
        let Self::AutoFilter(history) = self else {
            return None;
        };
        let samples = &history[history.len().saturating_sub(192)..];
        (samples.len() >= 2
            && samples
                .iter()
                .all(|(lfo, hz)| (-1.0..=1.).contains(lfo) && (20.0..=20000.).contains(hz)))
        .then_some(samples)
    }
}

/// Descriptor order is card order. Use current ParamBlock targets rather
/// than a stale document-only copy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceParamData {
    /// Normalized lower limit, pre-modulation base and upper limit from the active plan.
    pub modulation: Option<[f32; 3]>,
    pub desc: ParamDesc,
    pub value: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Id {
    pub device: DeviceId,
    /// Persisted descriptor key, independent of display name and slot order.
    pub key: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Value {
    pub plain: f32,
    pub normalized: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Polarity {
    Unipolar,
    Bipolar,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Depth {
    pub source: Polarity,
    /// Signed fraction of full excursion, not a destination offset.
    pub amount: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snapshot {
    pub id: Id,
    /// Includes plain range, unit, choices and taper.
    pub desc: ParamDesc,
    pub editable: Value,
    /// Active plan base when published, otherwise the editable target.
    pub base: Value,
    pub normalized_range: Option<[f32; 2]>,
    /// Last observed value only. Never derived from the modulation range.
    pub effective: Option<Value>,
    pub lfo: Option<Depth>,
    pub follower: Option<Depth>,
}

pub fn valid_span(desc: &ParamDesc, [low, base, high]: [f32; 3]) -> bool {
    !desc.is_discrete() && 0. <= low && low <= base && base <= high && high <= 1.
}

/// Pass the current frame's reading for this device, or None when unavailable
/// or bypassed. Aggregate ranges cannot identify individual route depths.
pub fn project(
    id: Id,
    kind: BuiltinKind,
    params: &[DeviceParamData],
    live: Option<(DeviceId, &BassReading)>,
) -> Option<Snapshot> {
    let find = |key: &str| params.iter().find(|p| p.desc.key == key);
    let p = find(id.key)?;
    let desc = p.desc;
    let value = |plain| Value {
        plain,
        normalized: desc.normalize(plain),
    };
    let editable = value(desc.clamp(p.value));
    let span = p.modulation.filter(|&s| valid_span(&desc, s));
    let mut result = Snapshot {
        id,
        desc,
        editable,
        base: span.map_or(editable, |[_, normalized, _]| Value {
            plain: desc.denormalize(normalized),
            normalized,
        }),
        normalized_range: span.map(|[low, _, high]| [low, high]),
        effective: None,
        lfo: None,
        follower: None,
    };
    if kind == BuiltinKind::AutoFilter && id.key == "cutoff_hz" {
        let depth = |key, source| {
            let p = find(key)?;
            (p.desc.min..=p.desc.max)
                .contains(&p.value)
                .then_some(Depth {
                    source,
                    amount: p.value / 100.,
                })
        };
        result.lfo = depth("lfo_depth", Polarity::Bipolar);
        result.follower = depth("follower_amount", Polarity::Unipolar);
        if let Some((device, reading)) = live
            && device == id.device
            && let Some(&(_, hz)) = reading.cutoff_trace().and_then(|samples| samples.last())
        {
            result.effective = Some(value(hz));
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::params::ParamUnit;

    fn controls() -> Vec<DeviceParamData> {
        rizz_dsp::auto_filter::params()
            .iter()
            .map(|&desc| DeviceParamData {
                desc,
                value: desc.default,
                modulation: None,
            })
            .collect()
    }

    #[test]
    fn reordered_controls_keep_edit_plan_and_observed_cutoffs_distinct() {
        let id = Id {
            device: DeviceId::from_u128(7),
            key: "cutoff_hz",
        };
        let mut params = controls();
        for p in &mut params {
            match p.desc.key {
                "cutoff_hz" => {
                    p.value = 200.;
                    p.modulation = Some([0.25, 2. / 3., 0.75]);
                }
                "follower_amount" => p.value = -50.,
                _ => (),
            }
        }
        let trace = BassReading::AutoFilter(vec![(-1., 400.), (0., 800.)].into());
        let read = |params: &[DeviceParamData]| {
            project(
                id,
                BuiltinKind::AutoFilter,
                params,
                Some((id.device, &trace)),
            )
            .unwrap()
        };
        let s = read(&params);
        params.reverse();
        assert_eq!(read(&params), s);
        assert_eq!(s.desc.unit, ParamUnit::Hz);
        assert_eq!(s.editable.plain, 200.);
        assert!((s.editable.normalized - 1. / 3.).abs() < 1e-6);
        assert!((s.base.plain - 2000.).abs() < 0.01);
        assert_eq!(s.normalized_range, Some([0.25, 0.75]));
        assert_eq!(s.effective.unwrap().plain, 800.);
        assert_eq!(
            s.lfo,
            Some(Depth {
                source: Polarity::Bipolar,
                amount: 0.75
            })
        );
        assert_eq!(
            s.follower,
            Some(Depth {
                source: Polarity::Unipolar,
                amount: -0.5
            })
        );
        let other = DeviceId::from_u128(8);
        for live in [
            None,
            Some((other, &trace)),
            Some((id.device, &BassReading::PumpTick(1.))),
        ] {
            let missing = project(id, BuiltinKind::AutoFilter, &params, live).unwrap();
            assert_eq!(
                missing,
                Snapshot {
                    effective: None,
                    ..s
                }
            );
        }
    }

    #[test]
    fn invalid_and_discrete_ranges_leave_only_the_editable_target() {
        for mut p in controls() {
            let id = Id {
                device: DeviceId::from_u128(1),
                key: p.desc.key,
            };
            p.modulation = Some(if p.desc.is_discrete() {
                [0., 0.5, 1.]
            } else {
                [0., 0.7, 0.6]
            });
            let s = project(id, BuiltinKind::AutoFilter, &[p], None).unwrap();
            assert_eq!(s.base, s.editable);
            assert_eq!(s.normalized_range, None);
            assert_eq!(s.effective, None);
            assert_eq!((s.lfo, s.follower), (None, None));
        }
    }

    #[test]
    fn trace_validates_only_the_visible_tail() {
        let mut history = vec![(0., 1000.); 193];
        history[0].0 = f32::NAN;
        let good = BassReading::AutoFilter(history.clone().into());
        assert_eq!(good.cutoff_trace().unwrap().len(), 192);
        history[1].1 = 20001.;
        assert!(
            BassReading::AutoFilter(history.into())
                .cutoff_trace()
                .is_none()
        );
    }
}
