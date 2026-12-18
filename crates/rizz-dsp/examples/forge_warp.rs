//! Offline probe: `cargo run -p rizz-dsp --release --example forge_warp -- [OUTPUT_DIR]`.
//! Optional output: 12 seconds per file, mono 48 kHz, headerless little-endian f32.
use rizz_dsp::forge::{
    Seed,
    osc::{Osc, OscParams, Oscillator, Warp},
    tables::{CYCLE, TableBank, Tables},
};
use rustfft::{Fft, FftPlanner, num_complex::Complex};
use std::{
    env,
    f64::consts::TAU,
    fs, io,
    path::{Path, PathBuf},
    time::Instant,
};

const N: usize = 8192;
const RATE: f64 = 48_000.0;
const HIGH_N: usize = 64 * N;

// Analytic sine with PW=1: the positive half-cycle occupies 1% of the period.
fn reference(bin: usize, fft: &dyn Fft<f64>) -> Vec<Complex<f64>> {
    let mut high: Vec<_> = (0..HIGH_N)
        .map(|i| {
            let x = (i * bin % HIGH_N) as f64 / HIGH_N as f64;
            let phase = if x < 0.01 {
                0.5 * x / 0.01
            } else {
                0.5 + 0.5 * (x - 0.01) / 0.99
            };
            Complex::from((TAU * phase).sin())
        })
        .collect();
    fft.process(&mut high);
    // Ideal low-pass: keep both spectral wings strictly below 24 kHz.
    // Omit DC; the overall FFT scale cancels in RMS matching.
    let mut bins = vec![Complex::default(); N];
    bins[1..N / 2].copy_from_slice(&high[1..N / 2]);
    bins[N / 2 + 1..].copy_from_slice(&high[HIGH_N - N / 2 + 1..]);
    bins
}

// Parseval: Euclidean distance of unit-energy complex spectra equals the
// relative RMS error of the phase-aligned, AC-only, RMS-matched waveforms.
fn relative_error(actual: &[Complex<f64>], ideal: &[Complex<f64>]) -> f64 {
    let norm = |x: &[Complex<f64>]| x[1..].iter().map(|v| v.norm_sqr()).sum::<f64>().sqrt();
    let (a, b) = (norm(actual), norm(ideal));
    actual[1..]
        .iter()
        .zip(&ideal[1..])
        .map(|(&x, &y)| (x / a - y / b).norm_sqr())
        .sum::<f64>()
        .sqrt()
}

