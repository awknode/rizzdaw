//! Offline oscillator probe. Run with NEW_DIR; stdout is timing CSV.
//! The same seeded chord and continuous controls must survive every partition.
use rizz_dsp::forge::{
    Seed,
    osc::{Osc, OscParams, Oscillator, Warp},
    recipes,
    tables::{TableBank, Tables},
};
use std::{env, f64::consts::TAU, fs, io, path::PathBuf, time::Instant};

const CHUNKS: [usize; 7] = [32, 64, 127, 256, 511, 1024, 2048];
const AMOUNT: f32 = 0.875;

struct Chord {
    rate: usize,
    keys: Vec<u8>,
    // Prepared outside the timed loop: pitch multiplier and morph position.
    controls: Vec<(f64, f32)>,
}

impl Chord {
    fn new(rate: usize, count: usize) -> Self {
        let keys = (0..count)
            .map(|i| [45, 52, 60, 64, 71, 76, 83, 88][i % 8] + (i / 8) as u8 * 3)
            .collect();
        let controls = (0..rate / 8)
            .map(|i| {
                let t = i as f64 / rate as f64;
                let bend = (0.5 * (TAU * 8. * t).sin()).exp2();
                let pos = 0.5 - 0.5 * (TAU * 8. * t).cos();
                (bend, pos as f32)
            })
            .collect();
        Self {
            rate,
            keys,
            controls,
        }
    }

    fn render(&self, bank: &Tables, warp: Warp, lanes: u8, chunk: usize) -> (Vec<u8>, f64) {
        let mut voices: Vec<_> = self
            .keys
            .iter()
            .map(|&key| {
                let mut osc = Osc::default();
                osc.reset(Seed {
                    note_tick: 960,
                    key,
                });
                let hz = 440. * ((f64::from(key) - 69.) / 12.).exp2();
                (osc, hz / self.rate as f64)
            })
            .collect();
        let params = OscParams {
            pos: 0.,
            warp,
            amount: AMOUNT,
            unison: lanes,
            detune_cents: 13.,
            curve: 1.,
            spread: 0.8,
            blend: 0.5,
            random: 0.75,
        };
        let gain = 0.25 / (voices.len() as f32).sqrt();
        let mut output = vec![[0_f32; 2]; self.controls.len()];
        let start = Instant::now();
        for (block, controls) in output.chunks_mut(chunk).zip(self.controls.chunks(chunk)) {
            for (osc, step) in &mut voices {
                for (frame, &(bend, pos)) in block.iter_mut().zip(controls) {
                    let [l, r] = osc.next(bank, *step * bend, OscParams { pos, ..params });
                    frame[0] += gain * l;
                    frame[1] += gain * r;
                }
            }
        }
        let ns = start.elapsed().as_secs_f64() * 1e9 / output.len() as f64;
        assert!(output.iter().flatten().all(|x| x.is_finite()));
        assert!(output.iter().flatten().any(|x| x.abs() > 0.001));
        let pcm = output
            .into_iter()
            .flatten()
            .flat_map(f32::to_le_bytes)
            .collect();
        (pcm, ns)
    }
}

fn main() -> io::Result<()> {
    let dir = PathBuf::from(env::args_os().nth(1).expect("NEW_DIR"));
    fs::create_dir(&dir)?;
    let frames = recipes::find("Basic").unwrap().frames();
    let banks = [
        ("legacy", Tables::build(&frames).unwrap(), Warp::PulseWidth),
        (
            "quarter",
            Tables::build_static_pulse(&frames, AMOUNT).unwrap(),
            Warp::None,
        ),
        (
            "dense",
            Tables::build_static_pulse_dense(&frames, AMOUNT).unwrap(),
            Warp::None,
        ),
    ];
    println!("rate,voices,lanes,chunk,mode,ns_per_frame");
    for rate in [44100, 48000, 88200, 96000] {
        for count in [1, 4, 8, 16, 32] {
            let chord = Chord::new(rate, count);
            for lanes in [1, 5] {
                let mut reference = Vec::new();
                for (label, bank, warp) in &banks {
                    let (pcm, _) = chord.render(bank, *warp, lanes, chord.controls.len());
                    fs::write(
                        dir.join(format!("{rate}-{count}-{lanes}-{label}.f32")),
                        &pcm,
                    )?;
                    reference.push(pcm);
                }
                for (i, chunk) in CHUNKS.into_iter().enumerate() {
                    for offset in 0..banks.len() {
                        let index = (i + offset) % banks.len();
                        let (label, bank, warp) = &banks[index];
                        let (pcm, ns) = chord.render(bank, *warp, lanes, chunk);
                        assert!(
                            pcm == reference[index],
                            "{rate} {count} {lanes} {chunk} {label}"
                        );
                        println!("{rate},{count},{lanes},{chunk},{label},{ns:.3}");
                    }
                }
            }
        }
    }
    Ok(())
}
