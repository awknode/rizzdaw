//! Offline: cargo run --offline --locked -p rizz-dsp --release --example forge_filter_probe
//!
//! One row per mono filter setting. The noise sweep borrows the stimulus from
//! SPEC R-DSP-02, not its Q=18 biquad's 100x RMS limit: Forge uses normalized
//! resonance (docs/forge-design.md, V2). Negative headroom means a sample peak
//! above full scale; neither that nor a sustaining ladder tail is a failure.
use rizz_dsp::forge::filter::{Filter, FilterParams, Mode, Zdf};
use std::f64::consts::TAU;

const LEVEL: f32 = 0.125;
const CUTOFF: f32 = 1000.0;

#[derive(Default)]
struct Window {
    peak: f64,
    energy: f64,
    frames: u32,
}

impl Window {
    fn push(&mut self, sample: f32) {
        let x = f64::from(sample);
        self.peak = self.peak.max(x.abs());
        self.energy += x * x;
        self.frames += 1;
    }

    fn rms(&self) -> f64 {
        (self.energy / f64::from(self.frames)).sqrt()
    }
}

fn probe(rate: u32, label: &str, p: FilterParams) -> Result<(), String> {
    let mut filter = Zdf::prepare(rate);
    let n = rate / 10; // 100 ms per window at every rate
    let resonance = p.resonance;
    let measure = |filter: &mut Zdf, name: &str, stimulus: &mut dyn FnMut(u32) -> (f32, f32)| {
        let mut input = Window::default();
        let mut output = Window::default();
        for i in 0..n {
            let (x, cutoff_hz) = stimulus(i);
            let y = filter.process(x, FilterParams { cutoff_hz, ..p });
            if !x.is_finite() || !(20.0..=20_000.0).contains(&cutoff_hz) || !y.is_finite() {
                return Err(format!(
                    "{rate} Hz {label} r={resonance} {name}[{i}]: x={x}, cutoff={cutoff_hz}, y={y}"
                ));
            }
            input.push(x);
            output.push(y);
        }
        if input.peak > 0.0 && output.peak == 0.0 {
            return Err(format!(
                "{rate} Hz {label} r={resonance} {name}: silent response"
            ));
        }
        Ok((input, output))
    };

    // Identical seeded noise across settings; log sweep includes both endpoints.
    let mut seed = 0x1234_5678_u32;
    let (noise, sweep) = measure(&mut filter, "sweep", &mut |i| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let x = LEVEL * (seed as i32 as f32 / 2_147_483_648.0);
        let t = f64::from(i) / f64::from(n - 1);
        (x, (20.0 * 1000.0_f64.powf(t)) as f32)
    })?;

    // Start the resonant sine and DC step independently. Preserve the step's
    // state through two silent windows to distinguish ringing from sustain.
    filter.reset();
    let (_, tone) = measure(&mut filter, "tone", &mut |i| {
        let phase = TAU * f64::from(CUTOFF) * f64::from(i) / f64::from(rate);
        (LEVEL * phase.sin() as f32, CUTOFF)
    })?;
    filter.reset();
    let (_, step) = measure(&mut filter, "step", &mut |_| (LEVEL, CUTOFF))?;
    let (_, early) = measure(&mut filter, "early", &mut |_| (0.0, CUTOFF))?;
    let (_, late) = measure(&mut filter, "late", &mut |_| (0.0, CUTOFF))?;

    println!(
        "{rate},{label},{resonance},{:.9},{:.9},{:.9},{:.9},{:.9},{:.6},{:.9},{:.9e},{:.9e}",
        noise.rms(),
        sweep.peak,
        sweep.peak / noise.rms(),
        sweep.rms(),
        tone.peak,
        -20.0 * tone.peak.log10(),
        step.peak,
        early.rms(),
        late.rms()
    );
    Ok(())
}

fn main() -> Result<(), String> {
    println!(
        "rate_hz,filter,resonance,noise_rms,sweep_peak,sweep_peak_per_input_rms,sweep_rms,\
              tone_peak,tone_headroom_db,step_peak,tail_rms_0_100ms,tail_rms_100_200ms"
    );
    for rate in [44_100, 48_000, 88_200, 96_000] {
        for (label, mode, cascade) in [
            ("low", Mode::Low, false),
            ("low_cascade", Mode::Low, true),
            ("ladder", Mode::Ladder, false),
        ] {
            for resonance in [0.35, 1.0] {
                probe(
                    rate,
                    label,
                    FilterParams {
                        mode,
                        cascade,
                        cutoff_hz: CUTOFF,
                        resonance,
                        drive_db: 0.0,
                        vowel: 0.0,
                        negative_feedback: false,
                    },
                )?;
            }
        }
    }
    Ok(())
}
