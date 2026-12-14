use super::Seed;

#[derive(Clone, Copy)]
pub enum Mode {
    Poly,
    Mono,
    Legato,
}

#[derive(Clone, Copy)]
pub struct VoiceParams {
    pub mode: Mode,
    pub polyphony: u8,
    pub glide_s: f32,
    pub legato_only: bool,
    pub constant_rate: bool,
}

pub trait VoiceManager: Send + Sized {
    fn prepare(sample_rate: u32, params: VoiceParams) -> Self;
    fn on(&mut self, lane: u8, seed: Seed, velocity: f32);
    fn off(&mut self, lane: u8);
    /// Advance one sample and visit active voices (slot, fractional MIDI pitch, gain).
    fn advance(&mut self, visit: impl FnMut(u8, f32, f32));
}

pub struct Voices;
impl VoiceManager for Voices {
    fn prepare(_: u32, _: VoiceParams) -> Self {
        Self
    }
    fn on(&mut self, _: u8, _: Seed, _: f32) {}
    fn off(&mut self, _: u8) {}
    fn advance(&mut self, _: impl FnMut(u8, f32, f32)) {}
}

#[test]
fn v5_legato_glide_duration() {
    let mut voices = Voices::prepare(
        48000,
        VoiceParams {
            mode: Mode::Legato,
            polyphony: 1,
            glide_s: 0.1,
            legato_only: true,
            constant_rate: false,
        },
    );
    voices.on(
        0,
        Seed {
            note_tick: 0,
            key: 60,
        },
        1.,
    );
    for _ in 0..2400 {
        voices.advance(|_, _, _| {});
    }
    voices.on(
        1,
        Seed {
            note_tick: 96,
            key: 72,
        },
        1.,
    );
    let mut arrival = None;
    for frame in 1..=4848 {
        voices.advance(|_, pitch, _| {
            if (pitch - 72.).abs() < 0.001 {
                arrival.get_or_insert(frame);
            }
        });
    }
    assert!(matches!(arrival, Some(4752..=4848)), "arrival {arrival:?}");
}
