//! forge_listen OUTPUT_DIR — original scores, unmodified factory patches, raw stereo WAV.
use hound::{SampleFormat, WavSpec, WavWriter};
use rizz_core::{ConstantTempoMap, PPQ, TempoBpm, Ticks, TimeMap};
use rizz_dsp::forge::presets;
use rizz_engine::{forge_node::ForgeNode, forge_patch::RecipeBanks, forge_score::CompiledNote};
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path};

const RATE: u32 = 48_000;
const STEP: i64 = PPQ / 4;
type Result<T> = std::result::Result<T, Box<dyn Error>>;
// Start and gate in sixteenths, MIDI key and velocity.
type Line = Vec<(i64, i64, u8, u8)>;
struct Part(&'static str, &'static str, f32, Line);

struct Demo {
    name: &'static str,
    bpm: u16,
    bars: i64,
    tail_ms: i64,
    parts: Vec<Part>,
}

fn solos() -> Vec<Demo> {
    let mut sub = Line::new();
    let mut growl = Line::new();
    let mut pluck = Line::new();
    let mut sequence = Line::new();
    let mut hits = Line::new();
    for (i, root) in [29, 32, 34, 27, 36, 29].into_iter().enumerate() {
        let t = i as i64 * 16;
        sub.push((t, if i == 5 { 15 } else { 9 }, root, 104));
        if i < 5 {
            sub.extend([(t + 10, 2, root + 12, 79), (t + 13, 2, root + 7, 91)]);
        }
        let even = i.is_multiple_of(2);
        if even {
            growl.extend([(t, 11, root, 114), (t + 12, 3, root + 12, 92)]);
        } else {
            growl.extend([
                (t, 3, root, 103),
                (t + 5, 2, root + 7, 87),
                (t + 8, 7, root, 120),
            ]);
        }
        let third = if matches!(root, 29 | 34) { 3 } else { 4 };
        let tones = [root + 24, root + 24 + third, root + 31, root + 36];
        for (at, degree, v) in [
            (0, 0, 99),
            (3, 2, 76),
            (6, 3, 108),
            (9, 1, 83),
            (11, 2, 65),
            (14, 0, 89),
        ] {
            pluck.push((t + at, 1, tones[degree], v));
        }
        for (at, degree) in [0_usize, 2, 1, 3, 2, 0, 1, 2].into_iter().enumerate() {
            let d = if even { degree } else { 3 - degree };
            sequence.push((
                t + 2 * at as i64,
                2,
                tones[d],
                if at.is_multiple_of(3) { 106 } else { 78 },
            ));
        }
        for (at, key, v) in [
            (0, 29, 118),
            (3, 55, 54),
            (6, 36, 89),
            (8, 48, 107),
            (11, 55, 62),
            (14, 29, 94),
        ] {
            hits.push((t + at, 1, key, v));
        }
        if !even {
            hits.extend([
                (t + 12, 1, 43, 72),
                (t + 13, 1, 48, 84),
                (t + 15, 1, 60, 66),
            ]);
        }
    }
    let lead = vec![
        (0, 7, 65, 97),
        (6, 3, 68, 79),
        (8, 6, 72, 108),
        (15, 2, 70, 85),
        (16, 8, 68, 91),
        (26, 3, 63, 80),
        (28, 3, 65, 102),
        (32, 5, 72, 107),
        (36, 4, 75, 84),
        (41, 8, 77, 115),
        (48, 4, 75, 83),
        (54, 2, 72, 89),
        (56, 6, 70, 95),
        (64, 3, 68, 78),
        (66, 5, 72, 105),
        (72, 4, 67, 87),
        (77, 4, 64, 77),
        (80, 13, 65, 106),
    ];
    let mut pad = Line::new();
    for (t, chord) in [
        (0, [41, 48, 56, 63]),
        (32, [37, 48, 56, 65]),
        (64, [39, 46, 55, 65]),
    ] {
        for (delay, key) in chord.into_iter().enumerate() {
            pad.push((t + delay as i64, 28, key, 74));
        }
    }
    let mut keys = Line::new();
    for (i, chord) in [
        [50, 57, 60, 65],
        [43, 55, 59, 64],
        [48, 55, 59, 64],
        [45, 55, 60, 64],
        [43, 53, 59, 62],
        [48, 55, 59, 64],
    ]
    .into_iter()
    .enumerate()
    {
        let t = i as i64 * 16;
        for key in chord {
            keys.extend([
                (t, 7, key, 84),
                (t + 10, if i == 5 { 5 } else { 3 }, key, 66),
            ]);
        }
    }
    let air = vec![
        (0, 42, 38, 93),
        (9, 29, 57, 72),
        (24, 38, 64, 68),
        (36, 33, 45, 88),
        (50, 32, 60, 79),
        (66, 27, 38, 101),
        (71, 22, 57, 64),
    ];
    let solo = |name, bpm, tail_ms, preset, intent, notes| Demo {
        name,
        bpm,
        bars: 6,
        tail_ms,
        parts: vec![Part(preset, intent, 1., notes)],
    };
    vec![
        solo(
            "01_clean_sub_bass",
            100,
            500,
            "Floor Pillow",
            "Sine roots with octave and fifth pickups; hold the final F to expose sustain.",
            sub,
        ),
        solo(
            "02_aggressive_moving_bass",
            140,
            500,
            "Curb Teeth",
            "Alternate long growls and chopped answers against the eighth-note table and cutoff sweep.",
            growl,
        ),
        solo(
            "03_expressive_lead",
            108,
            500,
            "Slalom",
            "F minor call and response; overlap selected pitches for legato glide, leave breaths to retrigger.",
            lead,
        ),
        solo(
            "04_wide_evolving_pad",
            96,
            2200,
            "Dusk Loom",
            "Stagger four voices over Fm7, Dbmaj7 and Ebadd9 to expose unison spread and release overlap.",
            pad,
        ),
        solo(
            "05_short_pluck",
            118,
            500,
            "Chalk Tip",
            "One-sixteenth gates in a displaced broken-chord figure, with space after each attack.",
            pluck,
        ),
        solo(
            "06_polyphonic_keys",
            96,
            500,
            "Bird Wire",
            "Four-note voicings through Dm7, G6, Cmaj7, Am7, G7 and Cmaj7; quieter offbeat replies.",
            keys,
        ),
        solo(
            "07_rhythmic_sequence",
            128,
            500,
            "Step Ladder",
            "Reverse the pitch contour every bar over the patch's four-step level and cutoff pattern.",
            sequence,
        ),
        solo(
            "08_atmospheric_texture",
            100,
            3600,
            "Cloud Map",
            "Interleave sustained D and A drones with upper E and C entries; let the noise bands decay.",
            air,
        ),
        solo(
            "09_percussive_sound",
            124,
            500,
            "Dust Kick",
            "Low downbeats and high ghost notes; add a pitched sixteenth fill every second bar.",
            hits,
        ),
    ]
}

