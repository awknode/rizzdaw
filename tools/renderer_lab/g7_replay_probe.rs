//! Scratch integration target for manifold-project-js. See g7-replay-probe.md.

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::author::GraphWorkspace;
use manifold_project_js::command_scope::{
    AuditPhase, CommandScopePolicy, EventTimingAudit, EventWindowBudget, ScopeGeneration,
    ScopeViolation,
};
use manifold_project_js::deterministic_replay::{
    CancelledReplayEvent, OfflineReplayManifest, OfflineReplayResult, StampedControllerCall,
    run_deterministic_offline_replay,
};
use serde_json::{Value, json};

const CONTROLLER: &str = r#"
var ManifoldProject = {
  createProject() { throw new Error('expected saved graph'); },
  restoreProject(host, current) {
    return {
      toProject() { return current; },
      presentation() { return {}; },
      async play(event) {
        await host.sendEvent(event);
        return current;
      },
      async install(next) {
        if (await host.replaceGraph(next)) current = next;
        return current;
      }
    };
  }
};"#;

fn instrument(path: &str) -> Value {
    let mut graph = GraphWorkspace::new();
    graph.add(17, "voice-synth").unwrap();
    // Exactly representable ADSR and level across the JS/JSON round trip.
    for (id, value) in [(1, 0.0078125), (2, 0.125), (3, 0.625), (4, 0.25), (5, 0.25)] {
        graph.set_parameter(17, id, value).unwrap();
    }
    graph.register_instance(path, 17).unwrap();
    graph.connect(17, "out", 3, "in").unwrap();
    graph.to_project().unwrap()
}

fn expect_instrument(result: &OfflineReplayResult, path: &str) {
    // Compare authored state after native re-import, not JS number spellings.
    let graph = GraphWorkspace::from_project_json(&result.final_project).unwrap();
    assert_eq!(graph.find_instance(path), Some(17));
    assert_eq!(graph.find(17), Some("voice-synth"));
    let expected = GraphWorkspace::from_project(&instrument(path)).unwrap();
    assert_eq!(graph.to_project().unwrap(), expected.to_project().unwrap());
}

fn note(frame: usize, offset: usize, pitch: u8, id: i32, on: bool) -> StampedControllerCall {
    StampedControllerCall {
        sample_frame: frame,
        method: "play".into(),
        args: vec![json!({
            "nodeId": 17, "kind": if on { 9 } else { 10 }, "channel": 0,
            "note": pitch, "noteId": id, "offset": offset, "velocity": 0.625
        })],
    }
}

// The reported offset is local to the DSP sub-block. Keep the absolute stamp,
// full target and payload in delivery order; do not sort equal-frame events.
fn trace(result: &OfflineReplayResult) -> Vec<(usize, u64, EventKind)> {
    result
        .delivered_events
        .iter()
        .map(|(frame, event)| (*frame, event.node, event.kind))
        .collect()
}

fn replay(calls: &[StampedControllerCall], allow_install: bool) -> OfflineReplayResult {
    let bytes = serde_json::to_vec(&instrument("/original")).unwrap();
    let manifest =
        OfflineReplayManifest::build(CONTROLLER, &bytes, calls, 48_000.0, 128, 512, None);
    let mut scope =
        CommandScopePolicy::for_subgraph([17]).with_event_window(EventWindowBudget::new(3, 1));
    scope.allowed_kinds.replace_graph = allow_install;
    let render = |blocks: &[usize]| {
        run_deterministic_offline_replay(
            CONTROLLER,
            &bytes,
            Arc::new(NodeRegistry::new()),
            &manifest,
            scope.clone(),
            calls,
            blocks,
        )
        .expect("complete replay including any command refusals")
    };
    let a = render(&[128; 4]);
    let b = render(&[83, 44, 2, 13, 54, 93, 95, 128]);
    assert_eq!(trace(&a), trace(&b));
    assert_eq!(a.cancelled_events, b.cancelled_events);
    if !allow_install {
        assert!(a.cancelled_events.is_empty());
        assert!(
            !a.audit_trace
                .iter()
                .any(|e| e.phase == AuditPhase::Superseded)
        );
    }
    assert_eq!(a.audit_trace, b.audit_trace);
    assert_eq!(a.accepted_commands, b.accepted_commands);
    assert_eq!(a.rejected_commands, b.rejected_commands);
    assert_eq!(a.final_project, b.final_project);
    assert_eq!(a.pcm_sha256, b.pcm_sha256);
    assert_eq!(a.stereo_interleaved, b.stereo_interleaved);
    assert_eq!(a.stereo_interleaved.len(), 1024);
    assert!(a.stereo_interleaved.iter().all(|s| s.is_finite()));
    a
}

