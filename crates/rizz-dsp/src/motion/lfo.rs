//! V4: absolute-time modulation shared by instruments and effects.
use crate::forge::Seed;
use crate::motion::division::Division;

#[derive(Clone, Copy)]
pub enum Shape {
    Sine,
    Triangle,
    SawUp,
    SawDown,
    Square,
    Pulse,
    Hold,
    SmoothRandom,
    Steps,
}
#[derive(Clone, Copy)]
pub enum Origin {
    Transport,
    Note,
    Free,
}
#[derive(Clone, Copy)]
pub enum Rate {
    FreeHz(f64),
    Sync(Division),
}
pub struct LfoParams {
    pub shape: Shape,
    pub rate: Rate,
    pub fine: f64,
    pub phase_deg: f64,
    pub origin: Origin,
    pub delay_bars: f64,
    pub fade_bars: f64,
    pub bipolar: bool,
    pub width: f32,
    pub steps: [(f32, f32); 32],
    pub count: u8,
}
#[derive(Clone, Copy)]
pub struct Frame {
    pub absolute: i64,
    pub sample_rate: u32,
}

/// M7 resolves at most 32 rate steps to this constant-size input. Includes
/// origin, fine, phase offset and grid rounding; hold repeats the same value.
#[derive(Clone, Copy)]
pub struct PatternPhase {
    pub cycle: i64,
    pub fraction: f64,
}

#[derive(Clone, Copy)]
pub struct Clock {
    pub tick: f64,
    /// None for exact musical queries. For rendering, switch grid edges on
    /// their rounded absolute frame even if `tick` is slightly earlier.
    pub frame: Option<Frame>,
    pub pattern: Option<PatternPhase>,
    pub bpm: f64,
    pub voice_start: i64,
    pub seed: Seed,
}
pub trait Modulator {
    fn value(time: Clock, params: &LfoParams) -> f32;
}
pub struct Lfo;
impl Modulator for Lfo {
    fn value(_: Clock, _: &LfoParams) -> f32 {
        0.
    }
}

#[cfg(test)]
fn triplet_square() -> LfoParams {
    use crate::motion::division::Feel;
    LfoParams {
        shape: Shape::Square,
        rate: Rate::Sync(Division::new(8, Feel::Triplet).unwrap()),
        fine: 1.,
        phase_deg: 0.,
        origin: Origin::Transport,
        delay_bars: 0.,
        fade_bars: 0.,
        bipolar: true,
        width: 0.5,
        steps: [(0., 0.); 32],
        count: 2,
    }
}

#[test]
fn v4_triplet_square_grid_and_seek() {
    let p = triplet_square();
    for (tick, expected) in [
        (159.99, 1.),
        (160., -1.),
        (319.99, -1.),
        (320., 1.),
        (160., -1.),
    ] {
        let time = Clock {
            tick,
            frame: None,
            pattern: None,
            bpm: 140.,
            voice_start: 57,
            seed: Seed {
                note_tick: 57,
                key: 60,
            },
        };
        assert_eq!(Lfo::value(time, &p), expected, "tick {tick}");
    }
}

#[test]
fn v4_triplet_edges_follow_rounded_project_frames() {
    let p = triplet_square();
    // Absolute ticks 160, 320, 480 round to frames 3429, 6857, 10286.
    for (absolute, expected) in [
        (3428, 1.),
        (3429, -1.),
        (6856, -1.),
        (6857, 1.),
        (10285, 1.),
        (10286, -1.),
    ] {
        let clock = Clock {
            tick: absolute as f64 * 140. * 960. / (60. * 48000.),
            frame: Some(Frame {
                absolute,
                sample_rate: 48000,
            }),
            pattern: None,
            bpm: 140.,
            voice_start: 0,
            seed: Seed {
                note_tick: 0,
                key: 60,
            },
        };
        assert_eq!(Lfo::value(clock, &p), expected, "frame {absolute}");
    }
}

#[test]
fn v4_uses_resolved_pattern_phase_instead_of_current_rate() {
    let p = triplet_square();
    for tick in [1920., 2240., 1920.] {
        let clock = Clock {
            tick,
            frame: None,
            pattern: Some(PatternPhase {
                cycle: 3,
                fraction: 0.75,
            }),
            bpm: 140.,
            voice_start: 0,
            seed: Seed {
                note_tick: 0,
                key: 60,
            },
        };
        assert_eq!(Lfo::value(clock, &p), -1.);
    }
}
