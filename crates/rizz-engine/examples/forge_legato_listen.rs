//! forge_legato_listen OUTPUT_DIR — listen to the accents and pedal-note returns
//! in legato.wav against the same line at constant velocity in equal.wav.
use hound::{SampleFormat, WavSpec, WavWriter};
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::voice::{Gate, Mode};
use rizz_engine::forge_node::{ForgeNode, Hooks, LiveEvent, LiveGate, Patch};
use std::{env, error::Error, fs, path::PathBuf};

const RATE: u32 = 48_000;
const FRAMES: usize = 6 * RATE as usize;
const SIXTEENTH: usize = RATE as usize / 8; // 120 BPM
type Result<T> = std::result::Result<T, Box<dyn Error>>;

// On/off sixteenths, lane, MIDI key, velocity. Lane 0 holds D, C, D.
// The middle bar flips the accents: the returns are louder than the melody.
const RIFF: [(usize, usize, u8, u8, f32); 15] = [
    (0, 15, 0, 38, 0.22),
    (2, 4, 1, 41, 0.84),
    (5, 7, 1, 45, 0.96),
    (8, 11, 1, 48, 1.00),
    (12, 13, 1, 45, 0.76),
    (16, 31, 0, 36, 0.98),
    (18, 20, 1, 40, 0.26),
    (21, 23, 1, 43, 0.18),
    (24, 27, 1, 50, 0.38),
    (28, 30, 1, 43, 0.24),
    (32, 46, 0, 38, 0.30),
    (33, 35, 1, 50, 1.00),
    (36, 38, 1, 45, 0.88),
    (39, 41, 1, 41, 0.96),
    (42, 43, 1, 40, 0.78),
];

fn score() -> (Vec<(usize, LiveGate)>, String) {
    let mut edges = Vec::new();
    for (on, off, lane, key, velocity) in RIFF {
        edges.push((on * SIXTEENTH, lane, key, velocity));
        edges.push((off * SIXTEENTH, lane, key, 0.));
    }
    edges.sort_by_key(|edge| edge.0);
    let mut csv = String::from("frame,lane,kind,key,velocity\n");
    let mut notes = Vec::new();
    for (frame, lane, key, velocity) in edges {
        let (kind, gate) = if velocity == 0. {
            ("off", LiveGate::NoteOff { lane })
        } else {
            (
                "on",
                LiveGate::NoteOn {
                    lane,
                    key,
                    velocity,
                },
            )
        };
        csv.push_str(&format!("{frame},{lane},{kind},{key},{velocity}\n"));
        notes.push((frame, gate));
    }
    (notes, csv)
}

// Observe the voice manager while keeping Forge's default oscillator mix.
#[derive(Default)]
struct Retargets(usize);
impl Hooks for Retargets {
    fn gate(&mut self, event: Gate) {
        if matches!(
            event,
            Gate::Retarget {
                retrigger: false,
                ..
            }
        ) {
            self.0 += 1;
        }
    }
}

fn render<const BLOCK: usize>(notes: &[(usize, LiveGate)]) -> Result<Vec<f32>> {
    let mut patch = Patch::wobble();
    patch.voices.mode = Mode::Legato;
    patch.voices.glide_s = 0.018;
    patch.routes.fill(None);
    // A little saw behind a sine, fixed phase and a stationary low-pass.
    for osc in &mut patch.oscillators {
        osc.unison = 1;
        osc.random = 0.;
        osc.detune_cents = 0.;
    }
    patch.levels = [0.24, 0.76];
    patch.filter_enabled = [true, false];
    patch.filters[0].cutoff_hz = 360.;
    patch.filters[0].resonance = 0.;
    patch.envelopes[0].attack_s = 0.012;
    patch.envelopes[0].sustain = 1.;
    patch.envelopes[0].release_s = 0.09;

    let map = ConstantTempoMap::new(TempoBpm::new(120.)?, RATE)?;
    let mut node = ForgeNode::prepare(map, patch, &[]).map_err(|e| format!("Forge: {e:?}"))?;
    let mut retargets = Retargets::default();
    let mut audio = Vec::with_capacity(2 * FRAMES);
    let mut events = Vec::with_capacity(notes.len());
    for start in (0..FRAMES).step_by(BLOCK) {
        let n = BLOCK.min(FRAMES - start);
        events.clear();
        for &(frame, gate) in notes {
            if (start..start + n).contains(&frame) {
                events.push(LiveEvent {
                    sample: (frame - start) as u32,
                    gate,
                });
            }
        }
        let positions: [i64; BLOCK] = std::array::from_fn(|i| (start + i) as i64);
        let (mut left, mut right) = ([0.; BLOCK], [0.; BLOCK]);
        node.render_live(
            &positions[..n],
            &events,
            &mut left[..n],
            &mut right[..n],
            &mut retargets,
        );
        for i in 0..n {
            audio.extend([left[i], right[i]]);
        }
    }
    assert_eq!(node.invalid_samples(), 0);
    assert_eq!(retargets.0, 24);
    Ok(audio)
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let (Some(dir), None) = (args.next(), args.next()) else {
        return Err("usage: forge_legato_listen OUTPUT_DIR".into());
    };
    let dir = PathBuf::from(dir);
    let (legato, csv) = score();
    let mut equal = legato.clone();
    for (_, gate) in &mut equal {
        if let LiveGate::NoteOn { velocity, .. } = gate {
            *velocity = 0.70;
        }
    }
    for (name, notes) in [("legato.wav", &legato), ("equal.wav", &equal)] {
        let audio = render::<127>(notes)?;
        let reference = render::<512>(notes)?;
        assert_eq!(audio.len(), reference.len());
        for (i, (a, b)) in audio.iter().zip(reference).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "{name}: interleaved sample {i}");
        }
        let mut wav = WavWriter::create(
            dir.join(name),
            WavSpec {
                channels: 2,
                sample_rate: RATE,
                bits_per_sample: 32,
                sample_format: SampleFormat::Float,
            },
        )?;
        for sample in audio {
            wav.write_sample(sample)?;
        }
        wav.finalize()?;
    }
    fs::write(dir.join("events.csv"), csv)?;
    Ok(())
}
