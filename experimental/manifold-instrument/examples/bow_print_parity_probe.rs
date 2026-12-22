use rizz_manifold_instrument::{
    InstrumentEvent, PrepareConfig, PreparedInstrument, TimedEvent, apply_factory_preset,
};

const TYPING_VELOCITY: f32 = 96.0 / 127.0;
const LIVE_PARTITIONS: [usize; 10] = [1, 7, 31, 128, 333, 512, 17, 250, 89, 641];
const PRINT_PARTITIONS: [usize; 1] = [256];

fn bow(id: u64, pitch: f32) -> InstrumentEvent {
    InstrumentEvent::BowNoteOn {
        occurrence_id: id,
        pitch_midi: pitch,
        velocity: TYPING_VELOCITY,
    }
}

fn scenario(name: &str) -> (usize, Vec<(usize, InstrumentEvent)>) {
    match name {
        "attack" => (2048, vec![(37, bow(1, 60.0))]),
        "bend" => (
            4096,
            vec![
                (37, bow(1, 60.0)),
                (523, InstrumentEvent::PitchBend { semitones: 1.0 }),
                (1543, InstrumentEvent::PitchBend { semitones: 0.0 }),
                (2500, InstrumentEvent::NoteOff { occurrence_id: 1 }),
            ],
        ),
        "sustain" => (
            4096,
            vec![
                (37, InstrumentEvent::SustainPedal { down: true }),
                (53, bow(1, 60.0)),
                (701, InstrumentEvent::NoteOff { occurrence_id: 1 }),
                (1200, InstrumentEvent::SustainPedal { down: false }),
            ],
        ),
        "panic" => (
            2048,
            vec![
                (37, bow(1, 60.0)),
                (101, bow(2, 64.0)),
                (997, InstrumentEvent::Panic),
            ],
        ),
        _ => panic!("unknown scenario"),
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0f32, |peak, value| peak.max(value.abs()))
}

fn render_partitions(
    preset: &str,
    total_frames: usize,
    events: &[(usize, InstrumentEvent)],
    partition_pattern: &[usize],
) -> (Vec<f32>, Vec<f32>) {
    let max_frames = partition_pattern.iter().copied().max().expect("partitions");
    let mut instrument =
        PreparedInstrument::prepare(PrepareConfig::new(48_000.0, max_frames).with_max_voices(8))
            .expect("valid parity prepare");
    apply_factory_preset(&mut instrument, preset).expect("known preset");
    let mut left = Vec::with_capacity(total_frames);
    let mut right = Vec::with_capacity(total_frames);
    let mut position = 0usize;
    let mut partition_index = 0usize;
    while position < total_frames {
        let frames = partition_pattern[partition_index % partition_pattern.len()]
            .min(total_frames - position);
        partition_index += 1;
        let block_events = events
            .iter()
            .filter(|(offset, _)| *offset >= position && *offset < position + frames)
            .map(|(offset, event)| TimedEvent::new((*offset - position) as u32, *event))
            .collect::<Vec<_>>();
        let mut block_left = vec![0.0f32; frames];
        let mut block_right = vec![0.0f32; frames];
        instrument
            .process_planar(&block_events, [&mut block_left, &mut block_right])
            .expect("valid parity events");
        left.extend_from_slice(&block_left);
        right.extend_from_slice(&block_right);
        position += frames;
    }
    (left, right)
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
    for preset in ["Glass Bow", "Velvet Bow"] {
        for scenario_name in ["attack", "bend", "sustain", "panic"] {
            let (total_frames, events) = scenario(scenario_name);
            let live = render_partitions(preset, total_frames, &events, &LIVE_PARTITIONS);
            let print = render_partitions(preset, total_frames, &events, &PRINT_PARTITIONS);
            let mut differing_samples = 0usize;
            let mut max_abs_diff = 0.0f32;
            for channel in 0..2 {
                let (live_channel, print_channel) = if channel == 0 {
                    (&live.0, &print.0)
                } else {
                    (&live.1, &print.1)
                };
                for (&a, &b) in live_channel.iter().zip(print_channel) {
                    if a != b {
                        differing_samples += 1;
                        max_abs_diff = max_abs_diff.max((a - b).abs());
                    }
                }
            }
            let bit_exact = live.0 == print.0 && live.1 == print.1;
            let hash = hash_channels(&print.0, &print.1);
            let peak_left = peak(&live.0);
            let final256_peak = peak(&live.0[live.0.len().saturating_sub(256)..])
                .max(peak(&live.1[live.1.len().saturating_sub(256)..]));
            println!(
                "{{\"harness\":\"bow_print_parity_probe\",\"preset\":\"{preset}\",\"scenario\":\"{scenario_name}\",\"sample_rate\":48000,\"typing_velocity\":{TYPING_VELOCITY:.9},\"total_frames\":{total_frames},\"live_partitions\":\"1,7,31,128,333,512,17,250,89,641\",\"print_frames\":256,\"bit_exact\":{bit_exact},\"differing_samples\":{differing_samples},\"max_abs_diff\":{max_abs_diff:.9},\"peak_left\":{peak_left:.6},\"final256_peak\":{final256_peak:.9},\"blake3_print_channel_major_f32le\":\"{hash}\"}}"
            );
        }
    }
}
