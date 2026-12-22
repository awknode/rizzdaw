use rizz_manifold_granular::{
    GrainSnapshot, GranularEvent, PrepareConfig, PreparedGranular, TimedEvent,
};

fn note_on(id: u64, pitch: f32) -> GranularEvent {
    GranularEvent::NoteOn {
        occurrence_id: id,
        pitch_midi: pitch,
        velocity: 0.8,
    }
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

fn prepare() -> PreparedGranular {
    PreparedGranular::prepare(PrepareConfig::new(48_000.0, 8192)).expect("valid prepare")
}

fn render_pitch(pitch: f32, occurrence_id: u64) -> (Vec<f32>, Vec<f32>) {
    let mut instrument = prepare();
    let mut left = vec![0.0f32; 8192];
    let mut right = vec![0.0f32; 8192];
    instrument
        .process_planar(
            &[TimedEvent::new(0, note_on(occurrence_id, pitch))],
            [&mut left, &mut right],
        )
        .expect("valid pitch render");
    (left, right)
}

fn render_in_instance(
    instrument: &mut PreparedGranular,
    events: &[TimedEvent],
    frames: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut left = vec![0.0f32; frames];
    let mut right = vec![0.0f32; frames];
    instrument
        .process_planar(events, [&mut left, &mut right])
        .expect("valid render");
    (left, right)
}

fn positions(instrument: &PreparedGranular) -> Vec<f32> {
    let mut snapshots = [GrainSnapshot::default(); 64];
    let count = instrument.snapshot_active_grains(&mut snapshots);
    snapshots[..count]
        .iter()
        .map(|snapshot| snapshot.normalized_position)
        .collect()
}

fn position_stats(positions: &[f32]) -> (usize, f32, f32, bool) {
    let min = positions.iter().copied().fold(f32::INFINITY, f32::min);
    let max = positions.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let contained = positions
        .iter()
        .all(|position| *position >= 0.25 && *position < 0.5);
    (positions.len(), min, max, contained)
}

fn main() {
    let first = render_pitch(60.0, 7);
    let fresh_repeat = render_pitch(60.0, 7);
    let other_identity = render_pitch(60.0, 8);
    let fresh_equal = first == fresh_repeat;
    let identity_distinct = first != other_identity;

    let mut repeated = prepare();
    let first_in_instance =
        render_in_instance(&mut repeated, &[TimedEvent::new(0, note_on(7, 60.0))], 8192);
    render_in_instance(
        &mut repeated,
        &[TimedEvent::new(0, GranularEvent::Panic)],
        16,
    );
    let second_in_instance =
        render_in_instance(&mut repeated, &[TimedEvent::new(0, note_on(7, 60.0))], 8192);
    let instance_equal = first_in_instance == second_in_instance;
    let replay_hash = hash_channels(&first.0, &first.1);
    println!(
        "{{\"harness\":\"region_replay_probe\",\"kind\":\"replay\",\"sample_rate\":48000,\"fresh_repeat_bit_exact\":{fresh_equal},\"same_instance_repeat_bit_exact\":{instance_equal},\"occurrence_identity_distinct\":{identity_distinct},\"blake3_occurrence7_channel_major_f32le\":\"{replay_hash}\"}}"
    );

    for pitch in [36.0, 60.0, 84.0] {
        let mut instrument = prepare();
        assert!(instrument.set_control(0, 500.0));
        assert!(instrument.set_control(1, 100.0));
        assert!(instrument.set_control(9, 0.25));
        assert!(instrument.set_control(10, 0.5));
        render_in_instance(
            &mut instrument,
            &[TimedEvent::new(0, note_on(1, pitch))],
            4096,
        );
        let (count, min, max, contained) = position_stats(&positions(&instrument));
        println!(
            "{{\"harness\":\"region_replay_probe\",\"kind\":\"strict_crop\",\"pitch_midi\":{pitch},\"region_start\":0.25,\"region_end\":0.5,\"snapshot_count\":{count},\"min_position\":{min:.9},\"max_position\":{max:.9},\"contained\":{contained}}}"
        );
    }

    let mut shrink = prepare();
    assert!(shrink.set_control(0, 500.0));
    assert!(shrink.set_control(1, 100.0));
    render_in_instance(&mut shrink, &[TimedEvent::new(0, note_on(1, 84.0))], 4096);
    render_in_instance(
        &mut shrink,
        &[
            TimedEvent::new(
                0,
                GranularEvent::ControlChange {
                    control_id: 9,
                    value: 0.25,
                },
            ),
            TimedEvent::new(
                0,
                GranularEvent::ControlChange {
                    control_id: 10,
                    value: 0.5,
                },
            ),
        ],
        1024,
    );
    let (count, min, max, contained) = position_stats(&positions(&shrink));
    println!(
        "{{\"harness\":\"region_replay_probe\",\"kind\":\"stale_shrink\",\"snapshot_count\":{count},\"min_position\":{min:.9},\"max_position\":{max:.9},\"contained\":{contained}}}"
    );

    let mut reversed = prepare();
    assert!(reversed.set_control(9, 0.5));
    assert!(reversed.set_control(10, 0.25));
    let output = render_in_instance(&mut reversed, &[TimedEvent::new(0, note_on(1, 60.0))], 4096);
    let silent = output.0.iter().all(|sample| *sample == 0.0)
        && output.1.iter().all(|sample| *sample == 0.0);
    let snapshots = positions(&reversed).len();
    println!(
        "{{\"harness\":\"region_replay_probe\",\"kind\":\"reversed_crop\",\"exactly_silent\":{silent},\"snapshot_count\":{snapshots}}}"
    );
}
