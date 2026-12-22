use super::params::{ParamId, Taper};

#[derive(Clone, Copy, PartialEq, Eq)]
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
/// V8 supplies shared LFO samples and previous smoothed macros before evaluation.
#[derive(Default)]
pub struct Sources {
    pub lfo: [f32; 4],
    pub env: [f32; 3],
    pub macros: [f32; 8],
    pub wheel: f32,
    pub bend: f32,
    pub pressure: f32,
    velocity: f32,
    key: f32,
    random: f32,
}

impl Sources {
    pub fn note(&mut self, note: super::voice::Note) {
        self.velocity = note.velocity;
        self.key = (f32::from(note.seed.key) - 48.) / 79.;
        // SplitMix64, reserved note-random stream (counter zero).
        let mut z = (note.seed.note_tick as u64
            ^ u64::from(note.seed.key).wrapping_mul(0xd1342543de82ef95))
        .wrapping_add(0x72616e646f6d);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        self.random = ((z ^ (z >> 31)) >> 40) as f32 / 8388608. - 1.;
    }

    pub fn read(&self, source: Source) -> f32 {
        let at = |values: &[f32], n: u8| {
            values
                .get(usize::from(n.wrapping_sub(1)))
                .copied()
                .unwrap_or_default()
        };
        match source {
            Source::Lfo(n) => at(&self.lfo, n),
            Source::Env(n) => at(&self.env, n),
            Source::Macro(n) => at(&self.macros, n),
            Source::Wheel => self.wheel,
            Source::Pressure => self.pressure,
            Source::Bend => self.bend,
            Source::Velocity => self.velocity,
            Source::Key => self.key,
            Source::Random => self.random,
            Source::Constant => 1.,
        }
    }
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
        slots: &[Option<Route>; 16],
        global: [bool; 4],
        target: impl Fn(ParamId) -> Target,
    ) -> Option<u8> {
        let shared = |n: u8| n != 0 && global.get(usize::from(n) - 1) == Some(&true);
        // One-based dependency sets grow monotonically, including through cycles.
        let mut macros = [false; 9];
        let mut depths = [false; 17];
        loop {
            let before = (macros, depths);
            for (i, slot) in slots.iter().enumerate() {
                let Some(route) = slot else { continue };
                let local = |s| match s {
                    Source::Constant => false,
                    Source::Lfo(n) => !shared(n),
                    Source::Macro(n) => macros.get(usize::from(n)).copied().unwrap_or(true),
                    _ => true,
                };
                if depths[i + 1] || local(route.source) || route.via.is_some_and(local) {
                    match target(route.dest) {
                        Target::Lfo(n) if shared(n) => return Some((i + 1) as u8),
                        Target::Macro(n @ 1..=8) => macros[usize::from(n)] = true,
                        Target::Depth(n @ 1..=16) => depths[usize::from(n)] = true,
                        _ => {}
                    }
                }
            }
            if before == (macros, depths) {
                return None;
            }
        }
    }
}

#[test]
fn feedback_scope_reaches_global_through_macro_and_depth() {
    let mut slots = [None; 16];
    let target = |id: ParamId| match id.0 {
        0 => Target::Lfo(4),
        1 => Target::Depth(1),
        _ => Target::Macro(8),
    };
    for (i, source) in [
        Source::Lfo(4),
        Source::Macro(8),
        Source::Lfo(4),
        Source::Constant,
    ]
    .into_iter()
    .enumerate()
    {
        slots[i] = Some(Route {
            source,
            via: None,
            dest: ParamId(i as u16),
            depth: 0.,
        });
    }
    assert_eq!(Matrix::violation(&slots, [true; 4], target), None);
    slots[3].as_mut().unwrap().via = Some(Source::Pressure);
    assert_eq!(Matrix::violation(&slots, [true; 4], target), Some(1));
}

