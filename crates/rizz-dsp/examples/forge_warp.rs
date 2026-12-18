//! Offline spectrum probe: `cargo run -p rizz-dsp --example forge_warp`.
use rizz_dsp::forge::{
    Seed,
    osc::{Osc, OscParams, Oscillator, Warp},
    tables::{CYCLE, TableBank, Tables},
};
use rustfft::{FftPlanner, num_complex::Complex};
use std::f64::consts::TAU;

const N: usize = 8192;
const RATE: f64 = 48_000.0;

fn main() {
    let sine = std::array::from_fn(|i| (TAU * i as f64 / CYCLE as f64).sin() as f32);
    let bank = Tables::build(&[sine]).expect("valid sine frame");
    let fft = FftPlanner::<f64>::new().plan_fft_forward(N);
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
    println!("bin        Hz  warp           mean/DC  folded/harmonic power (dB)");
    for bin in [73_usize, 137, 293] {
        // Integer cycles in the FFT window, so no taper is needed.
        let step = bin as f64 / N as f64;
        let hz = RATE * step;
        for (label, params) in [("none", dry), ("PW=1", extreme)] {
            let mut osc = Osc::default();
            osc.reset(Seed {
                note_tick: 0,
                key: 69,
            });
            for sample in &mut bins {
                *sample = Complex::from(f64::from(osc.next(&bank, step, params)[0]));
            }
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
            println!("{bin:3}  {hz:8.3}  {label:6}  {mean:14.8}  {db:9.2}");
        }
    }
    println!(
        "Folded = nonharmonic bins through Nyquist; excludes DC and misses aliases that land on harmonics."
    );
}
