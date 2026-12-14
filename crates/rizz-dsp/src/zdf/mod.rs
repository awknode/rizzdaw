//! V2: topology-preserving filters shared by instruments and effects.
#[derive(Clone, Copy)]
pub enum Mode {
    Low,
    Band,
    High,
    Notch,
    Peak,
    Ladder,
    Comb,
    Formant,
}

#[derive(Clone, Copy)]
pub struct FilterParams {
    pub mode: Mode,
    pub cascade: bool,
    pub cutoff_hz: f32,
    pub resonance: f32,
    pub drive_db: f32,
    pub vowel: f32,
    pub negative_feedback: bool,
}

pub trait Filter: Send + Sized {
    fn prepare(sample_rate: u32) -> Self;
    fn reset(&mut self);
    fn process(&mut self, input: f32, params: FilterParams) -> f32;
}

pub struct Zdf;
impl Filter for Zdf {
    fn prepare(_: u32) -> Self {
        Self
    }
    fn reset(&mut self) {}
    fn process(&mut self, _: f32, _: FilterParams) -> f32 {
        0.
    }
}

#[test]
fn v2_butterworth_cutoff() {
    for mode in [Mode::Low, Mode::High] {
        let mut filter = Zdf::prepare(48000);
        let p = FilterParams {
            mode,
            cascade: false,
            cutoff_hz: 1000.,
            resonance: 0.,
            drive_db: 0.,
            vowel: 0.,
            negative_feedback: false,
        };
        let mut power = 0.;
        for i in 0..4800 {
            let y = filter.process(0.01 * (std::f32::consts::TAU * i as f32 / 48.).sin(), p);
            if i >= 2400 {
                power += y * y;
            }
        }
        let db = 10. * (power / (1200. * 0.01 * 0.01)).log10();
        assert!((db + 3.0103).abs() <= 0.5, "{db} dB");
    }
}
