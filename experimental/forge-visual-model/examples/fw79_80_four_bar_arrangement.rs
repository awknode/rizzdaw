use rizz_core::{ConstantTempoMap, DeviceId, TempoBpm, TrackId};
use rizz_engine::forge_node::{CompiledNote, ForgeNode};
use rizz_engine::forge_patch::RecipeBanks;
use rizz_vm::forge::{Draft, Target};
use serde_json::json;

const RATE: u32 = 48_000;
const BPM: f64 = 120.0;
const BEAT: usize = RATE as usize / 2;
const FRAMES: usize = BEAT * 16;

fn target(n: u128) -> Target {
    Target {
        track: TrackId::from_u128(7900 + n),
        slot: DeviceId::from_u128(7950 + n),
        revision: 1,
    }
}

fn note(beat: f64, duration: f64, lane: u8, key: u8, velocity: u8) -> CompiledNote {
    let start = (beat * BEAT as f64).round() as i64;
    let off = ((beat + duration) * BEAT as f64).round() as i64;
    CompiledNote {
        start,
        off,
        note_tick: (beat * 960.0).round() as i64,
        lane,
        key,
        velocity,
    }
}

fn bass_notes() -> Vec<CompiledNote> {
    let mut notes = Vec::new();
    let riff = [
        (0.0, 0.45, 33, 96),
        (0.5, 0.20, 33, 74),
        (0.75, 0.20, 36, 88),
        (1.0, 0.45, 31, 92),
        (1.5, 0.45, 33, 82),
        (2.0, 0.70, 33, 98),
        (3.0, 0.45, 38, 86),
        (3.5, 0.45, 36, 78),
        (4.0, 0.45, 29, 96),
        (4.5, 0.20, 29, 72),
        (4.75, 0.20, 31, 84),
        (5.0, 0.45, 33, 92),
        (5.5, 0.45, 36, 84),
        (6.0, 0.70, 28, 99),
        (7.0, 0.45, 31, 88),
        (7.5, 0.45, 33, 80),
        (8.0, 0.45, 33, 95),
        (8.5, 0.20, 33, 73),
        (8.75, 0.20, 36, 86),
        (9.0, 0.45, 31, 91),
        (9.5, 0.45, 33, 83),
        (10.0, 0.70, 33, 98),
        (11.0, 0.45, 38, 88),
        (11.5, 0.45, 41, 78),
        (12.0, 0.45, 31, 98),
        (12.5, 0.20, 31, 74),
        (12.75, 0.20, 33, 86),
        (13.0, 0.45, 36, 94),
        (13.5, 0.45, 38, 84),
        (14.0, 0.70, 33, 100),
        (15.0, 0.90, 31, 82),
    ];
    for (beat, duration, key, velocity) in riff {
        notes.push(note(beat, duration, 0, key, velocity));
    }
    notes
}

fn keys_notes() -> Vec<CompiledNote> {
    let events = [
        (1.0, 0.32, 69, 92),
        (1.5, 0.32, 72, 76),
        (2.5, 0.32, 76, 104),
        (3.0, 0.60, 74, 84),
        (5.0, 0.32, 67, 90),
        (5.5, 0.32, 71, 76),
        (6.5, 0.32, 74, 103),
        (7.0, 0.60, 72, 83),
        (9.0, 0.32, 69, 91),
        (9.5, 0.32, 72, 78),
        (10.5, 0.32, 77, 105),
        (11.0, 0.60, 76, 85),
        (13.0, 0.32, 67, 94),
        (13.5, 0.32, 71, 79),
        (14.5, 0.32, 74, 106),
        (15.0, 0.75, 72, 86),
    ];
    events
        .into_iter()
        .enumerate()
        .map(|(i, (beat, duration, key, velocity))| {
            note(beat, duration, (i % 8) as u8, key, velocity)
        })
        .collect()
}

fn pad_notes() -> Vec<CompiledNote> {
    let chords: [(&[u8], f64); 4] = [
        (&[57, 60, 64, 67, 71], 0.0),
        (&[53, 57, 60, 64], 4.0),
        (&[55, 59, 62, 64, 67], 8.0),
        (&[55, 59, 62, 69], 12.0),
    ];
    let mut notes = Vec::new();
    for (keys, bar) in chords {
        for (index, key) in keys.iter().enumerate() {
            let velocity = [58, 63, 67, 61, 56][index % 5];
            notes.push(note(bar, 3.9, (10 + index) as u8, *key, velocity));
        }
    }
    notes
}

