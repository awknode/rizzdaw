use rizz_manifold_granular::{
    GatePhase, GranularEvent, PrepareConfig, PreparedGranular, TimedEvent,
};

fn note_on(id: u64, pitch: f32) -> GranularEvent {
    GranularEvent::NoteOn {
        occurrence_id: id,
        pitch_midi: pitch,
        velocity: 1.0,
    }
}

fn process_one(instrument: &mut PreparedGranular, events: &[TimedEvent]) -> (f32, f32) {
    let mut left = [0.0f32];
    let mut right = [0.0f32];
    instrument
        .process_planar(events, [&mut left, &mut right])
        .expect("valid one-frame lifecycle render");
    (left[0], right[0])
}

fn main() {
    let sample_rate = 48_000.0;
    let mut attack = PreparedGranular::prepare(PrepareConfig::new(sample_rate, 8192))
        .expect("valid attack prepare");
    let mut first_attack_gain = 0.0;
    let mut attack_full_index = usize::MAX;
    let mut attack_frames = 0u32;
    for index in 0..512 {
        let events = if index == 0 {
            vec![TimedEvent::new(0, note_on(1, 60.0))]
        } else {
            Vec::new()
        };
        process_one(&mut attack, &events);
        let snapshot = attack.voice_snapshot().expect("attack voice");
        if index == 0 {
            first_attack_gain = snapshot.gain;
        }
        if snapshot.phase == GatePhase::Sustain && attack_full_index == usize::MAX {
            attack_full_index = index;
            attack_frames = snapshot.phase_progress_frames;
        }
    }

    let mut release = PreparedGranular::prepare(PrepareConfig::new(sample_rate, 8192))
        .expect("valid release prepare");
    let mut left = vec![0.0f32; 3000];
    let mut right = vec![0.0f32; 3000];
    release
        .process_planar(
            &[TimedEvent::new(0, note_on(1, 60.0))],
            [&mut left, &mut right],
        )
        .expect("valid sustained render");
    let mut release_nonzero_gain_samples = 0usize;
    let mut release_finished_after_frames = 0usize;
    let mut first_release_gain = 0.0;
    for index in 0..4096 {
        let events = if index == 0 {
            vec![TimedEvent::new(
                0,
                GranularEvent::NoteOff { occurrence_id: 1 },
            )]
        } else {
            Vec::new()
        };
        process_one(&mut release, &events);
        if let Some(snapshot) = release.voice_snapshot() {
            if index == 0 {
                first_release_gain = snapshot.gain;
            }
            if snapshot.gain > 0.0 {
                release_nonzero_gain_samples += 1;
            }
        } else {
            release_finished_after_frames = index + 1;
            break;
        }
    }

    let mut replacement = PreparedGranular::prepare(PrepareConfig::new(sample_rate, 8192))
        .expect("valid replacement prepare");
    let mut warm_l = vec![0.0f32; 240];
    let mut warm_r = vec![0.0f32; 240];
    replacement
        .process_planar(
            &[TimedEvent::new(0, note_on(1, 60.0))],
            [&mut warm_l, &mut warm_r],
        )
        .expect("valid replacement warm render");
    let mut release_l = vec![0.0f32; 1920];
    let mut release_r = vec![0.0f32; 1920];
    replacement
        .process_planar(
            &[TimedEvent::new(
                0,
                GranularEvent::NoteOff { occurrence_id: 1 },
            )],
            [&mut release_l, &mut release_r],
        )
        .expect("valid halfway release");
    let halfway_gain = replacement.voice_snapshot().expect("halfway voice").gain;
    process_one(&mut replacement, &[TimedEvent::new(0, note_on(2, 64.0))]);
    let replaced = replacement.voice_snapshot().expect("replacement voice");

    println!(
        "{{\"harness\":\"lifecycle_probe\",\"sample_rate\":48000,\"attack_first_gain\":{first_attack_gain:.9},\"attack_full_zero_based_index\":{attack_full_index},\"attack_frames\":{attack_frames},\"release_first_gain\":{first_release_gain:.9},\"release_nonzero_gain_samples\":{release_nonzero_gain_samples},\"release_finished_after_frames\":{release_finished_after_frames},\"replacement_halfway_gain\":{halfway_gain:.9},\"replacement_first_gain\":{:.9},\"replacement_first_progress\":{},\"replacement_occurrence\":{}}}",
        replaced.gain, replaced.phase_progress_frames, replaced.occurrence_id
    );
}
