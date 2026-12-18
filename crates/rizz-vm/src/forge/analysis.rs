//! Local visualizations, completely separate from the render plan.
use super::Draft;
use rizz_dsp::forge::{
    env::{Adsr, Env, Envelope, Retrigger},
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

/// Descriptor-backed ADSR settings for one envelope, read in physical units.
#[derive(PartialEq, Clone)]
pub struct EnvelopeShape {
    pub attack_s: f32,
    pub decay_s: f32,
    pub sustain: f32,
    pub release_s: f32,
    pub curves: [f32; 3],
}

impl EnvelopeShape {
    /// Fixed visual hold time between decay and release. Hosts may draw the
    /// same normalized samples against their own time axis.
    pub const PREVIEW_HOLD_S: f32 = 0.25;
    const PREVIEW_RATE: u32 = 1200;

    pub fn read(d: &Draft, n: usize) -> Self {
        let plain = |key: &str| d.plain(&format!("env{n}.{key}")).unwrap_or_default() as f32;
        Self {
            attack_s: plain("attack"),
            decay_s: plain("decay"),
            sustain: plain("sustain"),
            release_s: plain("release"),
            curves: [
                plain("attack_curve"),
                plain("decay_curve"),
                plain("release_curve"),
            ],
        }
    }

    fn params(&self) -> Adsr {
        Adsr {
            attack_s: self.attack_s,
            decay_s: self.decay_s,
            sustain: self.sustain,
            release_s: self.release_s,
            curves: self.curves,
        }
    }

    /// Render a gate-on/hold/gate-off preview through the canonical Forge
    /// envelope processor. This is analysis only; no envelope state or render
    /// plan is shared with audio.
    pub fn samples(&self, points: usize) -> Vec<f32> {
        if points < 2 {
            return Vec::new();
        }
        let frames = |seconds: f32| {
            (f64::from(seconds) * f64::from(Self::PREVIEW_RATE))
                .round()
                .max(0.) as usize
        };
        let gate_off = frames(self.attack_s) + frames(self.decay_s) + frames(Self::PREVIEW_HOLD_S);
        let total = (gate_off + frames(self.release_s)).max(2);
        let mut env = Env::default();
        env.gate_on(Retrigger::Restart);
        let params = self.params();
        let mut raw = Vec::with_capacity(total);
        for frame in 0..total {
            if frame == gate_off {
                env.gate_off();
            }
            raw.push(env.next(params, Self::PREVIEW_RATE));
        }
        let last = raw.len() - 1;
        (0..points)
            .map(|i| {
                if i == points - 1 {
                    return raw[last];
                }
                let start = i * last / (points - 1);
                let end = ((i + 1) * last / (points - 1)).max(start);
                raw[start..=end]
                    .iter()
                    .copied()
                    .fold(raw[start], f32::max)
            })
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