fn render(raw: &str, notes: &[CompiledNote]) -> Result<(Vec<f32>, Vec<f32>), String> {
    let mut banks = RecipeBanks::default();
    let patch = banks.bind(raw)?;
    let tempo = TempoBpm::new(BPM).map_err(|e| e.to_string())?;
    let map = ConstantTempoMap::new(tempo, RATE).map_err(|e| e.to_string())?;
    let mut node = ForgeNode::prepare(map, patch, notes).map_err(|e| format!("prepare: {e:?}"))?;
    let positions: Vec<i64> = (0..FRAMES as i64).collect();
    let mut left = vec![0.0f32; FRAMES];
    let mut right = vec![0.0f32; FRAMES];
    node.render(&positions, &mut left, &mut right);
    Ok((left, right))
}

fn peak(left: &[f32], right: &[f32]) -> f64 {
    left.iter()
        .chain(right)
        .fold(0.0f64, |a, b| a.max(f64::from(b.abs())))
}

fn rms(left: &[f32], right: &[f32]) -> f64 {
    let energy = left
        .iter()
        .chain(right)
        .map(|x| f64::from(x * x))
        .sum::<f64>();
    (energy / (left.len() + right.len()) as f64).sqrt()
}

fn fnv1a64(samples: &[f32]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for sample in samples {
        for byte in sample.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}

fn notes_json(notes: &[CompiledNote]) -> Vec<serde_json::Value> {
    notes
        .iter()
        .map(|n| {
            json!({
                "beat":n.start as f64/BEAT as f64,
                "durationBeats":(n.off-n.start) as f64/BEAT as f64,
                "lane":n.lane,
                "key":n.key,
                "velocity":n.velocity,
                "startSample":n.start,
                "offSample":n.off,
                "noteTick":n.note_tick,
            })
        })
        .collect()
}

fn variation_patch(
    raw: &str,
    n: u128,
    edits: &[(&str, f64)],
) -> Result<(String, Vec<serde_json::Value>), String> {
    let patch: serde_json::Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let mut draft = Draft::new(target(n), patch)?;
    let mut rows = Vec::new();
    for (key, physical) in edits {
        draft.set_plain(key, *physical)?;
        rows.push(json!({
            "key":key,
            "physical":physical,
            "wire":draft.patch()["set"][key],
        }));
    }
    Ok((
        serde_json::to_string(draft.patch()).map_err(|e| e.to_string())?,
        rows,
    ))
}

fn render_arrangement(
    bass_raw: &str,
    keys_raw: &str,
    pad_raw: &str,
    bass_notes: &[CompiledNote],
    keys_notes: &[CompiledNote],
    pad_notes: &[CompiledNote],
) -> Result<serde_json::Value, String> {
    let bass = render(bass_raw, bass_notes)?;
    let keys = render(keys_raw, keys_notes)?;
    let pad = render(pad_raw, pad_notes)?;
    let gains = [("bass", 0.90), ("keys", 0.80), ("pad", 0.72)];
    let mut mix_left = vec![0.0f32; FRAMES];
    let mut mix_right = vec![0.0f32; FRAMES];
    for ((left, right), (_, gain)) in [&bass, &keys, &pad].into_iter().zip(gains) {
        for i in 0..FRAMES {
            mix_left[i] += left[i] * gain as f32;
            mix_right[i] += right[i] * gain as f32;
        }
    }
    let interleaved: Vec<f32> = mix_left
        .iter()
        .zip(&mix_right)
        .flat_map(|(l, r)| [*l, *r])
        .collect();
    Ok(json!({
        "stems":{
            "bass":{"peak":peak(&bass.0,&bass.1),"rms":rms(&bass.0,&bass.1),"fnv1a64":fnv1a64(&bass.0.iter().zip(&bass.1).flat_map(|(l,r)|[*l,*r]).collect::<Vec<_>>())},
            "keys":{"peak":peak(&keys.0,&keys.1),"rms":rms(&keys.0,&keys.1),"fnv1a64":fnv1a64(&keys.0.iter().zip(&keys.1).flat_map(|(l,r)|[*l,*r]).collect::<Vec<_>>())},
            "pad":{"peak":peak(&pad.0,&pad.1),"rms":rms(&pad.0,&pad.1),"fnv1a64":fnv1a64(&pad.0.iter().zip(&pad.1).flat_map(|(l,r)|[*l,*r]).collect::<Vec<_>>())},
        },
        "mix":{
            "gains":gains,
            "peak":peak(&mix_left,&mix_right),
            "rms":rms(&mix_left,&mix_right),
            "allFinite":interleaved.iter().all(|x|x.is_finite()),
            "peakWithinUnity":peak(&mix_left,&mix_right)<=1.0,
            "fnv1a64":fnv1a64(&interleaved),
        }
    }))
}

fn main() -> Result<(), String> {
    let bass_file = "expressive-patches/velvet-anchor-bass.patch.json";
    let keys_file = "expressive-patches/glass-velocity-keys.patch.json";
    let pad_file = "expressive-patches/slow-horizon-pad.patch.json";
    let bass_raw = std::fs::read_to_string(bass_file).map_err(|e| e.to_string())?;
    let keys_raw = std::fs::read_to_string(keys_file).map_err(|e| e.to_string())?;
    let pad_raw = std::fs::read_to_string(pad_file).map_err(|e| e.to_string())?;
    let bass = bass_notes();
    let keys = keys_notes();
    let pad = pad_notes();
    let original = render_arrangement(&bass_raw, &keys_raw, &pad_raw, &bass, &keys, &pad)?;

    let darker_edits = [
        (
            "bass",
            vec![
                ("filter1.cutoff", 140.0),
                ("env1.release", 0.07),
                ("matrix.3.depth", 0.03),
            ],
        ),
        (
            "keys",
            vec![
                ("filter1.cutoff", 2200.0),
                ("osc2.level", 0.06),
                ("env1.release", 0.22),
            ],
        ),
        (
            "pad",
            vec![
                ("filter1.cutoff", 650.0),
                ("matrix.1.depth", 0.15),
                ("matrix.3.depth", 0.16),
            ],
        ),
    ];
    let brighter_edits = [
        (
            "bass",
            vec![
                ("filter1.cutoff", 260.0),
                ("env1.release", 0.12),
                ("glide.time", 0.025),
            ],
        ),
        (
            "keys",
            vec![
                ("filter1.cutoff", 3800.0),
                ("osc2.level", 0.20),
                ("matrix.2.depth", 0.65),
            ],
        ),
        (
            "pad",
            vec![
                ("filter1.cutoff", 1400.0),
                ("env1.attack", 1.1),
                ("matrix.1.depth", 0.36),
            ],
        ),
    ];
    let mut variations = Vec::new();
    for (name, edits, seed) in [
        ("Darker Close", darker_edits, 10u128),
        ("Brighter Open", brighter_edits, 20u128),
    ] {
        let mut raws = Vec::new();
        let mut edit_rows = Vec::new();
        for (part, part_edits) in edits {
            let (raw, base, n) = match part {
                "bass" => (&bass_raw, bass_file, seed + 1),
                "keys" => (&keys_raw, keys_file, seed + 2),
                _ => (&pad_raw, pad_file, seed + 3),
            };
            let (changed, rows) = variation_patch(raw, n, &part_edits)?;
            raws.push(changed);
            edit_rows.push(json!({"part":part,"sourceFile":base,"edits":rows}));
        }
        let rendered = render_arrangement(&raws[0], &raws[1], &raws[2], &bass, &keys, &pad)?;
        variations.push(json!({
            "name":name,
            "controlEdits":edit_rows,
            "rendered":rendered,
        }));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw79-80-four-bar-arrangement",
            "schema":1,
            "composition":{
                "title":"Northbound Circuit",
                "original":true,
                "tempoBpm":BPM,
                "meter":"4/4",
                "bars":4,
                "beats":16,
                "sampleRate":RATE,
                "frames":FRAMES,
                "intent":"minor-key four-bar loop: legato bass riff, syncopated velocity-sensitive key answers, slow changing pad chords",
                "parts":{
                    "bass":{"patch":"Velvet Anchor Bass","notes":notes_json(&bass)},
                    "keys":{"patch":"Glass Velocity Keys","notes":notes_json(&keys)},
                    "pad":{"patch":"Slow Horizon Pad","notes":notes_json(&pad)},
                }
            },
            "originalArrangementRender":original,
            "contrastingVariations":variations,
            "boundaries":[
                "numeric offline render evidence only; no audio asset or listening claim",
                "variations are derived in memory from supplied user patch data and do not modify factory or patch files",
                "control edits use canonical Draft::set_plain and report exact physical and stored wire values"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