#[test]
fn interrupted_ramp_uses_previous_output() {
    crate::alloc_guard::assert_no_alloc(|| {
        let mut matrix = Matrix::default();
        let dest = Destination {
            ramp_samples: 2,
            ..cutoff()
        };
        for (sample, (base_plain, expected)) in
            [(200., 200.), (400., 300.), (100., 200.), (100., 100.)]
                .into_iter()
                .enumerate()
        {
            assert_eq!(
                matrix.evaluate(
                    &dest,
                    TrackInput {
                        sample: sample as i64,
                        base_plain,
                        offset: 0.
                    },
                    &[None; 16],
                    |_| 0.
                ),
                expected
            );
        }
    });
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
pub struct Matrix {
    target: Option<f64>,
    output: f64,
    start: f64,
    elapsed: u32,
    first_duration: u32,
    first_fraction: f64,
}
impl ModMatrix for Matrix {
    fn evaluate(
        &mut self,
        dest: &Destination,
        input: TrackInput,
        slots: &[Option<Route>; 16],
        read: impl Fn(Source) -> f32,
    ) -> f64 {
        let Some(target) = Self::target_value(dest, input, slots, read) else {
            return if input.base_plain.is_finite() {
                input.base_plain
            } else {
                dest.min
            };
        };
        self.smooth(dest, target)
    }
}

impl Matrix {
    /// Resolve the unsmoothed target once when all sources are shared.
    #[inline]
    pub fn target_value(
        dest: &Destination,
        input: TrackInput,
        slots: &[Option<Route>; 16],
        read: impl Fn(Source) -> f32,
    ) -> Option<f64> {
        // Renderer supplies a snapshot (including slot depths), never a live
        // read of another destination currently being updated.
        let mut sum = input.offset;
        for route in slots.iter().flatten().filter(|r| r.dest == dest.id) {
            let delta = f64::from(read(route.source))
                * f64::from(route.depth)
                * f64::from(route.via.map_or(1., &read));
            if delta.is_finite() {
                sum += delta;
            }
        }
        Self::resolve(dest, input.base_plain, sum)
    }

    /// Apply the destination taper once to a complete ordered offset sum.
    #[inline]
    pub fn resolve(dest: &Destination, base_plain: f64, sum: f64) -> Option<f64> {
        let base = if base_plain.is_finite() {
            base_plain
        } else {
            dest.min
        };
        let lo = dest.min;
        let hi = dest.max;
        let target = if sum == 0. || sum.is_nan() {
            base
        } else {
            match dest.taper {
                Taper::Linear => lo + ((base - lo) / (hi - lo) + sum).clamp(0., 1.) * (hi - lo),
                Taper::Log => {
                    let ratio = hi / lo;
                    let x = (base / lo).ln() / ratio.ln() + sum;
                    if x >= 1. {
                        hi
                    } else {
                        lo * ratio.powf(x.max(0.))
                    }
                }
                _ => return None,
            }
        };
        Some(target)
    }

    /// Smoothing is always voice-local, including for shared targets.
    #[inline]
    pub fn smooth(&mut self, dest: &Destination, target: f64) -> f64 {
        let n = dest.ramp_samples;
        if self.target.map(f64::to_bits) != Some(target.to_bits()) {
            self.start = self.output;
            let initial = self.target.replace(target).is_none();
            self.elapsed = if initial { n.saturating_add(1) } else { 1 };
            // A moving target repeatedly interrupts the ramp at step one.
            // Reuse that exact division only; subsequent steps must divide
            // elapsed by n directly, not multiply by a rounded reciprocal.
            self.output = if initial || n <= 1 {
                target
            } else {
                if self.first_duration != n {
                    self.first_fraction = 1. / f64::from(n);
                    self.first_duration = n;
                }
                self.start + (target - self.start) * self.first_fraction
            };
            return self.output;
        }
        self.elapsed = self.elapsed.saturating_add(1);
        self.output = if self.elapsed >= n {
            target
        } else {
            self.start + (target - self.start) * (f64::from(self.elapsed) / f64::from(n))
        };
        self.output
    }

    /// Once settled, repeating this target at the same ramp duration is a no-op.
    #[inline]
    pub fn settled(&self, dest: &Destination) -> bool {
        self.elapsed >= dest.ramp_samples
    }
}

#[test]
fn moving_target_matches_uncached_ramps_across_duration_changes_and_resets() {
    crate::alloc_guard::assert_no_alloc(|| {
        let mut matrix = Matrix::default();
        let mut dest = cutoff();
        let mut previous = None;
        let (mut start, mut output, mut elapsed) = (0., 0., 0_u32);
        for n in [240, 221, 0, 1, 7, 240, u32::MAX, 960] {
            for i in 0..1024 {
                if i == 511 {
                    matrix = Matrix::default();
                    previous = None;
                    output = 0.;
                }
                // Change duration while holding the target as well as at
                // interruptions. Include signed zero as a distinct target.
                dest.ramp_samples = if (320..340).contains(&i) { 389 } else { n };
                let target = match i {
                    0 | 512 => -0_f64,
                    1 | 513 => 0.,
                    256..=510 => 1234.567,
                    _ => 20. + f64::from((i * 7919) % 19979),
                };
                let duration = dest.ramp_samples;
                if previous != Some(target.to_bits()) {
                    start = output;
                    elapsed = if previous.is_none() { duration } else { 0 };
                    previous = Some(target.to_bits());
                }
                elapsed = elapsed.saturating_add(1);
                output = if elapsed >= duration {
                    target
                } else {
                    start + (target - start) * (f64::from(elapsed) / f64::from(duration))
                };
                assert_eq!(matrix.smooth(&dest, target).to_bits(), output.to_bits());
                assert_eq!(matrix.settled(&dest), elapsed >= duration);
            }
        }
    });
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
fn populated_log_route_respects_slot_order_under_guard() {
    let mut sources = Sources::default();
    sources.lfo[3] = -1.;
    sources.wheel = 0.75;
    let dest = cutoff();
    let route = |source, via, depth| {
        Some(Route {
            source,
            via,
            depth,
            dest: dest.id,
        })
    };
    let mut slots = [None; 16];
    slots[15] = route(Source::Lfo(4), Some(Source::Wheel), 1.);
    let input = TrackInput {
        sample: 0,
        base_plain: 200.,
        offset: 1.,
    };
    crate::alloc_guard::assert_no_alloc(|| {
        let mut matrix = Matrix::default();
        let hz = matrix.evaluate(&dest, input, &slots, |s| sources.read(s));
        assert!((hz - 1124.68265038).abs() < 1e-6);

        // At unity, 2^-54 rounds away before cancellation. Grouping the
        // large terms first would instead leave a nonzero log offset.
        slots[0] = route(Source::Constant, None, 2.0_f32.powi(-54));
        slots[15] = route(Source::Lfo(4), None, 1.);
        let input = TrackInput {
            base_plain: 243.125,
            ..input
        };
        let hz = Matrix::default().evaluate(&dest, input, &slots, |s| sources.read(s));
        assert_eq!(hz.to_bits(), input.base_plain.to_bits());
    });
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
