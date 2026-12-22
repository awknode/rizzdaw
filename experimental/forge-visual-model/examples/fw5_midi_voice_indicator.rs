use rizz_forge_visual_model::{
    FORGE_INPUT_LANES, FORGE_MAX_HOST_EVENTS_PER_BLOCK, MidiInputError, MidiInputEvent,
    MidiInputLaneSnapshot, MidiInputTransition, MidiVisualGate, MidiVoiceIndicatorModel,
};

fn fnum(value: f32) -> String {
    format!("{value:?}")
}

fn gate(gate: MidiVisualGate) -> String {
    match gate {
        MidiVisualGate::NoteOn {
            lane,
            pitch,
            velocity,
        } => format!(
            "{{\"kind\":\"noteOn\",\"lane\":{lane},\"pitch\":{pitch},\"velocity\":{}}}",
            fnum(velocity)
        ),
        MidiVisualGate::NoteOff { lane } => {
            format!("{{\"kind\":\"noteOff\",\"lane\":{lane}}}")
        }
        MidiVisualGate::Panic => "{\"kind\":\"panic\"}".into(),
    }
}

fn lane(lane: &MidiInputLaneSnapshot) -> String {
    format!(
        "{{\"lane\":{},\"key\":{},\"noteId\":{},\"age\":{},\"sustained\":{}}}",
        lane.lane, lane.key, lane.note_id, lane.age, lane.sustained
    )
}

fn transition(transition: &MidiInputTransition) -> String {
    let s = &transition.snapshot;
    format!(
        "{{\"eventIndex\":{},\"gates\":[{}],\"snapshot\":{{\"activityEdge\":{},\"sustainPedal\":{},\"occupiedLaneCount\":{},\"activeHeldCount\":{},\"sustainedCount\":{},\"laneCapacity\":{},\"occupiedLanes\":[{}]}}}}",
        transition.event_index,
        transition
            .gates
            .iter()
            .map(|item| gate(*item))
            .collect::<Vec<_>>()
            .join(","),
        s.activity_edge,
        s.sustain_pedal,
        s.occupied_lane_count,
        s.active_held_count,
        s.sustained_count,
        s.lane_capacity,
        s.occupied_lanes
            .iter()
            .map(lane)
            .collect::<Vec<_>>()
            .join(","),
    )
}

fn on(sample: u32, channel: u8, pitch: u8, note_id: i32, velocity: f32) -> MidiInputEvent {
    MidiInputEvent::NoteOn {
        sample,
        channel,
        pitch,
        note_id,
        velocity,
    }
}

fn off(sample: u32, channel: u8, pitch: u8, note_id: i32) -> MidiInputEvent {
    MidiInputEvent::NoteOff {
        sample,
        channel,
        pitch,
        note_id,
    }
}

fn scenario(name: &str, events: &[MidiInputEvent]) -> String {
    let mut model = MidiVoiceIndicatorModel::default();
    let transitions = model.process_batch(events).expect("valid scenario");
    format!(
        "{{\"name\":\"{}\",\"accepted\":true,\"transitions\":[{}],\"final\":{}}}",
        name,
        transitions
            .iter()
            .map(transition)
            .collect::<Vec<_>>()
            .join(","),
        transition(transitions.last().expect("nonempty scenario")),
    )
}

fn steal_scenario() -> String {
    let events: Vec<_> = (0..33)
        .map(|index| on(index as u32, 0, index as u8, index, 1.0))
        .collect();
    let mut model = MidiVoiceIndicatorModel::default();
    let transitions = model.process_batch(&events).expect("steal scenario");
    assert_eq!(transitions.len(), 33);
    assert_eq!(transitions[31].snapshot.occupied_lane_count, 32);
    assert_eq!(
        transitions[32].gates,
        vec![
            MidiVisualGate::NoteOff { lane: 0 },
            MidiVisualGate::NoteOn {
                lane: 0,
                pitch: 32,
                velocity: 1.0
            }
        ]
    );
    format!(
        "{{\"name\":\"lane-overflow-steals-oldest\",\"accepted\":true,\"eventCount\":33,\"transition31\":{},\"transition32\":{},\"finalOccupiedLaneCount\":32}}",
        transition(&transitions[31]),
        transition(&transitions[32]),
    )
}

