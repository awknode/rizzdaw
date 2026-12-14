use super::{Seed, tables::Tables};

#[derive(Clone, Copy)]
pub enum Warp {
    None,
    Bend,
    Sync,
    Mirror,
    PulseWidth,
}

#[derive(Clone, Copy)]
pub struct OscParams {
    pub pos: f32,
    pub warp: Warp,
    pub amount: f32,
    pub unison: u8,
    pub detune_cents: f32,
    pub curve: f32,
    pub spread: f32,
    pub blend: f32,
    pub random: f32,
}

pub trait Oscillator: Send {
    fn reset(&mut self, seed: Seed);
    fn next(&mut self, tables: &Tables, cycles_per_sample: f64, params: OscParams) -> [f32; 2];
}

#[derive(Default)]
pub struct Osc;
impl Oscillator for Osc {
    fn reset(&mut self, _: Seed) {}
    fn next(&mut self, _: &Tables, _: f64, _: OscParams) -> [f32; 2] {
        [0.; 2]
    }
}

#[test]
fn v1_interpolates_and_plays_cycle() {
    use super::tables::{CYCLE, TableBank};
    let sine = std::array::from_fn(|i| (std::f32::consts::TAU * i as f32 / CYCLE as f32).sin());
    let bank = Tables::build(&[sine, sine.map(|s| -s)]).expect("two valid frames");
    assert!((bank.sample(0.25, 0.25, 0.01) - 0.5).abs() < 0.001);
    let mut osc = <Osc as Default>::default();
    osc.reset(Seed {
        note_tick: 960,
        key: 69,
    });
    let p = OscParams {
        pos: 0.,
        warp: Warp::None,
        amount: 0.,
        unison: 1,
        detune_cents: 0.,
        curve: 1.,
        spread: 0.,
        blend: 0.5,
        random: 0.,
    };
    let energy: f32 = (0..100).map(|_| osc.next(&bank, 0.01, p)[0].powi(2)).sum();
    assert!(energy > 1. && energy <= 101.);
}
