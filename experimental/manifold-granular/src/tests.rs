use super::*;

fn make_instrument() -> PreparedGranular {
    PreparedGranular::prepare(PrepareConfig::new(48_000.0, 8192)).expect("prepare")
}

fn timed(offset: u32, event: GranularEvent) -> TimedEvent {
    TimedEvent::new(offset, event)
}

fn note_on(id: u64, pitch: f32, velocity: f32) -> GranularEvent {
    GranularEvent::NoteOn {
        occurrence_id: id,
        pitch_midi: pitch,
        velocity,
    }
}

fn render(
    instrument: &mut PreparedGranular,
    events: &[TimedEvent],
    frames: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    instrument
        .process_planar(events, [&mut left, &mut right])
        .expect("render");
    (left, right)
}

fn render_pitch(pitch: f32, velocity: f32) -> (Vec<f32>, Vec<f32>) {
    let mut instrument = make_instrument();
    render(
        &mut instrument,
        &[timed(0, note_on(1, pitch, velocity))],
        8192,
    )
}

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0f32, |peak, value| peak.max(value.abs()))
}

#[test]
fn prepare_uses_explicit_memory_ceiling_and_short_generated_stereo() {
    let config = PrepareConfig::new(48_000.0, 512);
    let instrument = PreparedGranular::prepare(config).expect("prepare");
    let memory = instrument.memory_report();
    assert_eq!(memory.ring_frames, 262_144);
    assert_eq!(memory.ring_bytes, 2_097_152);
    assert_eq!(memory.stamp_bytes, 2_097_152);
    assert_eq!(memory.source_frames, 48_000);
    assert_eq!(memory.source_bytes, 384_000);
    assert_eq!(memory.input_silence_bytes, 4_096);
    assert_eq!(memory.total_bytes, 4_582_400);
    assert_eq!(memory.ceiling_bytes, DEFAULT_MEMORY_CEILING_BYTES);

    let rejected =
        PrepareConfig::new(48_000.0, 512).with_memory_ceiling_bytes(memory.total_bytes - 1);
    assert!(matches!(
        PreparedGranular::prepare(rejected),
        Err(PrepareError::MemoryCeilingExceeded {
            required,
            ceiling,
        }) if required == memory.total_bytes && ceiling == memory.total_bytes - 1
    ));
}

#[test]
fn chromatic_one_voice_renders_are_audible_deterministic_and_distinct() {
    let reference = render_pitch(60.0, 0.8);
    let repeat = render_pitch(60.0, 0.8);
    assert_eq!(reference, repeat);
    assert!(peak(&reference.0) > 0.01);
    assert!(peak(&reference.1) > 0.01);

    let low = render_pitch(48.0, 0.8);
    let high = render_pitch(72.0, 0.8);
    assert_ne!(reference, low);
    assert_ne!(reference, high);
    assert_ne!(low, high);
    assert!(peak(&low.0) > 0.01);
    assert!(peak(&high.0) > 0.01);
}

#[test]
fn velocity_scales_adapter_gate_output() {
    let full = render_pitch(60.0, 1.0);
    let half = render_pitch(60.0, 0.5);
    for index in 4800..8192 {
        assert!((half.0[index] - full.0[index] * 0.5).abs() < 1e-6);
        assert!((half.1[index] - full.1[index] * 0.5).abs() < 1e-6);
    }
}

#[test]
fn pitch_range_is_combined_root_plus_base_and_fails_closed() {
    let mut instrument = make_instrument();
    render(&mut instrument, &[timed(0, note_on(1, 84.0, 1.0))], 128);
    let mut left = vec![0.0; 128];
    let mut right = vec![0.0; 128];
    let too_high = [timed(0, note_on(2, 85.0, 1.0))];
    assert_eq!(
        instrument.process_planar(&too_high, [&mut left, &mut right]),
        Err(ProcessError::PitchOutOfRange)
    );

    let mut fresh = make_instrument();
    assert!(fresh.set_control(3, 1.0));
    assert!(fresh.set_control(ROOT_KEY_CONTROL, 60.0));
    render(&mut fresh, &[timed(0, note_on(1, 83.0, 1.0))], 128);
    assert!(!fresh.set_control(3, 1.1));
    assert!(!fresh.set_control(ROOT_KEY_CONTROL, 59.0));
}

