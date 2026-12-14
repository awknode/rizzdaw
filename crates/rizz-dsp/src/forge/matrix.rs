use super::params::{ParamId, Taper};

#[derive(Clone, Copy)]
pub enum Source {
    Lfo(u8),
    Env(u8),
    Velocity,
    Key,
    Random,
    Wheel,
    Bend,
    Pressure,
    Macro(u8),
    Constant,
}
#[derive(Clone, Copy)]
pub struct Route {
    pub source: Source,
    pub via: Option<Source>,
    pub dest: ParamId,
    pub depth: f32,
}
/// One absolute sample at one destination. Track slots have already accumulated
/// into offset in ascending order. Neither operand has been smoothed.
#[derive(Clone, Copy)]
pub struct TrackInput {
    pub sample: i64,
    pub base_plain: f64,
    pub offset: f64,
}

pub struct Destination {
    pub id: ParamId,
    pub min: f64,
    pub max: f64,
    pub taper: Taper,
    pub ramp_samples: u32,
}

/// Plan compiler classifies destination dependencies before allocating histories.
#[derive(Clone, Copy)]
pub enum Target {
    Lfo(u8),
    Macro(u8),
    Depth(u8),
    Voice,
}

pub trait ScopeCheck {
    /// Return one offending one-based slot, including indirect dependencies.
    fn violation(
        slots: &[Option<Route>; 16],
        global: [bool; 4],
        target: impl Fn(ParamId) -> Target,
    ) -> Option<u8>;
}

impl ScopeCheck for Matrix {
    fn violation(
        _: &[Option<Route>; 16],
        _: [bool; 4],
        _: impl Fn(ParamId) -> Target,
    ) -> Option<u8> {
        None
    }
}

#[test]
fn v5_shared_phase_rejects_voice_via_and_depth() {
    let target = |id: ParamId| {
        if id.0 == 0 {
            Target::Lfo(1)
        } else {
            Target::Depth(1)
        }
    };
    let global = [true, false, false, false];
    let mut slots = [None; 16];
    let shared = Route {
        source: Source::Constant,
        via: None,
        dest: ParamId(0),
        depth: 0.5,
    };
    slots[0] = Some(shared);
    assert_eq!(Matrix::violation(&slots, global, target), None);
    slots[0] = Some(Route {
        via: Some(Source::Velocity),
        ..shared
    });
    let direct = Matrix::violation(&slots, global, target);
    slots[0] = Some(shared);
    slots[1] = Some(Route {
        source: Source::Env(1),
        dest: ParamId(1),
        ..shared
    });
    let indirect = Matrix::violation(&slots, global, target);
    assert_eq!(direct, Some(1));
    assert!(indirect.is_some());
}

pub trait ModMatrix: Send {
    /// One instance per destination and scope. Return smoothed plain units.
    /// Add matching slots in order before the only clamp and forward taper.
    fn evaluate(
        &mut self,
        dest: &Destination,
        input: TrackInput,
        slots: &[Option<Route>; 16],
        read: impl Fn(Source) -> f32,
    ) -> f64;
}
#[derive(Default)]
pub struct Matrix;
impl ModMatrix for Matrix {
    fn evaluate(
        &mut self,
        _: &Destination,
        _: TrackInput,
        _: &[Option<Route>; 16],
        _: impl Fn(Source) -> f32,
    ) -> f64 {
        0.
    }
}

#[test]
fn v5_all_slots_scale_cutoff_via_wheel() {
    let cutoff = ParamId(0);
    let slots = [Some(Route {
        source: Source::Lfo(1),
        via: Some(Source::Wheel),
        dest: cutoff,
        depth: 0.125,
    }); 16];
    let result = <Matrix as Default>::default().evaluate(
        &Destination {
            id: cutoff,
            min: 0.,
            max: 1.,
            taper: Taper::Linear,
            ramp_samples: 0,
        },
        TrackInput {
            sample: 0,
            base_plain: 0.75,
            offset: 0.,
        },
        &slots,
        |s| match s {
            Source::Lfo(1) => -0.5,
            Source::Wheel => 0.25,
            _ => 0.,
        },
    );
    assert_eq!([result], [0.5]);
}

#[cfg(test)]
fn cutoff() -> Destination {
    Destination {
        id: ParamId(0),
        min: 20.,
        max: 20000.,
        taper: Taper::Log,
        ramp_samples: 240,
    }
}

#[test]
fn v5_external_plus_voice_crosses_bound_before_clamp() {
    let mut slots = [None; 16];
    slots[0] = Some(Route {
        source: Source::Env(1),
        via: None,
        dest: ParamId(0),
        depth: -0.75,
    });
    // Base 1/3, external +1, voice -3/4 => normalized 7/12.
    let input = TrackInput {
        sample: 50,
        base_plain: 200.,
        offset: 1.,
    };
    let hz = <Matrix as Default>::default().evaluate(&cutoff(), input, &slots, |_| 1.);
    assert!((hz - 1124.682650380698).abs() < 1e-8, "{hz}");
}

#[test]
fn v5_cancellation_preserves_plain_bits() {
    let mut slots = [None; 16];
    slots[15] = Some(Route {
        source: Source::Lfo(2),
        via: None,
        dest: ParamId(0),
        depth: -0.5,
    });
    let input = TrackInput {
        sample: 0,
        base_plain: 1234.56789012345,
        offset: 0.5,
    };
    let hz = <Matrix as Default>::default().evaluate(&cutoff(), input, &slots, |_| 1.);
    assert_eq!(hz.to_bits(), input.base_plain.to_bits());
}

#[test]
fn v5_plain_cutoff_ramp_crosses_blocks_once() {
    let render = |block: usize| {
        let mut m = <Matrix as Default>::default();
        let mut output = [0.; 8192];
        for (b, chunk) in output.chunks_mut(block).enumerate() {
            for (i, y) in chunk.iter_mut().enumerate() {
                let sample = (b * block + i) as i64;
                let base_plain = if sample < 4090 { 200. } else { 2000. };
                *y = m.evaluate(
                    &cutoff(),
                    TrackInput {
                        sample,
                        base_plain,
                        offset: 0.,
                    },
                    &[None; 16],
                    |_| 0.,
                );
            }
        }
        output
    };
    let expected = render(64);
    for block in [256, 480, 512, 4096] {
        assert!(expected == render(block));
    }
    assert_eq!(expected[4089], 200.);
    assert!((expected[4209] - 1100.).abs() < 1e-8);
    assert_eq!(expected[4329], 2000.);
}