fn invalid(name: &str, events: Vec<MidiInputEvent>, expected: MidiInputError) -> String {
    let mut model = MidiVoiceIndicatorModel::default();
    model
        .process_batch(&[on(0, 0, 60, 1, 1.0)])
        .expect("seed note");
    let result = model.process_batch(&events);
    assert_eq!(result, Err(expected));
    let snapshot = model.snapshot(false);
    assert_eq!(snapshot.occupied_lane_count, 0);
    format!(
        "{{\"name\":\"{}\",\"accepted\":false,\"error\":\"{:?}\",\"postRejectOccupiedLaneCount\":{},\"postRejectSustainPedal\":{}}}",
        name, expected, snapshot.occupied_lane_count, snapshot.sustain_pedal
    )
}

fn main() {
    let basic = scenario(
        "basic-activity-performance-and-zero-velocity",
        &[
            on(0, 0, 60, 1, 0.5),
            MidiInputEvent::Wheel {
                sample: 2,
                value: 0.75,
            },
            on(4, 0, 61, 2, 0.8),
            on(5, 0, 61, 2, 0.0),
            off(6, 0, 60, 1),
        ],
    );
    let identity = scenario(
        "channel-pitch-note-id-identity-and-retrigger",
        &[
            on(0, 1, 60, 7, 0.5),
            on(1, 1, 60, 8, 0.8),
            on(2, 2, 60, 7, 1.0),
            on(3, 1, 60, 8, 1.0),
            off(4, 1, 60, 8),
        ],
    );
    let sustain = scenario(
        "sustain-deferred-release-independent-retrigger",
        &[
            on(0, 0, 60, 3, 1.0),
            MidiInputEvent::Sustain {
                sample: 4,
                on: true,
            },
            off(8, 0, 60, 3),
            on(9, 0, 60, 3, 0.7),
            MidiInputEvent::Sustain {
                sample: 12,
                on: false,
            },
        ],
    );
    let all_notes = scenario(
        "all-notes-off-respects-pedal",
        &[
            on(0, 0, 60, 1, 1.0),
            on(0, 0, 61, 2, 1.0),
            MidiInputEvent::Sustain {
                sample: 1,
                on: true,
            },
            MidiInputEvent::AllNotesOff { sample: 2 },
            MidiInputEvent::Sustain {
                sample: 3,
                on: false,
            },
        ],
    );
    let panic = scenario(
        "panic-clears-input-lanes-and-pedal",
        &[
            MidiInputEvent::Sustain {
                sample: 0,
                on: true,
            },
            on(1, 0, 60, 1, 1.0),
            MidiInputEvent::Panic { sample: 2 },
        ],
    );
    let invalid_velocity = invalid(
        "invalid-velocity-rejects-batch-and-panics",
        vec![on(0, 0, 61, 2, f32::NAN)],
        MidiInputError::InvalidEvent,
    );
    let nonmonotonic = invalid(
        "nonmonotonic-samples-reject-batch-and-panic",
        vec![off(2, 0, 60, 1), off(1, 0, 60, 1)],
        MidiInputError::NonMonotonicSamples,
    );
    let overflow = invalid(
        "event-overflow-rejects-batch-and-panics",
        vec![MidiInputEvent::AllNotesOff { sample: 0 }; FORGE_MAX_HOST_EVENTS_PER_BLOCK + 1],
        MidiInputError::TooManyEvents,
    );

    println!(
        "{{\"fixture\":\"fw5-midi-voice-indicator\",\"schema\":1,\"source\":\"canonical Forge live/Studio MIDI ownership semantics; visual crate owns presentation state only\",\"contract\":{{\"channelRange\":\"0..15\",\"pitchRange\":\"0..127\",\"key\":\"channel*128+pitch\",\"noteId\":\"nonnegative; overlapping presses require distinct IDs\",\"laneCapacity\":{},\"hostEventBudget\":{},\"allocation\":\"first free input lane, otherwise oldest lane age with stable lower-lane tie\",\"velocityZeroNoteOn\":\"treated as note-off\",\"activity\":\"event-edge only for a nonempty accepted batch; host owns visual decay/hold timing\",\"voiceCount\":\"input-lane occupancy (held plus sustained/deferred), not audible DSP voice or envelope-tail count\",\"invalidBatch\":\"malformed, nonmonotonic or oversized input is rejected as a whole and visual input state panics without retaining a prefix\"}},\"scenarios\":[{},{},{},{},{},{}],\"invalidBatches\":[{},{},{}]}}",
        FORGE_INPUT_LANES,
        FORGE_MAX_HOST_EVENTS_PER_BLOCK,
        basic,
        identity,
        sustain,
        all_notes,
        panic,
        steal_scenario(),
        invalid_velocity,
        nonmonotonic,
        overflow,
    );
}