fn composition() -> Demo {
    let mut bass = Line::new();
    let mut bed = Line::new();
    let mut pulse = Line::new();
    let mut drums = Line::new();
    let changes = [
        (29, [56, 63, 67]),
        (37, [56, 60, 65]),
        (32, [55, 60, 63]),
        (39, [55, 60, 70]),
        (34, [56, 61, 65]),
        (37, [56, 60, 65]),
        (36, [55, 58, 64]),
        (29, [56, 60, 67]),
    ];
    for (i, (root, chord)) in changes.into_iter().enumerate() {
        let t = i as i64 * 16;
        for key in chord {
            bed.push((t, 15, key, 70));
        }
        if i < 7 {
            for (at, d) in [(0, 0), (3, 1), (7, 2), (10, 1), (14, 2)] {
                pulse.push((t + at, 1, chord[d] + 12, 87));
            }
        }
        if i >= 2 {
            bass.push((t, if i == 7 { 14 } else { 10 }, root, 103));
        }
        if (2..7).contains(&i) {
            bass.push((t + 12, 3, root + 7, 83));
            drums.extend([
                (t, 1, 29, 115),
                (t + 6, 1, 41, 73),
                (t + 8, 1, 53, 105),
                (t + 11, 1, 48, 66),
            ]);
        }
    }
    let theme = vec![
        (60, 3, 72, 77),
        (64, 7, 73, 103),
        (70, 3, 77, 96),
        (74, 5, 75, 88),
        (80, 7, 72, 99),
        (88, 4, 68, 82),
        (93, 4, 67, 87),
        (96, 6, 70, 101),
        (104, 3, 67, 80),
        (108, 5, 64, 84),
        (112, 13, 65, 108),
    ];
    Demo {
        name: "10_composition",
        bpm: 116,
        bars: 8,
        tail_ms: 2000,
        parts: vec![
            Part(
                "Dusk Loom",
                "Tidal Steps: eight-bar F minor arc; upper chord tones sustain through the final cadence.",
                0.4,
                bed,
            ),
            Part(
                "Chalk Tip",
                "Displaced high ostinato opens the piece and drops out for the resolution.",
                0.45,
                pulse,
            ),
            Part(
                "Floor Pillow",
                "Enter in bar three, answer roots with fifths and land on F.",
                0.6,
                bass,
            ),
            Part(
                "Dust Kick",
                "Half-time accents in bars three through seven.",
                0.65,
                drums,
            ),
            Part(
                "Slalom",
                "Pickup into bar five; descending legato answer over C7 to F minor.",
                0.55,
                theme,
            ),
        ],
    }
}

