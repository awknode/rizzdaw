//! forge_colors NEW_OUTPUT_DIR — standalone Forge v1 patches and performed examples.
use hound::{SampleFormat, WavSpec, WavWriter};
use rizz_core::{ConstantTempoMap, PPQ, TempoBpm, Ticks, TimeMap};
use rizz_engine::{
    forge_node::{ForgeNode, Hooks},
    forge_patch::RecipeBanks,
    forge_score::CompiledNote,
};
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path};

#[path = "forge_colors/bank.rs"]
mod bank;

const RATE: u32 = 48_000;
const STEP: i64 = PPQ / 4;
const BLOCK: usize = 480;
type Result<T> = std::result::Result<T, Box<dyn Error>>;
// Start, gate (sixteenths), MIDI key, velocity, as in forge_listen.
type Line = Vec<(i64, i64, u8, u8)>;
type Point = (i64, [f32; 3]);

struct Color {
    name: &'static str,
    role: &'static str,
    intent: &'static str,
    play: &'static str,
    bpm: u16,
    bars: i64,
    tail_ms: i64,
    line: Line,
    gestures: &'static [Point],
    patch: Value,
}

// Absolute frame knots, advanced once per sample in contiguous render_with calls.
struct Performance<'a> {
    frame: i64,
    points: &'a [Point],
}

impl Hooks for Performance<'_> {
    fn performance(&mut self) -> [f32; 3] {
        let t = self.frame;
        self.frame += 1;
        while self.points.len() > 1 && self.points[1].0 <= t {
            self.points = &self.points[1..];
        }
        match self.points {
            [(a, from), (b, to), ..] if t >= *a => {
                let x = (t - a) as f32 / (b - a) as f32;
                std::array::from_fn(|i| from[i] + (to[i] - from[i]) * x)
            }
            [(_, value), ..] => *value,
            [] => [0.; 3],
        }
    }
}

fn write_audio(path: &Path, mut node: ForgeNode, frames: i64, points: &[Point]) -> Result<()> {
    let spec = WavSpec {
        channels: 2,
        sample_rate: RATE,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut wav = WavWriter::create(path, spec)?;
    let mut controls = Performance { frame: 0, points };
    let mut left = [0.; BLOCK];
    let mut right = [0.; BLOCK];
    for start in (0..frames).step_by(BLOCK) {
        let positions: [i64; BLOCK] = std::array::from_fn(|i| start + i as i64);
        let n = BLOCK.min((frames - start) as usize);
        node.render_with(
            &positions[..n],
            &mut left[..n],
            &mut right[..n],
            &mut controls,
        );
        for (&l, &r) in left[..n].iter().zip(&right[..n]) {
            wav.write_sample(l)?;
            wav.write_sample(r)?;
        }
    }
    wav.finalize()?;
    Ok(())
}

fn render(dir: &Path, banks: &mut RecipeBanks, number: usize, mut color: Color) -> Result<Value> {
    let stem = format!(
        "{number:02}_{}",
        color.name.to_ascii_lowercase().replace(' ', "_")
    );
    let patch_file = format!("{stem}.patch.json");
    let wav_file = format!("{stem}.wav");
    let raw = serde_json::to_string_pretty(&color.patch)?;
    let patch = banks.bind(&raw).map_err(|e| format!("{stem}: {e}"))?;
    let map = ConstantTempoMap::new(TempoBpm::new(f64::from(color.bpm))?, RATE)?;
    let frame = |step: i64| map.ticks_to_samples(Ticks(step * STEP)).get();
    let end = frame(color.bars * 16);
    let frames = end + color.tail_ms * i64::from(RATE) / 1000;
    let points: Vec<_> = color
        .gestures
        .iter()
        .map(|&(step, values)| (frame(step), values))
        .collect();

    // Overlaps need separate gate lanes even in legato mode.
    let mut free_at = [0; 32];
    let mut notes = Vec::new();
    let mut events = Vec::new();
    color.line.sort_by_key(|event| event.0);
    for (at, gate, key, velocity) in color.line {
        let start = frame(at);
        let off = frame(at + gate);
        let lane = free_at
            .iter()
            .position(|&t| t <= start)
            .ok_or("no free lane")?;
        free_at[lane] = off;
        notes.push(CompiledNote {
            start,
            off,
            note_tick: at * STEP,
            lane: lane as u8,
            key,
            velocity,
        });
        events.push(json!({"start_tick":at * STEP, "gate_ticks":gate * STEP,
            "start_frame":start, "off_frame":off, "key":key, "velocity":velocity, "lane":lane}));
    }
    let node = ForgeNode::prepare(map, patch, &notes).map_err(|e| format!("{stem}: {e:?}"))?;
    fs::write(dir.join(&patch_file), raw)?;
    write_audio(&dir.join(&wav_file), node, frames, &points)?;
    Ok(json!({
        "name":color.name, "role":color.role, "intent":color.intent, "play":color.play,
        "file":wav_file, "patch_file":patch_file, "routes":color.patch["route"],
        "bpm":color.bpm, "bars":color.bars, "frames":frames, "tail_frames":frames-end,
        "notes":events, "performance":points
    }))
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let (Some(output), None) = (args.next(), args.next()) else {
        return Err("usage: forge_colors NEW_OUTPUT_DIR".into());
    };
    let dir = Path::new(&output);
    fs::create_dir(dir)?;
    let mut banks = RecipeBanks::default();
    let mut demos = Vec::new();
    for (i, color) in bank::colors().into_iter().enumerate() {
        demos.push(render(dir, &mut banks, i + 1, color)?);
    }
    let manifest = json!({
        "sample_rate_hz":RATE, "format":"stereo float32 WAV, raw ForgeNode output", "ppq":PPQ, "meter":"4/4",
        "timing":"Zero-based stereo frames. Note gates are [start_frame, off_frame); release follows.",
        "performance_format":"[frame, [wheel, bend, pressure]]; linear between knots, hold endpoints, empty means zeros. Wheel/pressure 0..1, bend -1..1 = +/-2 semitones. Host gestures are separate from patch data.",
        "patch_format":"Forge v1; standalone set and route. A via source multiplies the signed route depth.",
        "demos":demos
    });
    fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    Ok(())
}
