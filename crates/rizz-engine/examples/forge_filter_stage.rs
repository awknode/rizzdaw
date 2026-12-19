//! Whole-node headroom: arpeggiated open fifth with an A4 at the filter cutoff.
//! Raw float files can exceed digital full scale. Analyze before listening.
use hound::{SampleFormat, WavSpec, WavWriter};
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::filter::Mode;
use rizz_engine::forge_node::{ForgeNode, LiveEvent, LiveGate, Patch};
use std::{env, path::PathBuf};

fn play(
    hz: u32,
    mode: Mode,
    cascade: bool,
    resonance: f32,
    voices: usize,
    block: usize,
) -> Vec<f32> {
    let mut patch = Patch::wobble();
    patch.filter_enabled = [true, false];
    patch.routes.fill(None);
    let filter = &mut patch.filters[0];
    filter.mode = mode;
    filter.cascade = cascade;
    filter.cutoff_hz = 440.;
    filter.resonance = resonance;
    patch.envelopes[0].release_s = 0.1;
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), hz).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let frames = hz as usize;
    let mut samples = Vec::with_capacity(2 * frames);
    let mut events = Vec::with_capacity(6);
    let positions: Vec<i64> = (0..i64::from(hz)).collect();
    let (mut l, mut r) = (vec![0.; block], vec![0.; block]);
    for start in (0..frames).step_by(block) {
        let n = block.min(frames - start);
        events.clear();
        for (tick, on) in [(0, true), (5, false)] {
            for (i, key) in [69, 57, 64].into_iter().take(voices).enumerate() {
                let lane = i as u8;
                let at = tick * frames / 8 + i * frames / 64;
                if (start..start + n).contains(&at) {
                    let gate = if on {
                        LiveGate::NoteOn {
                            lane,
                            key,
                            velocity: 0.85,
                        }
                    } else {
                        LiveGate::NoteOff { lane }
                    };
                    events.push(LiveEvent {
                        sample: (at - start) as u32,
                        gate,
                    });
                }
            }
        }
        node.render_live(
            &positions[start..start + n],
            &events,
            &mut l[..n],
            &mut r[..n],
            &mut Plain,
        );
        for (&x, &y) in l[..n].iter().zip(&r[..n]) {
            samples.extend([x, y]);
        }
    }
    assert_eq!(node.invalid_samples(), 0);
    assert!(samples.iter().all(|x| x.is_finite()));
    samples
}

struct Plain;
impl rizz_engine::forge_node::Hooks for Plain {}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dest = PathBuf::from(
        env::args_os()
            .nth(1)
            .ok_or("new output directory required")?,
    );
    std::fs::create_dir(&dest)?;
    println!(
        "hz,mode,resonance,voices,peak,rms,dc_left,dc_right,over_full_scale_samples,tail_peak"
    );
    for hz in [44100, 48000, 88200, 96000] {
        for (label, mode, cascade) in [
            ("low", Mode::Low, false),
            ("cascade", Mode::Low, true),
            ("ladder", Mode::Ladder, false),
        ] {
            for resonance in [0.35, 0.85, 1.] {
                for voices in [1, 3] {
                    let x = play(hz, mode, cascade, resonance, voices, 127);
                    let y = play(hz, mode, cascade, resonance, voices, 512);
                    assert!(x.iter().zip(&y).all(|(a, b)| a.to_bits() == b.to_bits()));
                    let peak = |data: &[f32]| data.iter().map(|x| x.abs()).fold(0., f32::max);
                    let rms = (x.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>()
                        / x.len() as f64)
                        .sqrt();
                    let dc = |ch: usize| {
                        x.iter()
                            .skip(ch)
                            .step_by(2)
                            .map(|&v| f64::from(v))
                            .sum::<f64>()
                            / f64::from(hz)
                    };
                    let over = x.iter().filter(|v| v.abs() > 1.).count();
                    let tail = peak(&x[hz as usize * 9 / 10 * 2..]);
                    assert!(rms > 0.);
                    println!(
                        "{hz},{label},{resonance},{voices},{},{rms},{},{},{over},{tail}",
                        peak(&x),
                        dc(0),
                        dc(1)
                    );
                    if hz == 48000 && voices == 3 {
                        let spec = WavSpec {
                            channels: 2,
                            sample_rate: hz,
                            bits_per_sample: 32,
                            sample_format: SampleFormat::Float,
                        };
                        let mut wav =
                            WavWriter::create(dest.join(format!("{label}-{resonance}.wav")), spec)?;
                        for v in x {
                            wav.write_sample(v)?;
                        }
                        wav.finalize()?;
                    }
                }
            }
        }
    }
    Ok(())
}