#[test]
fn event_contract_rejects_invalid_input_before_rendering() {
    let mut instrument = make_instrument();
    let mut left = vec![0.0; 128];
    let mut right = vec![0.0; 128];
    let unknown = [timed(0, GranularEvent::NoteOff { occurrence_id: 99 })];
    assert_eq!(
        instrument.process_planar(&unknown, [&mut left, &mut right]),
        Err(ProcessError::UnknownOccurrence)
    );

    let duplicate = [
        timed(0, note_on(1, 60.0, 1.0)),
        timed(1, note_on(1, 62.0, 1.0)),
    ];
    assert_eq!(
        instrument.process_planar(&duplicate, [&mut left, &mut right]),
        Err(ProcessError::DuplicateOccurrence)
    );

    let misordered = [
        timed(2, note_on(1, 60.0, 1.0)),
        timed(1, GranularEvent::Panic),
    ];
    assert_eq!(
        instrument.process_planar(&misordered, [&mut left, &mut right]),
        Err(ProcessError::MisorderedEvents)
    );
}

#[test]
fn panic_produces_exact_silence_and_unknown_controls_are_rejected() {
    let mut instrument = make_instrument();
    render(&mut instrument, &[timed(0, note_on(1, 60.0, 1.0))], 4096);
    let (left, right) = render(&mut instrument, &[timed(0, GranularEvent::Panic)], 512);
    assert!(left.iter().all(|sample| *sample == 0.0));
    assert!(right.iter().all(|sample| *sample == 0.0));
    assert!(!instrument.set_control(12, 0.0));
    assert!(!instrument.set_control(0, f32::NAN));
    assert!(!instrument.set_control(0, 0.5));
}

fn render_schedule(
    total_frames: usize,
    absolute_events: &[(usize, GranularEvent)],
    partition_pattern: &[usize],
    max_frames: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut instrument =
        PreparedGranular::prepare(PrepareConfig::new(48_000.0, max_frames)).expect("prepare");
    let mut left = Vec::with_capacity(total_frames);
    let mut right = Vec::with_capacity(total_frames);
    let mut position = 0usize;
    let mut partition_index = 0usize;
    while position < total_frames {
        let frames = partition_pattern[partition_index % partition_pattern.len()]
            .min(total_frames - position);
        partition_index += 1;
        let events = absolute_events
            .iter()
            .filter(|(offset, _)| *offset >= position && *offset < position + frames)
            .map(|(offset, event)| timed((*offset - position) as u32, *event))
            .collect::<Vec<_>>();
        let (block_l, block_r) = render(&mut instrument, &events, frames);
        left.extend_from_slice(&block_l);
        right.extend_from_slice(&block_r);
        position += frames;
    }
    (left, right)
}

#[test]
fn irregular_and_256_frame_partitions_are_bit_identical() {
    let events = [
        (37usize, note_on(1, 60.0, 0.8)),
        (
            1011,
            GranularEvent::ControlChange {
                control_id: 1,
                value: 35.0,
            },
        ),
        (
            1543,
            GranularEvent::ControlChange {
                control_id: 2,
                value: 0.25,
            },
        ),
        (2201, GranularEvent::NoteOff { occurrence_id: 1 }),
    ];
    let live = render_schedule(
        4096,
        &events,
        &[1, 7, 31, 128, 333, 512, 17, 250, 89, 641],
        641,
    );
    let print = render_schedule(4096, &events, &[256], 256);
    assert_eq!(live, print);
}
