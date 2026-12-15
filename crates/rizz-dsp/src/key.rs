//! External detector inputs for built-in devices.

use crate::multiband::dynamics::{control, switch};
use crate::{
    LogSmoother,
    util::{ramp_samples, read_param},
};
use rizz_core::params::{ParamDesc, ParamUnit};
use rizz_core::{
    BuiltinKind,
    processor::{ParamBlock, Processor},
};

pub(crate) const KEY: ParamDesc = ParamDesc {
    choices: &["internal", "external"],
    ..switch("key", "Key")
};
pub(crate) const HP: ParamDesc = switch("key_hp", "Key high-pass");
pub(crate) const HZ: ParamDesc = control("key_hp_hz", "Key cutoff", ParamUnit::Hz, 20., 500., 80.);

/// Help for the shared detector controls.
#[must_use]
pub fn help(key: &str) -> Option<&'static str> {
    if key == KEY.key {
        Some(
            "External uses the routed key to control gain. Without a route, the main signal triggers the detector.",
        )
    } else if key == HP.key {
        Some("Filter low frequencies from the external detector signal only.")
    } else if key == HZ.key {
        Some("Raise the high-pass cutoff to reduce triggering from bass and rumble.")
    } else {
        None
    }
}

/// Native devices implementing the CR-015 override.
#[must_use]
pub fn supports_key(kind: BuiltinKind) -> bool {
    matches!(
        kind,
        BuiltinKind::Compressor | BuiltinKind::Gate | BuiltinKind::Pump | BuiltinKind::Squash
    )
}

/// Read-only stereo control signal aligned to this processing span.
#[derive(Clone, Copy)]
pub struct StereoKey<'a> {
    /// Left input.
    pub left: &'a [f32],
    /// Right input.
    pub right: &'a [f32],
}

impl<'a> From<(&'a [f32], &'a [f32])> for StereoKey<'a> {
    fn from((left, right): (&'a [f32], &'a [f32])) -> Self {
        Self { left, right }
    }
}

/// Typed implementation behind both core entry points. No retained borrows.
pub trait KeyedProcessor: Processor {
    /// Process in place; absent keys use the internal detector.
    fn process_keyed(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
        params: &ParamBlock,
        key: Option<StereoKey<'_>>,
    );
}

/// First-order high-pass, independent channel memories before stereo linking.
#[derive(Debug, Default)]
pub(crate) struct KeyFilter {
    cutoff: Option<LogSmoother>,
    hz: f32,
    norm: f64,
    state: [f64; 2],
}

impl KeyFilter {
    pub fn select<'a>(
        &mut self,
        key: Option<StereoKey<'a>>,
        params: &ParamBlock,
        descs: &[ParamDesc],
        base: usize,
        sr: u32,
    ) -> Option<StereoKey<'a>> {
        let key = key.filter(|_| read_param(params, descs, base) >= 0.5);
        if key.is_some() && read_param(params, descs, base + 1) >= 0.5 {
            let hz = read_param(params, descs, base + 2);
            self.cutoff
                .get_or_insert_with(|| LogSmoother::new(hz, ramp_samples(HZ.smoothing_ms, sr)))
                .set_target(hz);
        } else {
            *self = Self::default();
        }
        key
    }

    pub fn peak(&mut self, key: StereoKey<'_>, i: usize, sr: u32) -> f32 {
        let mut frame = [key.left, key.right].map(|channel| {
            channel
                .get(i)
                .copied()
                .filter(|x| x.is_finite())
                .unwrap_or_default()
        });
        if let Some(cutoff) = &mut self.cutoff {
            let hz = cutoff.next_value();
            if hz != self.hz {
                self.hz = hz;
                let g = (std::f64::consts::PI * (f64::from(hz) / f64::from(sr)).min(0.48)).tan();
                self.norm = 1. / (1. + g);
            }
            for (x, state) in frame.iter_mut().zip(&mut self.state) {
                let delta = f64::from(*x) - *state;
                let hp = self.norm * delta;
                *state += 2. * (delta - hp);
                if state.abs() < 1e-30 {
                    *state = 0.;
                }
                *x = hp as f32;
            }
        }
        frame[0].abs().max(frame[1].abs())
    }
}

#[cfg(test)]
mod tests {
    use crate::{alloc_guard::assert_no_alloc, create_builtin};
    use rizz_core::{
        BuiltinKind::{Compressor, Gate},
        processor::ParamBlock,
    };