fn expect_on(note: u8, note_id: i32) -> EventKind {
    EventKind::NoteOnId {
        channel: 0,
        note,
        note_id,
        velocity: 0.625,
    }
}

fn expect_audio(result: &OfflineReplayResult, first_frame: usize) {
    let (before, after) = result.stereo_interleaved.split_at(first_frame * 2);
    assert!(before.iter().all(|&s| s == 0.0));
    assert!(after[..64].iter().any(|s| s.abs() > 1e-5));
}

fn burst() -> [StampedControllerCall; 5] {
    [
        note(127, 2, 67, -23, true),
        note(127, 2, 60, 42, true),
        note(128, 1, 64, 7, true),
        note(128, 1, 71, -4, true),
        note(129, 0, 67, -23, false),
    ]
}

fn admitted_only() -> OfflineReplayResult {
    let [first, second, _, _, release] = burst();
    let control = replay(&[first, second, release], false);
    assert_eq!(
        (control.accepted_commands, control.rejected_commands),
        (3, 0)
    );
    assert_eq!(
        trace(&control),
        [
            (129, 17, expect_on(67, -23)),
            (129, 17, expect_on(60, 42)),
            (
                129,
                17,
                EventKind::NoteOffId {
                    channel: 0,
                    note: 67,
                    note_id: -23
                }
            ),
        ]
    );
    expect_audio(&control, 129);
    control
}

#[test]
fn g7_real_delivery_control() {
    let control = admitted_only();
    expect_instrument(&control, "/original");
    assert_eq!(
        control
            .audit_trace
            .iter()
            .filter(|e| e.phase == AuditPhase::Acknowledgement && e.accepted)
            .count(),
        3
    );
}

#[test]
fn g7_delivery_window_reserves_release() {
    let control = admitted_only();
    let result = replay(&burst(), false);
    assert_eq!(
        trace(&result),
        trace(&control),
        "accepted={}, rejected={}, audit={:?}",
        result.accepted_commands,
        result.rejected_commands,
        result.audit_trace
    );
    assert_eq!((result.accepted_commands, result.rejected_commands), (3, 2));
    let refusals: Vec<_> = result
        .audit_trace
        .iter()
        .filter(|e| e.phase == AuditPhase::Command && !e.accepted)
        .collect();
    assert_eq!(refusals.len(), 2);
    assert_eq!([refusals[0].command_id, refusals[1].command_id], [3, 4]);
    for entry in refusals {
        assert_eq!(
            entry.event_timing,
            Some(EventTimingAudit {
                call_frame: 128,
                event_offset: 1,
                delivery_frame: 129
            })
        );
        assert!(matches!(
            &entry.violation,
            Some(ScopeViolation::EventWindowSaturated {
                is_release: false,
                used: 2,
                limit: 2,
            })
        ));
    }
    assert_eq!(result.pcm_sha256, control.pcm_sha256);
    assert_eq!(result.final_project, control.final_project);
}

fn expect_off(note: u8, note_id: i32) -> EventKind {
    EventKind::NoteOffId {
        channel: 0,
        note,
        note_id,
    }
}

