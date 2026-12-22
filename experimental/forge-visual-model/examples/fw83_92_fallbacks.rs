use rizz_core::ConstantTempoMap;
use rizz_engine::forge_node::{CompiledNote, ForgeNode, Patch};
use rizz_engine::forge_patch::RecipeBanks;
use serde_json::json;

const RATE: u32 = 48_000;

fn fnv(samples: &[f32]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for sample in samples {
        for byte in sample.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}

fn metrics(left: &[f32], right: &[f32]) -> serde_json::Value {
    let peak = left
        .iter()
        .chain(right)
        .fold(0.0f64, |a, b| a.max(f64::from(b.abs())));
    let energy = left
        .iter()
        .chain(right)
        .map(|x| f64::from(x * x))
        .sum::<f64>();
    json!({
        "peak":peak,
        "rms":(energy/(left.len()+right.len()) as f64).sqrt(),
        "finite":left.iter().chain(right).all(|x|x.is_finite()),
        "withinUnity":peak<=1.0,
    })
}

fn render(
    patch: Patch,
    notes: &[CompiledNote],
    frames: usize,
) -> Result<(Vec<f32>, Vec<f32>), String> {
    let map = ConstantTempoMap::new(
        rizz_core::TempoBpm::new(120.0).map_err(|e| e.to_string())?,
        RATE,
    )
    .map_err(|e| e.to_string())?;
    let mut node = ForgeNode::prepare(map, patch, notes).map_err(|e| format!("prepare: {e:?}"))?;
    let positions: Vec<i64> = (0..frames as i64).collect();
    let mut left = vec![0.0f32; frames];
    let mut right = vec![0.0f32; frames];
    node.render(&positions, &mut left, &mut right);
    Ok((left, right))
}

fn load_patch(path: &str) -> Result<Patch, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    RecipeBanks::default()
        .bind(&raw)
        .map_err(|e| format!("bind {path}: {e}"))
}

fn main() -> Result<(), String> {
    let arrangement_text =
        std::fs::read_to_string("expressive-patches/northbound-circuit.midi.json")
            .map_err(|e| e.to_string())?;
    let arrangement: serde_json::Value =
        serde_json::from_str(&arrangement_text).map_err(|e| e.to_string())?;
    let patch_files = [
        "expressive-patches/velvet-anchor-bass.patch.json",
        "expressive-patches/glass-velocity-keys.patch.json",
        "expressive-patches/slow-horizon-pad.patch.json",
    ];
    let frames = 384_000usize;
    let mut mix_left = vec![0.0f32; frames];
    let mut mix_right = vec![0.0f32; frames];
    let gains = [0.90f32, 0.80, 0.72];
    let mut part_rows = Vec::new();
    for (index, part) in arrangement["tracks"]
        .as_array()
        .ok_or("missing tracks")?
        .iter()
        .enumerate()
    {
        let mut notes = Vec::new();
        for (note_index, note) in part["pattern"]["midi"]["notes"]
            .as_array()
            .ok_or("missing notes")?
            .iter()
            .enumerate()
        {
            let start_tick = note["start"].as_i64().ok_or("missing start")?;
            let duration_tick = note["duration"].as_i64().ok_or("missing duration")?;
            let start = start_tick * 25;
            let off = (start_tick + duration_tick) * 25;
            notes.push(CompiledNote {
                start,
                off,
                note_tick: start_tick,
                lane: (note_index % 8) as u8,
                key: note["key"].as_u64().ok_or("missing key")? as u8,
                velocity: note["velocity"].as_u64().ok_or("missing velocity")? as u8,
            });
        }
        let patch = load_patch(patch_files[index])?;
        let (left, right) = render(patch, &notes, frames)?;
        part_rows.push(json!({
            "part":part["part"],
            "noteCount":notes.len(),
            "metrics":metrics(&left,&right),
        }));
        for i in 0..frames {
            mix_left[i] += left[i] * gains[index];
            mix_right[i] += right[i] * gains[index];
        }
    }
    let stereo_interleaved: Vec<f32> = mix_left
        .iter()
        .zip(&mix_right)
        .flat_map(|(l, r)| [*l, *r])
        .collect();
    let mut mono_interleaved = Vec::with_capacity(stereo_interleaved.len());
    for i in 0..frames {
        let mono = (mix_left[i] + mix_right[i]) * 0.5;
        mono_interleaved.extend([mono, mono]);
    }
    let mono_peak = mono_interleaved
        .iter()
        .fold(0.0f64, |a, b| a.max(f64::from(b.abs())));
    let mono_energy = mono_interleaved
        .iter()
        .map(|x| f64::from(x * x))
        .sum::<f64>();

    let pad = load_patch("expressive-patches/slow-horizon-pad.patch.json")?;
    let interrupted = [CompiledNote {
        start: 0,
        off: 24_000,
        note_tick: 0,
        lane: 0,
        key: 57,
        velocity: 104,
    }];
    let tail_frames = 20 * RATE as usize;
    let (tail_left, tail_right) = render(pad, &interrupted, tail_frames)?;
    let windows = (0..20)
        .map(|second| {
            let start = second * RATE as usize;
            let end = start + RATE as usize;
            let peak = tail_left[start..end]
                .iter()
                .chain(&tail_right[start..end])
                .fold(0.0f64, |a, b| a.max(f64::from(b.abs())));
            let energy = tail_left[start..end]
                .iter()
                .chain(&tail_right[start..end])
                .map(|x| f64::from(x * x))
                .sum::<f64>();
            json!({"second":second,"peak":peak,"rms":(energy/(RATE*2) as f64).sqrt()})
        })
        .collect::<Vec<_>>();
    let last = windows.last().cloned().unwrap_or_else(|| json!({}));
    let tail_interleaved: Vec<f32> = tail_left
        .iter()
        .zip(&tail_right)
        .flat_map(|(l, r)| [*l, *r])
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw83-92-fallbacks",
            "schema":1,
            "monoFold":{
                "arrangement":"Northbound Circuit editable input",
                "partRows":part_rows,
                "stereoMetrics":metrics(&mix_left,&mix_right),
                "stereoFnv1a64":fnv(&stereo_interleaved),
                "foldRule":"mono=(left+right)*0.5 duplicated to both channels",
                "monoPeak":mono_peak,
                "monoRms":(mono_energy/mono_interleaved.len() as f64).sqrt(),
                "monoFinite":mono_interleaved.iter().all(|x|x.is_finite()),
                "monoWithinUnity":mono_peak<=1.0,
                "monoFnv1a64":fnv(&mono_interleaved),
            },
            "quietInterruptedNoteOff":{
                "patch":"Slow Horizon Pad",
                "gesture":"key57 velocity104 starts at frame0; note-off interrupts the held sound at frame24000 (0.5s), then release is observed for 20s",
                "windows":windows,
                "finalSecond":last,
                "quietFinalSecond":last["peak"].as_f64().unwrap_or(1.0)<0.001,
                "tailFnv1a64":fnv(&tail_interleaved),
            },
            "boundaries":[
                "fallback numeric render evidence only; no audio asset or listening claim",
                "mono fold is an output-downmix check, not a claim that patches were rewritten to mono mode",
                "interrupted note-off uses the existing CompiledNote offline path; no host panic/all-notes-off lifecycle claim"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
