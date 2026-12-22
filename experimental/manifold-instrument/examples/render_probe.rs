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
    let sample_rate = 48_000.0f32;
    let block_frames = 512usize;
    let total_frames = (sample_rate * seconds).round() as usize;
    let blocks = total_frames.div_ceil(block_frames);
    let mut instrument = PreparedInstrument::prepare(
        PrepareConfig::new(sample_rate, block_frames).with_max_voices(voices),
    )
    .expect("valid probe prepare");

    let mut first_events = vec![TimedEvent::new(
        0,
        InstrumentEvent::SetControl {
            key: "bowPressure",
            value: 0.45,
        },
    )];
    for voice in 0..voices {
        first_events.push(TimedEvent::new(
            0,
            InstrumentEvent::NoteOn {
                occurrence_id: voice as u64 + 1,
                pitch_midi: 45.0 + (voice as f32 * 2.0),
                velocity: 0.65 + (voice % 5) as f32 * 0.06,
            },
        ));
    }

    let mut left = vec![0.0f32; block_frames];
    let mut right = vec![0.0f32; block_frames];
    let mut hash = blake3::Hasher::new();
    let mut peak_l = 0.0f32;
    let mut peak_r = 0.0f32;
    let mut sumsq_l = 0.0f64;
    let mut sumsq_r = 0.0f64;
    let mut rendered_frames = 0usize;
    let started = Instant::now();
    for block in 0..blocks {
        let frames = (total_frames - block * block_frames).min(block_frames);
        let events = if block == 0 {
            &first_events[..]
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
        rendered_frames += frames;
    }
    let elapsed = started.elapsed();
    let elapsed_ms = elapsed.as_secs_f64() * 1000.0;
    let realtime_percent = elapsed.as_secs_f64() * 100.0 / seconds as f64;
    let rms_l = (sumsq_l / rendered_frames as f64).sqrt();
    let rms_r = (sumsq_r / rendered_frames as f64).sqrt();
    println!(
        "{{\"harness\":\"render_probe\",\"sample_rate\":{sample_rate},\"block_frames\":{block_frames},\"voices\":{voices},\"seconds\":{seconds},\"rendered_frames\":{rendered_frames},\"elapsed_ms\":{elapsed_ms:.3},\"realtime_percent\":{realtime_percent:.3},\"peak_left\":{peak_l:.6},\"peak_right\":{peak_r:.6},\"rms_left\":{rms_l:.6},\"rms_right\":{rms_r:.6},\"blake3_interleaved_f32le\":\"{}\"}}",
        hash.finalize().to_hex()
    );
}
