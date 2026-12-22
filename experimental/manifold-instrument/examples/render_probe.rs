use rizz_manifold_instrument::{InstrumentEvent, PrepareConfig, PreparedInstrument, TimedEvent};
use std::time::Instant;

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0f32, |peak, value| peak.max(value.abs()))
}

fn main() {
    let voices = std::env::args()
        .nth(1)
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(16)
        .clamp(1, 32);
    let seconds = std::env::args()
        .nth(2)
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(2.0)
        .clamp(0.1, 30.0);
    let mode = std::env::args().nth(3).unwrap_or_else(|| "stress".into());
    let tail_mode = mode == "tail";
    let bow_mode = mode == "bow";
    let sample_rate = std::env::args()
        .nth(4)
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(48_000.0)
        .clamp(8_000.0, 384_000.0);
    let block_frames = 512usize;
    let total_frames = (sample_rate * seconds).round() as usize;
    let blocks = total_frames.div_ceil(block_frames);
    let mut instrument = PreparedInstrument::prepare(
        PrepareConfig::new(sample_rate, block_frames).with_max_voices(voices),
    )
    .expect("valid probe prepare");

    let mut first_events = Vec::new();
    if !tail_mode {
        first_events.push(TimedEvent::new(
            0,
            InstrumentEvent::SetControl {
                key: "bowPressure",
                value: if bow_mode { 0.75 } else { 0.45 },
            },
        ));
    }
    let mut note_offs = Vec::new();
    for voice in 0..voices {
        let occurrence_id = voice as u64 + 1;
        let pitch_midi = 45.0 + (voice as f32 * 2.0);
        let velocity = 0.65 + (voice % 5) as f32 * 0.06;
        let event = if bow_mode {
            InstrumentEvent::BowNoteOn {
                occurrence_id,
                pitch_midi,
                velocity,
            }
        } else {
            InstrumentEvent::NoteOn {
                occurrence_id,
                pitch_midi,
                velocity,
            }
        };
        first_events.push(TimedEvent::new(0, event));
    }
    let release_frame = total_frames / 2;
    let release_offset = (release_frame % block_frames) as u32;
    for occurrence_id in 1..=voices as u64 {
        note_offs.push(TimedEvent::new(
            release_offset,
            InstrumentEvent::NoteOff { occurrence_id },
        ));
    }
    let final_start = total_frames.saturating_sub(256);

    let mut left = vec![0.0f32; block_frames];
    let mut right = vec![0.0f32; block_frames];
    let mut hash = blake3::Hasher::new();
    let mut peak_l = 0.0f32;
    let mut peak_r = 0.0f32;
    let mut sumsq_l = 0.0f64;
    let mut sumsq_r = 0.0f64;
    let mut rendered_frames = 0usize;
    let mut release_peak_l = 0.0f32;
    let mut release_peak_r = 0.0f32;
    let mut release_sumsq_l = 0.0f64;
    let mut release_sumsq_r = 0.0f64;
    let mut release_frames = 0usize;
    let mut final_peak_l = 0.0f32;
    let mut final_peak_r = 0.0f32;
    let started = Instant::now();
    for block in 0..blocks {
        let block_start = block * block_frames;
        let frames = (total_frames - block_start).min(block_frames);
        let release_in_block =
            tail_mode && release_frame >= block_start && release_frame < block_start + frames;
        let events = if block == 0 {
            &first_events[..]
        } else if release_in_block {
            &note_offs[..]
        } else {
            &[][..]
        };
        instrument
            .process_planar(events, [&mut left[..frames], &mut right[..frames]])
            .expect("probe render events valid");
        for channel in [&left[..frames], &right[..frames]] {
            for &sample in channel {
                hash.update(&sample.to_le_bytes());
            }
        }
        peak_l = peak_l.max(peak(&left[..frames]));
        peak_r = peak_r.max(peak(&right[..frames]));
        sumsq_l += left[..frames]
            .iter()
            .map(|&sample| f64::from(sample * sample))
            .sum::<f64>();
        sumsq_r += right[..frames]
            .iter()
            .map(|&sample| f64::from(sample * sample))
            .sum::<f64>();
        if tail_mode {
            for (index, (&sample_l, &sample_r)) in
                left[..frames].iter().zip(&right[..frames]).enumerate()
            {
                let frame = block_start + index;
                if frame >= release_frame {
                    release_peak_l = release_peak_l.max(sample_l.abs());
                    release_peak_r = release_peak_r.max(sample_r.abs());
                    release_sumsq_l += f64::from(sample_l * sample_l);
                    release_sumsq_r += f64::from(sample_r * sample_r);
                    release_frames += 1;
                }
                if frame >= final_start {
                    final_peak_l = final_peak_l.max(sample_l.abs());
                    final_peak_r = final_peak_r.max(sample_r.abs());
                }
            }
        }
        rendered_frames += frames;
    }
    let elapsed = started.elapsed();
    let elapsed_ms = elapsed.as_secs_f64() * 1000.0;
    let realtime_percent = elapsed.as_secs_f64() * 100.0 / seconds as f64;
    let rms_l = (sumsq_l / rendered_frames as f64).sqrt();
    let rms_r = (sumsq_r / rendered_frames as f64).sqrt();
    let tail_json = if tail_mode {
        let release_rms_l = (release_sumsq_l / release_frames.max(1) as f64).sqrt();
        let release_rms_r = (release_sumsq_r / release_frames.max(1) as f64).sqrt();
        format!(
            ",\"release_frame\":{release_frame},\"release_peak_left\":{release_peak_l:.6},\"release_peak_right\":{release_peak_r:.6},\"release_rms_left\":{release_rms_l:.6},\"release_rms_right\":{release_rms_r:.6},\"final256_peak_left\":{final_peak_l:.6},\"final256_peak_right\":{final_peak_r:.6}"
        )
    } else {
        String::new()
    };
    println!(
        "{{\"harness\":\"render_probe\",\"mode\":\"{mode}\",\"sample_rate\":{sample_rate},\"block_frames\":{block_frames},\"voices\":{voices},\"seconds\":{seconds},\"rendered_frames\":{rendered_frames},\"elapsed_ms\":{elapsed_ms:.3},\"realtime_percent\":{realtime_percent:.3},\"peak_left\":{peak_l:.6},\"peak_right\":{peak_r:.6},\"rms_left\":{rms_l:.6},\"rms_right\":{rms_r:.6},\"blake3_interleaved_f32le\":\"{}\"{tail_json}}}",
        hash.finalize().to_hex()
    );
}