    #[test]
    fn external_key_selectors_are_routable() {
        for kind in crate::available_builtins() {
            let selectable = crate::builtin_params(kind)
                .iter()
                .any(|d| d.key == "key" && d.choices == ["internal", "external"]);
            // Pump is triggered by routing alone, without a selector.
            assert_eq!(
                super::supports_key(kind),
                selectable || kind == rizz_core::BuiltinKind::Pump,
                "{kind:?}"
            );
        }
    }

    #[test]
    fn right_key_controls_both_channels() {
        for kind in [Compressor, Gate] {
            let mut device = create_builtin(kind).unwrap();
            let base = if kind == Compressor { 8 } else { 6 };
            let p = ParamBlock::from_descs(device.params());
            for (d, name) in device.params()[base..]
                .iter()
                .zip(["key", "key_hp", "key_hp_hz"])
            {
                assert_eq!(d.key, name);
                assert!(super::help(name).is_some());
            }
            p.set(0, -20.);
            p.set(base, 1.);
            let silent = [0.; 4096];
            let loud = [0.5011872; 4096];
            for key in [&silent, &loud] {
                let mut l = [0.75; 4096];
                let mut r = [-0.75; 4096];
                assert_no_alloc(|| {
                    device.process_with_key(&mut l, &mut r, 4096, &p, Some((&silent, key)))
                });
                if kind == Compressor {
                    if key[0] == 0. {
                        assert!(l.iter().all(|v| v.to_bits() == 0.75f32.to_bits()));
                    } else {
                        assert!((20. * (l[4095] / 0.75).log10() + 10.5).abs() < 0.5);
                    }
                } else if key[0] == 0. {
                    assert!(l[4095] < 0.0001);
                } else {
                    assert_eq!(l[4095], 0.75);
                }
                assert!(l.iter().zip(r).all(|(a, b)| *a == -b));
            }
        }
    }

    #[test]
    fn guarded_filter_is_split_invariant_and_never_mixes_key_audio() {
        let mut seed = 1u32;
        let main: Vec<_> = (0..96000)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                seed as i32 as f32 / i32::MAX as f32
            })
            .collect();
        let tone = |hz: f32| {
            (0..main.len())
                .map(|i| 0.5 * (std::f32::consts::TAU * hz * i as f32 / 48000.).sin())
                .collect::<Vec<_>>()
        };
        let bass = tone(10.);
        let treble = tone(2000.);
        for kind in [Compressor, Gate] {
            let mut device = create_builtin(kind).unwrap();
            let p = ParamBlock::from_descs(device.params());
            let base = p.len() - 3;
            p.set(0, -20.);
            p.set(base + 1, 1.);
            p.set(base + 2, 500.);
            let mut render = |block, key: Option<&[f32]>| {
                let mut l = main.clone();
                let mut r = vec![0.; l.len()];
                assert_no_alloc(|| {
                    device.reset();
                    for (i, (a, b)) in l.chunks_mut(block).zip(r.chunks_mut(block)).enumerate() {
                        let n = a.len();
                        if let Some(k) = key {
                            let span = &k[i * block..i * block + n];
                            device.process_with_key(a, b, n, &p, Some((span, span)));
                        } else {
                            device.process(a, b, n, &p);
                        }
                    }
                });
                assert!(r.iter().all(|x| *x == 0.));
                l
            };
            let internal = render(256, None);
            assert_eq!(internal, render(256, Some(&bass)));
            p.set(base, 1.);
            assert_eq!(internal, render(256, None));
            let reference = render(64, Some(&treble));
            for n in [256, 480, 512, 4096] {
                assert_eq!(reference, render(n, Some(&treble)));
            }
            let dot = |a: &[f32], b: &[f32]| {
                a.iter()
                    .zip(b)
                    .map(|(&x, &y)| f64::from(x) * f64::from(y))
                    .sum::<f64>()
            };
            let corr = dot(&reference, &treble)
                / (dot(&reference, &reference) * dot(&treble, &treble)).sqrt();
            assert!(corr.abs() < 0.01);
            let low = render(256, Some(&bass));
            if kind == Compressor {
                assert_eq!(low, main);
            } else {
                assert!(low.iter().all(|x| x.abs() < 0.00011));
            }
        }
    }
}