fn render(dir: &Path, banks: &mut RecipeBanks, demo: Demo) -> Result<Value> {
    let map = ConstantTempoMap::new(TempoBpm::new(f64::from(demo.bpm))?, RATE)?;
    let frame = |step| map.ticks_to_samples(Ticks(step * STEP)).get();
    let end = frame(demo.bars * 16);
    let frames = end + demo.tail_ms * i64::from(RATE) / 1000;
    let mut mix = vec![[0_f32; 2]; frames as usize];
    let mut parts = Vec::new();
    for Part(id, intent, gain, mut line) in demo.parts {
        let preset = presets::find(id).ok_or_else(|| format!("unknown preset: {id}"))?;
        let raw = preset.patch_json();
        let patch = banks.bind(&raw)?;
        let mut free_at = [0; 32];
        let mut notes = Vec::new();
        let mut events = Vec::new();
        line.sort_by_key(|event| event.0);
        for (at, gate, key, velocity) in line {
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
            events.push(
                json!({"start_frame":start, "off_frame":off, "start_tick":at*STEP,
                "gate_ticks":gate*STEP, "lane":lane, "key":key, "velocity":velocity}),
            );
        }
        let mut node =
            ForgeNode::prepare(map, patch, &notes).map_err(|e| format!("{id}: {e:?}"))?;
        let mut left = [0.; 480];
        let mut right = [0.; 480];
        for (block, dst) in mix.chunks_mut(480).enumerate() {
            let positions: [i64; 480] = std::array::from_fn(|i| (block * 480 + i) as i64);
            let n = dst.len();
            node.render(&positions[..n], &mut left[..n], &mut right[..n]);
            for (i, sample) in dst.iter_mut().enumerate() {
                sample[0] += gain * left[i];
                sample[1] += gain * right[i];
            }
        }
        if node.invalid_samples() != 0 {
            return Err(format!("{id}: invalid sample during render").into());
        }
        parts.push(
            json!({"preset":id, "bank":preset.bank, "intent":intent, "gain_linear":gain,
            "patch":serde_json::from_str::<Value>(&raw)?, "notes":events}),
        );
    }
    let file = format!("{}.wav", demo.name);
    let spec = WavSpec {
        channels: 2,
        sample_rate: RATE,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut wav = WavWriter::create(dir.join(&file), spec)?;
    for sample in mix.into_iter().flatten() {
        wav.write_sample(sample)?;
    }
    wav.finalize()?;
    Ok(
        json!({"file":file, "bpm":demo.bpm, "bars":demo.bars, "frames":frames,
        "tail_frames":frames-end, "parts":parts}),
    )
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let (Some(output), None) = (args.next(), args.next()) else {
        return Err("usage: forge_listen OUTPUT_DIR".into());
    };
    let dir = Path::new(&output);
    fs::create_dir(dir)?;
    let mut banks = RecipeBanks::default();
    let mut demos = Vec::new();
    for demo in solos().into_iter().chain([composition()]) {
        demos.push(render(dir, &mut banks, demo)?);
    }
    let manifest = json!({"sample_rate_hz":RATE, "block_frames":480, "format":"stereo float32 WAV", "ppq":PPQ,
        "meter":"4/4", "timing":"Zero-based stereo frames; [start_frame, off_frame) excludes release.",
        "signal":"Factory ForgeNode outputs summed at listed gains; no post-processing.", "demos":demos});
    fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    Ok(())
}
