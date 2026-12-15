//! Local visualizations, completely separate from the render plan.
use super::Draft;
use rizz_dsp::forge::{
    filter::{Filter, FilterParams, Mode, Zdf},
    recipes,
    tables::CYCLE,
};

pub struct Frames {
    pub name: &'static str,
    frames: Vec<[f32; CYCLE]>,
}
impl Frames {
    /// Build on a worker. Cache all frames so movement never rebuilds the recipe.
    pub fn build(recipe: &'static recipes::Recipe) -> Self {
        Self {
            name: recipe.name,
            frames: recipe.frames(),
        }
    }
    pub fn samples(&self, position: f32) -> Vec<f32> {
        let last = self.frames.len() - 1;
        let x = position.clamp(0., 1.) * last as f32;
        let first = x as usize;
        let a = &self.frames[first];
        let b = &self.frames[(first + 1).min(last)];
        (0..CYCLE)
            .map(|i| a[i] + x.fract() * (b[i] - a[i]))
            .collect()
    }
}

#[derive(PartialEq, Clone)]
pub struct Response {
    mode: String,
    cascade: bool,
    negative: bool,
    cutoff: f32,
    resonance: f32,
    drive: f32,
    vowel: f32,
}
impl Response {
    pub fn read(d: &Draft, n: usize) -> Self {
        let control = |k: &str| d.value(&format!("filter{n}.{k}")).unwrap_or_default();
        let plain = |k: &str| d.plain(&format!("filter{n}.{k}")).unwrap_or_default() as f32;
        Self {
            mode: control("mode").as_str().unwrap_or("off").into(),
            cascade: control("cascade") == true,
            negative: control("negative") == true,
            cutoff: plain("cutoff"),
            resonance: plain("resonance"),
            drive: plain("drive"),
            vowel: plain("vowel"),
        }
    }
    /// Small-signal impulse response at 48 kHz. Plot +/- 36 dB on a log Hz axis.
    pub fn curve(&self) -> Vec<f32> {
        let mode = match self.mode.as_str() {
            "low" => Mode::Low,
            "high" => Mode::High,
            "band" => Mode::Band,
            "notch" => Mode::Notch,
            "peak" => Mode::Peak,
            "comb" => Mode::Comb,
            "formant" => Mode::Formant,
            "ladder" => Mode::Ladder,
            _ => return vec![0.; 128],
        };
        let params = FilterParams {
            mode,
            cascade: self.cascade,
            negative_feedback: self.negative,
            cutoff_hz: self.cutoff,
            resonance: self.resonance,
            drive_db: self.drive,
            vowel: self.vowel,
        };
        let mut dsp = Zdf::prepare(48000);
        let response: Vec<_> = (0..4096)
            .map(|i| f64::from(dsp.process(if i == 0 { 0.001 } else { 0. }, params)) * 1000.)
            .collect();
        (0..128)
            .map(|i| {
                let hz = 20. * 1000_f64.powf(f64::from(i) / 127.);
                let (s, c) = (std::f64::consts::TAU * hz / 48000.).sin_cos();
                let (mut re, mut im) = (0., 0.);
                for &v in &response {
                    (re, im) = (v + re * c - im * s, re * s + im * c);
                }
                (20. * re.hypot(im).max(1e-6).log10() / 36.).clamp(-1., 1.) as f32
            })
            .collect()
    }
}