fn melody(bank: &Tables, params: OscParams) -> Vec<u8> {
    // Four six-note phrases, half a second per note. The phase runs through
    // the pitch changes; both recordings get the same 10 ms fades and gain.
    let notes = [
        33, 40, 48, 47, 43, 40, 52, 55, 62, 59, 64, 67, 69, 76, 84, 83, 79, 88, 93, 100, 95, 86,
        76, 57,
    ];
    let length = RATE as usize / 2;
    let fade = RATE as usize / 100;
    let mut bytes = Vec::with_capacity(notes.len() * length * 4);
    let mut osc = Osc::default();
    for key in notes {
        let step = 440.0 * ((f64::from(key) - 69.0) / 12.0).exp2() / RATE;
        for i in 0..length {
            let edge = i.min(length - 1 - i).min(fade) as f32 / fade as f32;
            let gain = 0.5 * edge * edge * (3.0 - 2.0 * edge);
            let sample = gain * osc.next(bank, step, params)[0];
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
    }
    bytes
}

fn write_samples(path: PathBuf, samples: impl Iterator<Item = f32>) -> io::Result<()> {
    let data: Vec<_> = samples.flat_map(f32::to_le_bytes).collect();
    fs::write(path, data)
}

// Compare fixed amounts against the same coherent source. The moving-width
// experiment interpolates two adjacent prepared banks; no audio-thread baking.
fn sweep(dir: &Path, frames: &[[f32; CYCLE]], raw: &Tables, dry: OscParams) -> io::Result<()> {
    let mut banks = Vec::new();
    for i in 0..=8 {
        let amount = i as f32 / 8.;
        let baked = Tables::build_static_pulse(frames, amount).unwrap();
        if [4, 7, 8].contains(&i) {
            for bin in [11, 73, 137, 293] {
                for (name, bank, params) in [
                    (
                        "legacy",
                        raw,
                        OscParams {
                            warp: Warp::PulseWidth,
                            amount,
                            ..dry
                        },
                    ),
                    ("baked", baked.as_ref(), dry),
                ] {
                    let mut osc = Osc::default();
                    let step = bin as f64 / N as f64;
                    write_samples(
                        dir.join(format!("{name}-{i}-{bin}.f32")),
                        (0..N).map(|_| osc.next(bank, step, params)[0]),
                    )?;
                }
            }
        }
        banks.push(baked);
    }
    for speed in [1, 29] {
        for label in ["legacy", "blend"] {
            let mut osc = Osc::default();
            let step = 137. / N as f64;
            write_samples(
                dir.join(format!("{label}-move-{speed}.f32")),
                (0..N).map(|i| {
                    let amount = 0.5 - 0.5 * (TAU * speed as f64 * i as f64 / N as f64).cos();
                    if label == "legacy" {
                        return osc.next(
                            raw,
                            step,
                            OscParams {
                                warp: Warp::PulseWidth,
                                amount: amount as f32,
                                ..dry
                            },
                        )[0];
                    }
                    let index = ((amount * 8.) as usize).min(7);
                    let phase = step * i as f64;
                    let a = banks[index].sample(phase, 0., step);
                    let b = banks[index + 1].sample(phase, 0., step);
                    a + (amount * 8. - index as f64) as f32 * (b - a)
                }),
            )?;
        }
    }

    // An additional musical control: actual nine-frame Basic recipe, four
    // independent voices, five detuned lanes each, evolving table position.
    let basic = rizz_dsp::forge::recipes::find("Basic").unwrap().frames();
    let start = Instant::now();
    let prepared = Tables::build_static_pulse(&basic, 0.5).unwrap();
    println!("9-frame Basic preparation: {:?}", start.elapsed());
    for (label, bank, warp) in [
        ("legacy", Tables::build(&basic).unwrap(), Warp::PulseWidth),
        ("baked", prepared, Warp::None),
    ] {
        let mut voices: [Osc; 4] = std::array::from_fn(|_| Osc::default());
        let mut bytes = Vec::with_capacity(96000 * 8);
        let start = Instant::now();
        for i in 0..96000 {
            let pos = i as f32 / 95999.;
            let params = OscParams {
                unison: 5,
                spread: 0.8,
                detune_cents: 13.,
                warp,
                amount: 0.5,
                pos,
                ..dry
            };
            let mut sum = [0_f32; 2];
            for (osc, hz) in voices.iter_mut().zip([110., 164.8138, 261.6256, 329.6276]) {
                let pair = osc.next(&bank, hz / RATE, params);
                for ch in 0..2 {
                    sum[ch] += pair[ch] * 0.12;
                }
            }
            for value in sum {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        println!(
            "{label} Basic 4x5 ns/voice/frame {:.2}",
            start.elapsed().as_nanos() as f64 / (96000. * 4.)
        );
        fs::write(dir.join(format!("{label}-chord.f32")), bytes)?;
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let frames = [std::array::from_fn(|i| {
        (TAU * i as f64 / CYCLE as f64).sin() as f32
    })];
    let bank = Tables::build(&frames).expect("valid sine frame");
    let start = Instant::now();
    let pulse = Tables::build_static_pulse(&frames, 1.0).expect("valid static pulse");
    println!("Static PW bank preparation: {:?}", start.elapsed());
    let mut planner = FftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(N);
    let high_fft = planner.plan_fft_forward(HIGH_N);
    let mut bins = vec![Complex::default(); N];
    let dry = OscParams {
        pos: 0.0,
        warp: Warp::None,
        amount: 0.0,
        unison: 1,
        detune_cents: 10.0,
        curve: 1.0,
        spread: 0.5,
        blend: 0.5,
        random: 0.0,
    };
    let extreme = OscParams {
        warp: Warp::PulseWidth,
        amount: 1.0,
        ..dry
    };

    println!("Forge sine | {RATE} Hz | {N} samples | single lane");
    println!(
        "AC RMS error vs 64x low-pass PW=1 reference (dry is a control); render timing excludes FFT."
    );
    println!("bin        Hz  warp           mean/DC  fold/harm dB  RMS error  ns/sample");
    for bin in [73_usize, 137, 293] {
        // Integer cycles in the FFT window, so no taper is needed.
        let step = bin as f64 / N as f64;
        let hz = RATE * step;
        let ideal = reference(bin, high_fft.as_ref());
        for (label, tables, params) in [
            ("none", &bank, dry),
            ("PW=1", &bank, extreme),
            ("static", &pulse, dry),
        ] {
            let mut osc = Osc::default();
            osc.reset(Seed {
                note_tick: 0,
                key: 69,
            });
            let start = Instant::now();
            for sample in &mut bins {
                *sample = Complex::from(f64::from(osc.next(tables, step, params)[0]));
            }
            let ns = start.elapsed().as_secs_f64() * 1e9 / N as f64;
            fft.process(&mut bins);
            let mean = bins[0].re / N as f64;
            let (mut harmonic, mut folded) = (0.0, 0.0);
            for (i, x) in bins.iter().enumerate().take(N / 2 + 1).skip(1) {
                if i.is_multiple_of(bin) {
                    harmonic += x.norm_sqr();
                } else {
                    folded += x.norm_sqr();
                }
            }
            let db = 10.0 * (folded / harmonic).log10();
            let error = 100.0 * relative_error(&bins, &ideal);
            println!(
                "{bin:3}  {hz:8.3}  {label:6}  {mean:14.8}  {db:12.2}  {error:8.2}%  {ns:9.1}"
            );
        }
    }
    println!(
        "Folded = nonharmonic bins through Nyquist; excludes DC and misses aliases that land on harmonics."
    );
    if let Some(dir) = env::args_os().nth(1).map(PathBuf::from) {
        fs::create_dir(&dir)?;
        sweep(&dir, &frames, &bank, dry)?;
        fs::write(dir.join("before.f32"), melody(&bank, extreme))?;
        fs::write(dir.join("after.f32"), melody(&pulse, dry))?;
    }
    Ok(())
}
