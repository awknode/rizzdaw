#[derive(Clone, Copy)]
pub enum Retrigger {
    Restart,
    Legato,
    ResetToZero,
}

#[derive(Clone, Copy)]
pub struct Adsr {
    pub attack_s: f32,
    pub decay_s: f32,
    pub sustain: f32,
    pub release_s: f32,
    pub curves: [f32; 3],
}

pub trait Envelope: Send {
    fn gate_on(&mut self, mode: Retrigger);
    fn gate_off(&mut self);
    fn next(&mut self, params: Adsr, sample_rate: u32) -> f32;
}

#[derive(Default)]
pub struct Env;
impl Envelope for Env {
    fn gate_on(&mut self, _: Retrigger) {}
    fn gate_off(&mut self) {}
    fn next(&mut self, _: Adsr, _: u32) -> f32 {
        0.
    }
}

#[test]
fn v3_linear_attack_and_legato() {
    let p = Adsr {
        attack_s: 0.1,
        decay_s: 0.2,
        sustain: 0.7,
        release_s: 0.1,
        curves: [0.; 3],
    };
    let mut env = <Env as Default>::default();
    env.gate_on(Retrigger::Restart);
    let mut level = 0.;
    for _ in 0..2400 {
        level = env.next(p, 48000);
    }
    assert!((level - 0.5).abs() <= 1. / 4800. + 1e-6);
    env.gate_on(Retrigger::Legato);
    assert!(env.next(p, 48000) >= level);
}
