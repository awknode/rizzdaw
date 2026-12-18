//! Offline single-lane comparison using the real Forge oscillator. Sine only:
//! the analytically known width-dependent mean is not valid for other frames.
use rizz_dsp::forge::{
    osc::{Osc, OscParams, Oscillator, Warp},
    tables::{CYCLE, TableBank, Tables},
};
use std::{env, f64::consts::TAU, fs, hint::black_box, io, path::PathBuf, time::Instant};

const N: usize = 8192;
const DELAY: usize = 16;
const RATE: f64 = 137. / N as f64;
const PARAMS: OscParams = OscParams {
    pos: 0.,
    warp: Warp::PulseWidth,
    amount: 0.,
    unison: 1,
    detune_cents: 10.,
    curve: 1.,
    spread: 0.5,
    blend: 0.5,
    random: 0.,
};

// Two contiguous copies eliminate wrap branches inside the dot product.
struct Stream<const R: usize> {
    osc: Osc,
    previous: f32,
    primed: bool,
    history: [f32; 258],
    cursor: usize,
}

impl<const R: usize> Stream<R> {
    fn new() -> Self {
        Self {
            osc: Osc::default(),
            previous: 0.,
            primed: false,
            history: [0.; 258],
            cursor: 0,
        }
    }

    fn tick(&mut self, bank: &Tables, amount: f32, taps: &[f32]) -> f32 {
        if R == 1 {
            return self.osc.next(bank, RATE, OscParams { amount, ..PARAMS })[0];
        }
        // Wait for both width knots before advancing the carrier. Otherwise
        // the automation trails the oscillator phase by a whole host frame.
        if !self.primed {
            self.previous = amount;
            self.primed = true;
            return 0.;
        }
        let mut out = 0.;
        for sub in 0..R {
            let a = self.previous + (amount - self.previous) * (sub as f32 / R as f32);
            let x = self.osc.next(
                bank,
                RATE / R as f64,
                OscParams {
                    amount: a,
                    ..PARAMS
                },
            )[0] + a * (1.96 / std::f32::consts::PI);
            let len = taps.len();
            self.history[self.cursor] = x;
            self.history[self.cursor + len] = x;
            self.cursor = (self.cursor + 1) % len;
            if sub == 0 {
                let recent = &self.history[self.cursor..self.cursor + len];
                let center = R * DELAY;
                out = taps[center] * recent[center];
                for k in 0..center {
                    if k % R != 0 {
                        out += taps[k] * (recent[k] + recent[len - 1 - k]);
                    }
                }
            }
        }
        self.previous = amount;
        out
    }
}

fn run<const R: usize>(
    bank: &Tables,
    controls: &[f32],
    taps: &[f32],
    block: usize,
) -> (Vec<f32>, f64) {
    assert!(R == 1 || taps.len() == 2 * DELAY * R + 1);
    let mut state = Stream::<R>::new();
    let mut y = vec![0.; N];
    let start = Instant::now();
    for _ in 0..4 {
        for (src, dst) in controls.chunks(block).zip(y.chunks_mut(block)) {
            for (&amount, sample) in src.iter().zip(dst) {
                *sample = state.tick(bank, amount, taps);
            }
        }
        black_box(&y);
    }
    (y, start.elapsed().as_secs_f64() * 1e9 / (4 * N) as f64)
}

fn main() -> io::Result<()> {
    let dir = PathBuf::from(
        env::args_os()
            .nth(1)
            .expect("directory with 2x.f32 and 4x.f32 taps"),
    );
    let taps = |rate| -> io::Result<Vec<f32>> {
        let bytes = fs::read(dir.join(format!("{rate}x.f32")))?;
        let (words, trailing) = bytes.as_chunks::<4>();
        if !trailing.is_empty() {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        Ok(words.iter().copied().map(f32::from_le_bytes).collect())
    };
    let (two, four) = (taps(2)?, taps(4)?);
    let frame = std::array::from_fn(|i| (TAU * i as f64 / CYCLE as f64).sin() as f32);
    let bank = Tables::build(&[frame]).unwrap();
    for speed in [1, 29] {
        let controls = (0..N)
            .map(|i| (0.5 - 0.5 * (TAU * speed as f64 * i as f64 / N as f64).cos()) as f32)
            .collect::<Vec<_>>();
        let mut timings = [[0.; 7]; 3];
        let mut reference = [vec![], vec![], vec![]];
        for (round, block) in [32, 64, 127, 256, 511, 1024, 2048].into_iter().enumerate() {
            for i in 0..3 {
                let mode = (round + i) % 3;
                let (y, time) = match mode {
                    0 => run::<1>(&bank, &controls, &[], block),
                    1 => run::<2>(&bank, &controls, &two, block),
                    _ => run::<4>(&bank, &controls, &four, block),
                };
                assert!(y.iter().all(|x| x.is_finite()));
                timings[mode][round] = time;
                if round == 0 {
                    fs::write(
                        dir.join(format!("stream-{}-{speed}.f32", 1 << mode)),
                        y.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>(),
                    )?;
                    reference[mode] = y;
                } else {
                    assert!(
                        y.iter()
                            .zip(&reference[mode])
                            .all(|(x, v)| x.to_bits() == v.to_bits())
                    );
                }
            }
        }
        for (mode, mut times) in timings.into_iter().enumerate() {
            times.sort_by(f64::total_cmp);
            println!(
                "speed {speed} {}x median {:.2} ns/sample ({:.2}..{:.2})",
                1 << mode,
                times[3],
                times[0],
                times[6]
            );
        }
    }
    Ok(())
}
