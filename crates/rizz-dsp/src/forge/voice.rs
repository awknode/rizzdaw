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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceId {
    pub slot: u8,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub lane: u8,
    pub seed: Seed,
    pub velocity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gate {
    Start {
        id: VoiceId,
        note: Note,
        stolen: Option<VoiceId>,
    },
    Retarget {
        id: VoiceId,
        note: Note,
        retrigger: bool,
    },
    Release(VoiceId),
    None,
}

pub trait VoiceManager: Send + Sized {
    fn prepare(sample_rate: u32, params: VoiceParams) -> Self;
    fn on(&mut self, lane: u8, seed: Seed, velocity: f32) -> Gate;
    fn off(&mut self, lane: u8) -> Gate;
    /// Update before advance; seed a new slot from VoiceParams until then.
    fn glide(&mut self, id: VoiceId, seconds: f32);
    /// Report ENV1 after rendering. Stale generations must be ignored.
    fn feedback(&mut self, id: VoiceId, level: f32, finished: bool);
    /// Advance one sample and visit active voices (slot, fractional MIDI pitch, gain).
    fn advance(&mut self, visit: impl FnMut(VoiceId, f32, f32));
}

pub struct Voices;
impl VoiceManager for Voices {
    fn prepare(_: u32, _: VoiceParams) -> Self {
        Self
    }
    fn on(&mut self, _: u8, _: Seed, _: f32) -> Gate {
        Gate::None
    }
    fn off(&mut self, _: u8) -> Gate {
        Gate::None
    }
    fn glide(&mut self, _: VoiceId, _: f32) {}
    fn feedback(&mut self, _: VoiceId, _: f32, _: bool) {}
    fn advance(&mut self, _: impl FnMut(VoiceId, f32, f32)) {}
}

/// Renderer-owned residual per slot. Capture last mixed slot output, including
/// any pending residual, before reusing that slot. No extra voice allocation.
pub trait StealFade {
    fn replace(&mut self, last_mixed: [f32; 2], sample_rate: u32);
    fn mix(&mut self, incoming: [f32; 2]) -> [f32; 2];
}
#[derive(Default)]
pub struct Fade;
impl StealFade for Fade {
    fn replace(&mut self, _: [f32; 2], _: u32) {}
    fn mix(&mut self, incoming: [f32; 2]) -> [f32; 2] {
        incoming
    }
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

#[test]
fn v5_equal_key_lane_reuse_and_repeat_steal() {
    let mut v = Voices::prepare(
        48000,
        VoiceParams {
            mode: Mode::Poly,
            polyphony: 2,
            glide_s: 0.,
            legato_only: false,
            constant_rate: false,
        },
    );
    let start = |v: &mut Voices, lane, note_tick, expected| {
        let seed = Seed { note_tick, key: 60 };
        let Gate::Start { id, note, stolen } = v.on(lane, seed, 0.75) else {
            panic!("missing gate")
        };
        assert_eq!(
            note,
            Note {
                lane,
                seed,
                velocity: 0.75
            }
        );
        assert_eq!(stolen, expected);
        if let Some(old) = stolen {
            assert_eq!(id.slot, old.slot);
            assert_ne!(id, old);
        }
        id
    };
    let a = start(&mut v, 0, 0, None);
    assert_eq!(v.off(0), Gate::Release(a));
    v.advance(|_, _, _| {});
    v.feedback(a, 0.8, false);
    let b = start(&mut v, 0, 1, None);
    assert_ne!(a.slot, b.slot);
    assert_eq!(v.off(0), Gate::Release(b));
    v.advance(|_, _, _| {});
    v.feedback(b, 0.1, false);
    // Oldest release wins even though it is louder.
    let c = start(&mut v, 0, 2, Some(a));
    let d = start(&mut v, 1, 2, Some(b));
    v.advance(|_, _, _| {});
    v.feedback(c, 0.2, false);
    v.feedback(d, 0.6, false);
    v.feedback(a, 0., true); // stale completion must not free c
    let e = start(&mut v, 2, 3, Some(c));
    assert_eq!(v.off(0), Gate::None);
    assert_eq!(v.off(2), Gate::Release(e));
    v.feedback(e, 0., true);
    assert_eq!(start(&mut v, 2, 4, None).slot, e.slot);
}

#[test]
fn v5_repeat_steal_retains_last_mixed_sample() {
    let mut fade = <Fade as Default>::default();
    let mut mixed = [1., -1.];
    for duration in [12, 48] {
        fade.replace(mixed, 48000);
        let from = mixed;
        for frame in 1..=duration {
            mixed = fade.mix([0.; 2]);
            for ch in 0..2 {
                let expected = from[ch] * (1. - frame as f32 / 48.);
                assert!((mixed[ch] - expected).abs() < 1e-6, "frame {frame}");
            }
        }
    }
    assert_eq!(mixed, [0.; 2]);
}
