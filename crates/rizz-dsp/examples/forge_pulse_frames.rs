//! Offline static-width exports for the independent recipe-frame oracle.
use rizz_dsp::forge::{
    osc::{Osc, OscParams, Oscillator, Warp},
    recipes,
    tables::{TableBank, Tables},
};
use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    let dir = PathBuf::from(env::args_os().nth(1).expect("NEW_DIR"));
    fs::create_dir(&dir)?;
    for (label, name, index) in [
        ("saw", "Basic", 4),
        ("square", "Basic", 8),
        ("vowel", "Underpass Choir", 3),
        ("phased", "Needle Flag", 5),
    ] {
        let frame = recipes::find(name).unwrap().frames()[index];
        let source = Tables::build(&[frame]).unwrap();
        let save = |tag: &str, x: &[f32]| {
            let bytes: Vec<_> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
            fs::write(dir.join(format!("{label}-{tag}.f32")), bytes)
        };
        save("source", &frame)?;
        for eighths in [4, 7, 8] {
            let amount = eighths as f32 / 8.;
            let baked = Tables::build_static_pulse(&[frame], amount).unwrap();
            for bin in [11, 73, 137, 293] {
                for (mode, factor) in [("legacy", 1), ("baked", 1), ("high", 2), ("high", 4)] {
                    let (bank, warp) = if mode == "baked" {
                        (&baked, Warp::None)
                    } else {
                        (&source, Warp::PulseWidth)
                    };
                    let params = OscParams {
                        pos: 0.,
                        warp,
                        amount,
                        unison: 1,
                        detune_cents: 10.,
                        curve: 1.,
                        spread: 0.5,
                        blend: 0.5,
                        random: 0.,
                    };
                    let mut osc = Osc::default();
                    let n = 8192 * factor;
                    let samples: Vec<_> = (0..n)
                        .map(|_| osc.next(bank, bin as f64 / n as f64, params)[0])
                        .collect();
                    save(&format!("{eighths}-{bin}-{mode}-{factor}"), &samples)?;
                }
            }
        }
    }
    Ok(())
}