fn replacement(cut: usize) {
    let old = ScopeGeneration {
        graph_generation: 1,
        timeline_generation: 1,
    };
    let new = ScopeGeneration {
        graph_generation: 2,
        timeline_generation: 1,
    };
    // Fill the next delivery window from the preceding emission window. Submit
    // out of due order, with a tie, to distinguish issue and cancellation order.
    let calls = [
        note(127, 3, 55, -11, true),
        note(127, 2, 58, 31, true),
        note(127, 3, 58, 31, false),
        StampedControllerCall {
            sample_frame: cut,
            method: "install".into(),
            args: vec![instrument("/replacement")],
        },
        note(cut, 196 - cut, 72, 11, true),
        note(cut, 196 - cut, 65, -7, true),
        note(cut, 225 - cut, 72, 11, false),
    ];
    let result = replay(&calls, true);
    expect_instrument(&result, "/replacement");
    assert_eq!((result.accepted_commands, result.rejected_commands), (7, 0));
    let cancelled = |command_id, delivery_frame, kind| CancelledReplayEvent {
        command_id,
        delivery_frame,
        issuing_generation: old,
        superseded_by: new,
        event: TimedEvent {
            node: 17,
            offset: delivery_frame - 127,
            kind,
        },
    };
    let expected = [
        cancelled(2, 129, expect_on(58, 31)),
        cancelled(1, 130, expect_on(55, -11)),
        cancelled(3, 130, expect_off(58, 31)),
    ];
    assert_eq!(result.cancelled_events, expected);
    let audit = &result.audit_trace;
    assert_eq!(audit.len(), 17); // seven command/ACK pairs plus three cancellations
    for (i, event) in expected.iter().enumerate() {
        let entry = &audit[8 + i];
        assert_eq!(entry.phase, AuditPhase::Superseded);
        assert_eq!(entry.command_id, event.command_id);
        assert_eq!(entry.command_kind, "event");
        assert_eq!(entry.generation, new);
        assert!(!entry.accepted);
        assert_eq!(
            entry.violation,
            Some(ScopeViolation::StaleGeneration {
                expected: new,
                observed: old
            })
        );
        assert_eq!(
            entry.event_timing,
            Some(EventTimingAudit {
                call_frame: 127,
                event_offset: event.event.offset,
                delivery_frame: event.delivery_frame
            })
        );
    }
    let due_frames = [
        Some(130),
        Some(129),
        Some(130),
        None,
        Some(196),
        Some(196),
        Some(225),
    ];
    for (i, due) in due_frames.into_iter().enumerate() {
        let start = if i < 4 { 2 * i } else { 2 * i + 3 };
        let cmd = &audit[start];
        let ack = &audit[start + 1];
        assert_eq!(
            (cmd.phase, ack.phase),
            (AuditPhase::Command, AuditPhase::Acknowledgement)
        );
        for entry in [cmd, ack] {
            assert!(entry.accepted && entry.violation.is_none());
            assert_eq!(entry.command_id, i as u64 + 1);
            assert_eq!(entry.generation, if i < 4 { old } else { new });
            assert_eq!(
                entry.command_kind,
                if i == 3 { "replaceGraph" } else { "event" }
            );
        }
        let call_frame = calls[i].sample_frame;
        assert_eq!(
            cmd.event_timing,
            due.map(|delivery_frame| EventTimingAudit {
                call_frame,
                event_offset: delivery_frame - call_frame,
                delivery_frame
            })
        );
    }
    assert_eq!(
        trace(&result),
        [
            (196, 17, expect_on(72, 11)),
            (196, 17, expect_on(65, -7)),
            (225, 17, expect_off(72, 11)),
        ]
    );
    expect_audio(&result, 196);
}

#[test]
fn g7_reused_node_does_not_inherit_pending_attack() {
    replacement(128);
}

#[test]
fn g7_same_frame_cut_reclaims_delivery_slots() {
    replacement(129);
}
