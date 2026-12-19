//! forge_clock_listen OUTPUT_DIR — compare the same riff at 120/60/120 and steady 120.
//! Listen for the low-pass opening on each attack and alternating every half beat.
use hound::{SampleFormat, WavSpec, WavWriter};
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::{
    forge::lfo::{Origin, Rate, Shape},
    motion::division::{Division, Feel},
};
use rizz_engine::forge_node::{ForgeNode, LiveEvent, LiveGate, Patch};
use std::{env, error::Error, fs, path::PathBuf};

const RATE: u32 = 48_000;
const BLOCK: usize = 257;
const TAIL: usize = RATE as usize / 2;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

// On and off in sixteenths, MIDI key, velocity. The held D exposes a full
// filter cycle; the offbeat A and F should each restart it on the bright side.
const RIFF: [(usize, usize, u8, f32); 4] = [
    (0, 6, 38, 0.82),
    (7, 9, 45, 0.66),
    (10, 13, 41, 0.75),
    (14, 15, 36, 0.61),
];

fn render(base: PathBuf, tempos: [u32; 3]) -> Result<()> {
    let mut patch = Patch::wobble();
    patch.global[0] = false;
    let lfo = &mut patch.lfos[0];
    lfo.shape = Shape::Square;
    lfo.rate = Rate::Sync(Division::new(4, Feel::Straight).ok_or("invalid division")?);
    lfo.origin = Origin::Note;
    let map = ConstantTempoMap::new(TempoBpm::new(120.)?, RATE)?;
    let mut node = ForgeNode::prepare(map, patch, &[]).map_err(|e| format!("Forge: {e:?}"))?;
    let mut wav = WavWriter::create(
        base.with_extension("wav"),
        WavSpec {
            channels: 2,
            sample_rate: RATE,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        },
    )?;
    let mut schedule = String::from("frame,ppq,bpm,block_frame,offset,event,lane,key,velocity\n");
    let mut start = 0;
    let mut events = Vec::with_capacity(2 * RIFF.len());
    // Start a fresh block at each bar line, including the event-free tail.
    for (bar, bpm) in tempos.into_iter().chain([tempos[2]]).enumerate() {
        // Both tempos have integral frames per sixteenth. Accumulate actual
        // bar lengths: the return to 120 is frame 288000 at PPQ 8, not 192000.
        let beat = (RATE * 60 / bpm) as usize;
        let ppq = bar * 4;
        let (kind, length, notes) = if bar == tempos.len() {
            ("tail", TAIL, &[][..])
        } else {
            ("bar", 4 * beat, &RIFF[..])
        };
        schedule.push_str(&format!("{start},{ppq},{bpm},{start},0,{kind},,,\n"));
        for local in (0..length).step_by(BLOCK) {
            let n = BLOCK.min(length - local);
            let frame = start + local;
            let music = ppq as f64 + local as f64 / beat as f64;
            node.set_live_transport(f64::from(bpm), frame as i64, music);
            events.clear();
            for &(on, off, key, velocity) in notes {
                for (step, gate, kind, vel) in [
                    (
                        on,
                        LiveGate::NoteOn {
                            lane: 0,
                            key,
                            velocity,
                        },
                        "on",
                        velocity,
                    ),
                    (off, LiveGate::NoteOff { lane: 0 }, "off", 0.),
                ] {
                    let at = step * beat / 4;
                    if (local..local + n).contains(&at) {
                        let offset = at - local;
                        events.push(LiveEvent {
                            sample: offset as u32,
                            gate,
                        });
                        let position = ppq as f64 + step as f64 / 4.;
                        schedule.push_str(&format!(
                            "{},{position},{bpm},{frame},{offset},{kind},0,{key},{vel}\n",
                            start + at
                        ));
                    }
                }
            }
            let positions: [i64; BLOCK] = std::array::from_fn(|i| (frame + i) as i64);
            let (mut left, mut right) = ([0.; BLOCK], [0.; BLOCK]);
            node.render_live(
                &positions[..n],
                &events,
                &mut left[..n],
                &mut right[..n],
                &mut (),
            );
            for i in 0..n {
                wav.write_sample(left[i])?;
                wav.write_sample(right[i])?;
            }
        }
        start += length;
    }
    wav.finalize()?;
    fs::write(base.with_extension("csv"), schedule)?;
    Ok(())
}

fn main() -> Result<()> {
    let dir = PathBuf::from(
        env::args_os()
            .nth(1)
            .ok_or("usage: forge_clock_listen OUTPUT_DIR")?,
    );
    fs::create_dir_all(&dir)?;
    render(dir.join("clock_120_60_120"), [120, 60, 120])?;
    render(dir.join("clock_120"), [120; 3])
}
