use rizz_manifold_granular::{GranularEvent, PrepareConfig, PreparedGranular, TimedEvent};

fn hash_channels(left: &[f32], right: &[f32]) -> String {
    let mut hash = blake3::Hasher::new();
    for channel in [left, right] {
        for &sample in channel {
            hash.update(&sample.to_le_bytes());
        }
    }
    hash.finalize().to_hex().to_string()
}

fn peak_rms(samples: &[f32]) -> (f32, f32) {
    let peak = samples
        .iter()
        .fold(0.0f32, |peak, value| peak.max(value.abs()));
    let rms =
        (samples.iter().map(|value| value * value).sum::<f32>() / samples.len() as f32).sqrt();
    (peak, rms)
}

fn first_nonzero(left: &[f32], right: &[f32]) -> usize {
    left.iter()
        .zip(right)
        .position(|(l, r)| *l != 0.0 || *r != 0.0)
        .unwrap_or(usize::MAX)
}

fn main() {
    let sample_rate = std::env::args()
        .nth(1)
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(48_000.0);
    let frames = std::env::args()
        .nth(2)
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(8192)
        .min(8192);
    let config = PrepareConfig::new(sample_rate, 8192);
    let probe = PreparedGranular::prepare(config).expect("valid probe prepare");
    let memory = probe.memory_report();
    println!(
        "{{\"kind\":\"config\",\"harness\":\"chromatic_probe\",\"sample_rate\":{sample_rate},\"frames_per_pitch\":{frames},\"source_frames\":{},\"ring_frames\":{},\"memory_total_bytes\":{},\"memory_ceiling_bytes\":{}}}",
        memory.source_frames, memory.ring_frames, memory.total_bytes, memory.ceiling_bytes
    );
    for pitch in 36..=84 {
        let mut instrument = PreparedGranular::prepare(config).expect("valid pitch prepare");
        let mut left = vec![0.0f32; frames];
        let mut right = vec![0.0f32; frames];
        instrument
            .process_planar(
                &[TimedEvent::new(
                    0,
                    GranularEvent::NoteOn {
                        occurrence_id: 1,
                        pitch_midi: pitch as f32,
                        velocity: 0.8,
                    },
                )],
                [&mut left, &mut right],
            )
            .expect("valid pitch render");
        let (peak_left, rms_left) = peak_rms(&left);
        let (peak_right, rms_right) = peak_rms(&right);
        let first = first_nonzero(&left, &right);
        let hash = hash_channels(&left, &right);
        println!(
            "{{\"kind\":\"pitch\",\"pitch_midi\":{pitch},\"root_key\":60,\"combined_pitch\":{},\"first_nonzero_sample\":{first},\"peak_left\":{peak_left:.6},\"peak_right\":{peak_right:.6},\"rms_left\":{rms_left:.6},\"rms_right\":{rms_right:.6},\"blake3_channel_major_f32le\":\"{hash}\"}}",
            pitch - 60
        );
    }
}
