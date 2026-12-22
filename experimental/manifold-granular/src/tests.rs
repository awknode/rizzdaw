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
    render_pitch_id(pitch, velocity, 1)
}

fn render_pitch_id(pitch: f32, velocity: f32, occurrence_id: u64) -> (Vec<f32>, Vec<f32>) {
    let mut instrument = make_instrument();
    render(
        &mut instrument,
        &[timed(0, note_on(occurrence_id, pitch, velocity))],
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
    assert_eq!(memory.ring_frames, 0);
    assert_eq!(memory.ring_bytes, 0);
    assert_eq!(memory.stamp_bytes, 0);
    assert_eq!(memory.source_frames, 48_000);
    assert_eq!(memory.source_bytes, 384_000);
    assert_eq!(memory.input_silence_bytes, 4_096);
    assert_eq!(memory.total_bytes, 388_096);
    assert_eq!(memory.ceiling_bytes, DEFAULT_MEMORY_CEILING_BYTES);
    assert!(instrument.kernel.is_source_only());
    assert_eq!(instrument.kernel.capture_ring_bytes(), 0);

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

#[test]
fn integer_gate_boundaries_are_exact_and_replacement_preserves_level() {
    let mut instrument = make_instrument();
    render(&mut instrument, &[timed(0, note_on(1, 60.0, 1.0))], 1);
    let snapshot = instrument.voice_snapshot().expect("voice started");
    assert_eq!(snapshot.phase, GatePhase::Attack);
    assert_eq!(snapshot.phase_progress_frames, 1);
    assert!((snapshot.gain - 1.0 / 240.0).abs() < 1e-7);

    render(&mut instrument, &[], 239);
    let snapshot = instrument.voice_snapshot().expect("voice sustained");
    assert_eq!(snapshot.phase, GatePhase::Sustain);
    assert_eq!(snapshot.phase_progress_frames, 240);
    assert_eq!(snapshot.gain, 1.0);

    render(
        &mut instrument,
        &[timed(0, GranularEvent::NoteOff { occurrence_id: 1 })],
        1,
    );
    let snapshot = instrument.voice_snapshot().expect("voice releasing");
    assert_eq!(snapshot.phase, GatePhase::Release);
    assert_eq!(snapshot.phase_progress_frames, 1);
    assert!((snapshot.gain - 3839.0 / 3840.0).abs() < 1e-7);

    render(&mut instrument, &[], 3838);
    let snapshot = instrument.voice_snapshot().expect("voice still bounded");
    assert_eq!(snapshot.phase_progress_frames, 3839);
    assert!(snapshot.gain > 0.0);
    render(&mut instrument, &[], 1);
    assert_eq!(instrument.voice_snapshot(), None);
    assert_eq!(instrument.active_occurrence(), None);

    let mut replacement = make_instrument();
    render(&mut replacement, &[timed(0, note_on(1, 60.0, 1.0))], 240);
    render(
        &mut replacement,
        &[timed(0, GranularEvent::NoteOff { occurrence_id: 1 })],
        1920,
    );
    let halfway = replacement.voice_snapshot().expect("halfway release");
    assert_eq!(halfway.phase_progress_frames, 1920);
    assert!((halfway.gain - 0.5).abs() < 1e-6);
    render(&mut replacement, &[timed(0, note_on(2, 64.0, 1.0))], 1);
    let replaced = replacement.voice_snapshot().expect("replacement");
    assert_eq!(replaced.occurrence_id, 2);
    assert_eq!(replaced.phase, GatePhase::Attack);
    assert_eq!(replaced.phase_progress_frames, 121);
    assert!(replaced.gain > 0.5);
}

#[test]
fn combined_pitch_boundaries_are_inclusive_and_outside_is_rejected() {
    fn accepted(base: f32, root: f32, pitch: f32) -> bool {
        let mut instrument = make_instrument();
        assert!(instrument.set_control(3, base));
        assert!(instrument.set_control(ROOT_KEY_CONTROL, root));
        let mut left = vec![0.0; 16];
        let mut right = vec![0.0; 16];
        instrument
            .process_planar(&[timed(0, note_on(1, pitch, 1.0))], [&mut left, &mut right])
            .is_ok()
    }

    for (base, root, pitch, expected) in [
        (0.0, 60.0, 36.0, true),
        (0.0, 60.0, 84.0, true),
        (0.0, 60.0, 35.0, false),
        (0.0, 60.0, 85.0, false),
        (10.0, 60.0, 26.0, true),
        (10.0, 60.0, 74.0, true),
        (10.0, 60.0, 25.0, false),
        (10.0, 60.0, 95.0, false),
        (-10.0, 72.0, 58.0, true),
        (-10.0, 72.0, 106.0, true),
        (-10.0, 72.0, 57.0, false),
        (-10.0, 72.0, 107.0, false),
    ] {
        assert_eq!(
            accepted(base, root, pitch),
            expected,
            "base={base} root={root} pitch={pitch}"
        );
    }
}

#[test]
fn source_peak_bins_cover_full_source_without_overlap() {
    let instrument = make_instrument();
    let source_frames = instrument.memory_report().source_frames;
    let mut bins = [crate::SourcePeakBin::default(); 96];
    assert_eq!(instrument.source_peak_bins(&mut bins), 96);
    assert_eq!(bins[0].frame_start, 0);
    assert_eq!(bins[95].frame_end, source_frames);
    for pair in bins.windows(2) {
        assert_eq!(pair[0].frame_end, pair[1].frame_start);
    }
    for bin in bins {
        assert!(bin.frame_start < bin.frame_end);
        assert!(bin.left_min <= bin.left_max);
        assert!(bin.right_min <= bin.right_max);
        assert!(bin.left_min.is_finite() && bin.left_max.is_finite());
        assert!(bin.right_min.is_finite() && bin.right_max.is_finite());
    }

    let fresh = make_instrument();
    let mut fresh_bins = [crate::SourcePeakBin::default(); 96];
    assert_eq!(fresh.source_peak_bins(&mut fresh_bins), 96);
    assert_eq!(bins, fresh_bins);

    let mut empty = [];
    assert_eq!(instrument.source_peak_bins(&mut empty), 0);
    let mut oversized = vec![crate::SourcePeakBin::default(); source_frames + 1];
    assert_eq!(instrument.source_peak_bins(&mut oversized), 0);
}

#[test]
fn independent_shared_voice_copies_controls_but_not_voice_state() {
    let mut first = make_instrument();
    assert!(first.set_control(1, 42.0));
    let mut second = first
        .prepare_independent_shared_voice()
        .expect("shared voice prepare");
    assert_eq!(second.control_value(1), Some(42.0));
    assert_eq!(second.active_occurrence(), None);
    assert!(second.kernel.is_source_only());
    assert_eq!(second.kernel.capture_ring_bytes(), 0);

    render(&mut first, &[timed(0, note_on(1, 60.0, 1.0))], 128);
    assert_eq!(first.active_occurrence(), Some(1));
    assert_eq!(second.active_occurrence(), None);
    render(&mut second, &[timed(0, note_on(2, 64.0, 1.0))], 128);
    assert_eq!(second.active_occurrence(), Some(2));
    assert_eq!(first.active_occurrence(), Some(1));
}

#[test]
fn occurrence_seeded_replay_is_exact_and_identities_are_distinct() {
    let first = render_pitch_id(60.0, 0.8, 7);
    let repeat_fresh = render_pitch_id(60.0, 0.8, 7);
    assert_eq!(first, repeat_fresh);
    let other_identity = render_pitch_id(60.0, 0.8, 8);
    assert_ne!(first, other_identity);

    let mut instrument = make_instrument();
    let first_repeat = render(&mut instrument, &[timed(0, note_on(7, 60.0, 0.8))], 8192);
    render(&mut instrument, &[timed(0, GranularEvent::Panic)], 16);
    let second_repeat = render(&mut instrument, &[timed(0, note_on(7, 60.0, 0.8))], 8192);
    assert_eq!(first_repeat, second_repeat);
}

fn snapshot_positions_for_pitch(pitch: f32) -> Vec<f32> {
    let mut instrument = make_instrument();
    assert!(instrument.set_control(0, 500.0));
    assert!(instrument.set_control(1, 100.0));
    assert!(instrument.set_control(9, 0.25));
    assert!(instrument.set_control(10, 0.5));
    render(&mut instrument, &[timed(0, note_on(1, pitch, 1.0))], 4096);
    let mut snapshots = [GrainSnapshot::default(); 64];
    let count = instrument.snapshot_active_grains(&mut snapshots);
    snapshots[..count]
        .iter()
        .map(|snapshot| snapshot.normalized_position)
        .collect()
}

#[test]
fn strict_crop_contains_grain_read_positions_at_pitch_extremes() {
    for pitch in [36.0, 60.0, 84.0] {
        let positions = snapshot_positions_for_pitch(pitch);
        assert!(!positions.is_empty(), "no grain snapshots at pitch {pitch}");
        assert!(
            positions
                .iter()
                .all(|position| *position >= 0.25 && *position < 0.5),
            "pitch {pitch} positions escaped crop: {positions:?}"
        );
    }
}

#[test]
fn stale_grains_are_contained_after_crop_shrinks() {
    let mut instrument = make_instrument();
    assert!(instrument.set_control(0, 500.0));
    assert!(instrument.set_control(1, 100.0));
    render(&mut instrument, &[timed(0, note_on(1, 84.0, 1.0))], 4096);
    render(
        &mut instrument,
        &[
            timed(
                0,
                GranularEvent::ControlChange {
                    control_id: 9,
                    value: 0.25,
                },
            ),
            timed(
                0,
                GranularEvent::ControlChange {
                    control_id: 10,
                    value: 0.5,
                },
            ),
        ],
        1024,
    );
    let mut snapshots = [GrainSnapshot::default(); 64];
    let count = instrument.snapshot_active_grains(&mut snapshots);
    assert!(count > 0);
    assert!(
        snapshots[..count]
            .iter()
            .all(|snapshot| snapshot.normalized_position >= 0.25
                && snapshot.normalized_position < 0.5)
    );
}

#[test]
fn empty_or_reversed_crop_is_exactly_silent() {
    let mut instrument = make_instrument();
    assert!(instrument.set_control(9, 0.5));
    assert!(instrument.set_control(10, 0.25));
    let (left, right) = render(&mut instrument, &[timed(0, note_on(1, 60.0, 1.0))], 4096);
    assert!(left.iter().all(|sample| *sample == 0.0));
    assert!(right.iter().all(|sample| *sample == 0.0));
    let mut snapshots = [GrainSnapshot::default(); 64];
    assert_eq!(instrument.snapshot_active_grains(&mut snapshots), 0);
}

#[test]
fn factory_ids_zero_through_ten_match_adapter_metadata_exactly() {
    use manifold_node::CustomNodeFactory;
    let factory = manifold_pack_spectral::pack::granulator_factory();
    let spec = factory.spec();
    assert_eq!(spec.type_id, "manifold/granulator");
    assert_eq!(spec.parameters.len(), 11);
    for adapter in &CONTROL_SPECS[..11] {
        let factory_param = spec
            .parameters
            .iter()
            .find(|param| param.id == adapter.id)
            .expect("factory parameter");
        assert_eq!(factory_param.name, adapter.key);
        assert_eq!(factory_param.label, adapter.key);
        assert_eq!(factory_param.unit, "");
        assert_eq!(factory_param.min, adapter.minimum);
        assert_eq!(factory_param.max, adapter.maximum);
        assert_eq!(factory_param.default, adapter.default);
        assert_eq!(factory_param.discrete, adapter.discrete);
        assert!(factory_param.to_json().get("choices").is_none());
    }
    assert!(
        spec.parameters
            .iter()
            .all(|param| param.id != ROOT_KEY_CONTROL)
    );
}

#[test]
fn source_only_freeze_is_bit_identical() {
    let render_with_freeze = |freeze| {
        let mut instrument = make_instrument();
        assert!(instrument.set_control(6, freeze));
        render(&mut instrument, &[timed(0, note_on(23, 60.0, 0.8))], 8192)
    };
    assert_eq!(render_with_freeze(0.0), render_with_freeze(1.0));
}

#[test]
fn source_only_enable_and_wet_zero_fail_silent_before_attack() {
    let mut disabled = make_instrument();
    assert!(disabled.set_control(8, 0.0));
    let disabled_audio = render(&mut disabled, &[timed(0, note_on(29, 60.0, 0.8))], 1024);
    assert!(disabled_audio.0.iter().all(|sample| *sample == 0.0));
    assert!(disabled_audio.1.iter().all(|sample| *sample == 0.0));
    let mut snapshots = [GrainSnapshot::default(); 64];
    assert_eq!(disabled.snapshot_active_grains(&mut snapshots), 0);

    let mut dry = make_instrument();
    assert!(dry.set_control(5, 0.0));
    let dry_audio = render(&mut dry, &[timed(0, note_on(29, 60.0, 0.8))], 1024);
    assert!(dry_audio.0.iter().all(|sample| *sample == 0.0));
    assert!(dry_audio.1.iter().all(|sample| *sample == 0.0));
}

#[test]
fn wet_half_before_attack_is_exactly_half_and_mid_note_wet_moves_are_smoothed() {
    let wet_render = |wet| {
        let mut instrument = make_instrument();
        assert!(instrument.set_control(5, wet));
        render(&mut instrument, &[timed(0, note_on(31, 60.0, 0.8))], 1024)
    };
    let full = wet_render(1.0);
    let half = wet_render(0.5);
    for channel in 0..2 {
        let full_channel = if channel == 0 { &full.0 } else { &full.1 };
        let half_channel = if channel == 0 { &half.0 } else { &half.1 };
        for (full_sample, half_sample) in full_channel.iter().zip(half_channel) {
            assert_eq!(*full_sample * 0.5, *half_sample);
        }
    }

    let mut instrument = make_instrument();
    render(&mut instrument, &[timed(0, note_on(31, 60.0, 0.8))], 1024);
    let transition = render(
        &mut instrument,
        &[timed(
            0,
            GranularEvent::ControlChange {
                control_id: 5,
                value: 0.0,
            },
        )],
        1024,
    );
    assert!(peak(&transition.0) > 0.0);
    assert!(transition.0.iter().any(|sample| *sample != 0.0));
}

#[test]
fn upstream_kernel_quantizes_only_envelope_and_clamps_ranges() {
    let mut kernel = Granulator::new_source_only_unloaded(48_000.0, DEFAULTS);
    assert!(kernel.set_parameter(7, 2.6));
    assert_eq!(kernel.target_parameter(7), Some(3.0));
    assert!(kernel.set_parameter(6, 0.4));
    assert_eq!(kernel.target_parameter(6), Some(0.4));
    assert!(kernel.set_parameter(8, 0.4));
    assert_eq!(kernel.target_parameter(8), Some(0.4));
    assert!(kernel.set_parameter(0, 0.999));
    assert_eq!(kernel.target_parameter(0), Some(1.0));
    assert!(kernel.set_parameter(0, 500.001));
    assert_eq!(kernel.target_parameter(0), Some(500.0));
}
