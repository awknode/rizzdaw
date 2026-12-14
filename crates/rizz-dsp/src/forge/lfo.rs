//! V4 moves this seam to motion/lfo.rs.
use super::Seed;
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
pub struct Clock {
    pub tick: f64,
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

#[test]
fn v4_triplet_square_grid_and_seek() {
    use crate::motion::division::Feel;
    let p = LfoParams {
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
    };
    for (tick, expected) in [
        (159.99, 1.),
        (160., -1.),
        (319.99, -1.),
        (320., 1.),
        (160., -1.),
    ] {
        let time = Clock {
            tick,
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
