use rizz_manifold_instrument::{
    InstrumentEvent, PrepareConfig, PreparedInstrument, TimedEvent, apply_factory_preset,
};
use std::time::Instant;

const TYPING_VELOCITY: f32 = 96.0 / 127.0;
const BLOCK_FRAMES: usize = 512;

fn chord(count: usize) -> &'static [u8] {
    match count {
        1 => &[60],
        4 => &[60, 64, 67, 71],
        8 => &[60, 62, 64, 65, 67, 69, 71, 72],
        _ => panic!("supported chord counts are 1, 4 and 8"),
    }
}

struct Rendered {
    left: Vec<f32>,
    right: Vec<f32>,
    active_at_end: usize,
    elapsed_ms: f64,
}

fn render(
    preset: &str,
    notes: usize,
    hold_seconds: f32,
    release_seconds: f32,
    sample_rate: f32,
) -> Rendered {
    let pitches = chord(notes);
    let hold_frames = (sample_rate * hold_seconds).round() as usize;
    let total_frames = (sample_rate * (hold_seconds + release_seconds)).round() as usize;
    let release_offset = (hold_frames % BLOCK_FRAMES) as u32;
    let note_offs = pitches
        .iter()
        .enumerate()
        .map(|(index, _)| {
            TimedEvent::new(
                release_offset,
                InstrumentEvent::NoteOff {
                    occurrence_id: index as u64 + 1,
                },
            )
        })
        .collect::<Vec<_>>();
    let note_ons = pitches
        .iter()
        .enumerate()
        .map(|(index, pitch)| {
            TimedEvent::new(
                0,
                InstrumentEvent::BowNoteOn {
                    occurrence_id: index as u64 + 1,
                    pitch_midi: f32::from(*pitch),
                    velocity: TYPING_VELOCITY,
                },
            )
        })
        .collect::<Vec<_>>();

    let mut instrument = PreparedInstrument::prepare(
        PrepareConfig::new(sample_rate, BLOCK_FRAMES).with_max_voices(8),
    )
    .expect("valid headroom probe prepare");
    apply_factory_preset(&mut instrument, preset).expect("known preset");

    let mut left = vec![0.0f32; total_frames];
    let mut right = vec![0.0f32; total_frames];
    let mut block_left = vec![0.0f32; BLOCK_FRAMES];
    let mut block_right = vec![0.0f32; BLOCK_FRAMES];
    let mut active_at_end = 0usize;
    let started = Instant::now();
    for block_start in (0..total_frames).step_by(BLOCK_FRAMES) {
        let frames = (total_frames - block_start).min(BLOCK_FRAMES);
        let release_in_block = hold_frames >= block_start && hold_frames < block_start + frames;
        let events = if block_start == 0 {
            &note_ons[..]
        } else if release_in_block {
            &note_offs[..]
        } else {
            &[][..]
        };
        let report = instrument
            .process_planar(
                events,
                [&mut block_left[..frames], &mut block_right[..frames]],
            )
            .expect("valid headroom probe events");
        left[block_start..block_start + frames].copy_from_slice(&block_left[..frames]);
        right[block_start..block_start + frames].copy_from_slice(&block_right[..frames]);
        active_at_end = report.voices_active_at_end;
    }
    Rendered {
        left,
        right,
        active_at_end,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0f32, |peak, value| peak.max(value.abs()))
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|value| value * value).sum::<f32>() / samples.len() as f32).sqrt()
}

fn clip_count(samples: &[f32]) -> usize {
    samples.iter().filter(|value| value.abs() > 1.0).count()
}

fn hash_channels(left: &[f32], right: &[f32]) -> String {
    let mut hash = blake3::Hasher::new();
    for channel in [left, right] {
        for &sample in channel {
            hash.update(&sample.to_le_bytes());
        }
    }
    hash.finalize().to_hex().to_string()
}

fn main() {
    let preset = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "Glass Bow".into());
    let notes = std::env::args()
        .nth(2)
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(4);
    let hold_seconds = std::env::args()
        .nth(3)
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(2.0)
        .clamp(0.1, 10.0);
    let sample_rate = std::env::args()
        .nth(4)
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(48_000.0)
        .clamp(8_000.0, 384_000.0);
    let release_seconds = 0.5f32;
    let first = render(&preset, notes, hold_seconds, release_seconds, sample_rate);
    let second = render(&preset, notes, hold_seconds, release_seconds, sample_rate);
    let deterministic = first.left == second.left && first.right == second.right;
    let hold_frames = (sample_rate * hold_seconds).round() as usize;
    let release_samples = (sample_rate * 0.08).round() as usize;
    let silent_start = (hold_frames + release_samples).min(first.left.len());
    let clip_pairs = first
        .left
        .iter()
        .zip(&first.right)
        .take(hold_frames)
        .filter(|(left, right)| left.abs() > 1.0 || right.abs() > 1.0)
        .count();
    let residual_peak_after_80ms =
        peak(&first.left[silent_start..]).max(peak(&first.right[silent_start..]));
    let mut first_silent_frame = first.left.len();
    while first_silent_frame > silent_start
        && first.left[first_silent_frame - 1] == 0.0
        && first.right[first_silent_frame - 1] == 0.0
    {
        first_silent_frame -= 1;
    }
    let silence_after_noteoff_samples = first_silent_frame.saturating_sub(hold_frames);
    let final256_peak = peak(&first.left[first.left.len().saturating_sub(256)..])
        .max(peak(&first.right[first.right.len().saturating_sub(256)..]));
    println!(
        "{{\"harness\":\"bow_headroom_probe\",\"preset\":\"{preset}\",\"notes\":{notes},\"typing_velocity\":{TYPING_VELOCITY:.9},\"sample_rate\":{sample_rate},\"block_frames\":{BLOCK_FRAMES},\"hold_seconds\":{hold_seconds},\"release_seconds\":{release_seconds},\"rendered_frames\":{},\"sustain_peak_left\":{:.6},\"sustain_peak_right\":{:.6},\"sustain_rms_left\":{:.6},\"sustain_rms_right\":{:.6},\"clip_samples_left\":{},\"clip_samples_right\":{},\"clip_sample_pairs\":{},\"residual_peak_after_80ms\":{residual_peak_after_80ms:.9},\"silence_after_noteoff_samples\":{silence_after_noteoff_samples},\"final256_peak\":{final256_peak:.9},\"voices_active_at_end\":{},\"deterministic_repeat\":{deterministic},\"elapsed_ms_first\":{:.3},\"elapsed_ms_second\":{:.3},\"blake3_channel_major_f32le\":\"{}\"}}",
        first.left.len(),
        peak(&first.left[..hold_frames]),
        peak(&first.right[..hold_frames]),
        rms(&first.left[..hold_frames]),
        rms(&first.right[..hold_frames]),
        clip_count(&first.left[..hold_frames]),
        clip_count(&first.right[..hold_frames]),
        clip_pairs,
        first.active_at_end,
        first.elapsed_ms,
        second.elapsed_ms,
        hash_channels(&first.left, &first.right),
    );
}
