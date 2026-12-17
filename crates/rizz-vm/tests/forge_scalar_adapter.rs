use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::params::Taper;
use rizz_vm::forge::control::{Gesture, Role, ScalarGestureEnd, ScalarTransaction};
use rizz_vm::forge::{Draft, Target};
use serde_json::json;

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 7,
    }
}

fn draft() -> Draft {
    Draft::new(target(), json!({"version":1,"set":{}})).unwrap()
}

const CONTROLS: [(&str, &str, Role); 3] = [
    ("filter1.cutoff", "Cutoff", Role::Slider),
    ("osc1.pos", "Position", Role::Slider),
    ("filter1.mode", "Mode", Role::Choice),
];

#[test]
fn adapter_binds_log_linear_and_discrete_scalars_to_actual_draft() {
    let d = draft();

    for (key, caption, role) in CONTROLS {
        let tx = ScalarTransaction::begin(&d, key).unwrap_or_else(|| panic!("missing {key}"));
        let control = tx.control();
        assert_eq!(control.key(), key);
        assert_eq!(control.role(), role);
        assert_eq!(
            control.accessibility_label(caption),
            format!("{caption} · {key}")
        );
        assert!(!control.accessibility_help().is_empty());
        assert!(control.normalized_step() > 0.);
        match key {
            "filter1.cutoff" => {
                assert!(matches!(control.descriptor().taper, Taper::Log));
                assert_eq!(control.normalized_step(), 0.01);
                assert_eq!(control.readout(), "1.000 kHz");
            }
            "osc1.pos" => {
                assert!(matches!(control.descriptor().taper, Taper::Linear));
                assert_eq!(control.normalized_step(), 0.01);
                assert_eq!(control.readout(), "0.000");
            }
            "filter1.mode" => {
                assert!(matches!(control.descriptor().taper, Taper::Choice(_)));
                assert_eq!(control.normalized_step(), 0.125);
                assert_eq!(control.readout(), "low");
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn text_keyboard_and_accessibility_inputs_share_canonical_control_behavior() {
    for (key, ..) in CONTROLS {
        let mut d = draft();
        let mut tx = ScalarTransaction::begin(&d, key).unwrap();
        let before = tx.control().normalized();
        let displayed = tx.control().readout();

        assert!(
            !tx.change(&mut d, Gesture::Type(displayed)).unwrap(),
            "{key} displayed text should round-trip as a no-op"
        );
        assert!(
            !tx.change(&mut d, Gesture::SetPosition(before)).unwrap(),
            "{key} accessible direct-value input should round-trip as a no-op"
        );

        // Keyboard arrows and assistive increment/decrement both use this same
        // canonical Step unit in host adapters.
        assert!(tx.change(&mut d, Gesture::Step(1.)).unwrap(), "{key}");
        match key {
            "filter1.cutoff" | "osc1.pos" => {
                assert!((tx.control().normalized() - before - 0.01).abs() < 1e-12);
            }
            "filter1.mode" => {
                assert_eq!(d.value(key), Some(json!("band")));
                assert_eq!(tx.control().readout(), "band");
            }
            _ => unreachable!(),
        }
        assert_eq!(
            tx.commit(),
            ScalarGestureEnd::Commit { changed: true },
            "{key}"
        );
    }
}

#[test]
fn text_entry_accepts_physical_units_and_exact_discrete_labels() {
    for (key, text, expected) in [
        ("filter1.cutoff", "2 kHz", "2.000 kHz"),
        ("osc1.pos", "0.625", "0.625"),
        ("filter1.mode", "high", "high"),
    ] {
        let mut d = draft();
        let mut tx = ScalarTransaction::begin(&d, key).unwrap();
        assert!(
            tx.change(&mut d, Gesture::Type(text.into())).unwrap(),
            "{key}"
        );
        assert_eq!(tx.control().readout(), expected, "{key}");
        assert_eq!(
            tx.commit(),
            ScalarGestureEnd::Commit { changed: true },
            "{key}"
        );
    }
}

#[test]
fn reset_and_exact_round_trips_report_noop() {
    for (key, ..) in CONTROLS {
        let mut d = draft();
        let mut tx = ScalarTransaction::begin(&d, key).unwrap();
        let baseline = tx.control().value().clone();

        assert!(tx.change(&mut d, Gesture::Step(1.)).unwrap(), "{key}");
        assert!(tx.change(&mut d, Gesture::Reset).unwrap(), "{key}");
        assert_eq!(tx.control().value(), &baseline, "{key}");
        assert!(
            !tx.change(&mut d, Gesture::Reset).unwrap(),
            "{key} repeated reset should be a no-op"
        );
        assert_eq!(
            tx.commit(),
            ScalarGestureEnd::Commit { changed: false },
            "{key} exact round trip should not produce a host edit"
        );
    }
}

#[test]
fn commit_and_cancel_restore_only_the_gesture_scalar() {
    for (key, ..) in CONTROLS {
        let mut d = draft();
        d.set_plain("osc2.pos", 0.25).unwrap();

        let mut committed = ScalarTransaction::begin(&d, key).unwrap();
        assert!(committed.change(&mut d, Gesture::Step(1.)).unwrap());
        assert_eq!(
            committed.commit(),
            ScalarGestureEnd::Commit { changed: true },
            "{key}"
        );

        d.set_plain("osc2.pos", 0.3).unwrap();
        let last_before_cancel = d.last_touched();
        let baseline = d.value(key).unwrap();
        let mut cancelled = ScalarTransaction::begin(&d, key).unwrap();
        assert!(cancelled.change(&mut d, Gesture::Step(1.)).unwrap());
        assert_eq!(
            cancelled.cancel(&mut d).unwrap(),
            ScalarGestureEnd::Cancel { restored: true },
            "{key}"
        );
        assert_eq!(d.value(key), Some(baseline), "{key}");
        assert_eq!(d.value("osc2.pos"), Some(json!(0.3)), "{key}");
        assert_eq!(d.last_touched(), last_before_cancel, "{key}");

        let mut noop = ScalarTransaction::begin(&d, key).unwrap();
        let position = noop.control().normalized();
        assert!(!noop.change(&mut d, Gesture::SetPosition(position)).unwrap());
        assert_eq!(
            noop.cancel(&mut d).unwrap(),
            ScalarGestureEnd::Cancel { restored: false },
            "{key}"
        );
    }
}

#[test]
fn cancel_exact_round_trip_restores_metadata_without_wire_restore() {
    let mut d = draft();
    d.set_plain("osc2.pos", 0.25).unwrap();
    let last_before = d.last_touched();
    let mut tx = ScalarTransaction::begin(&d, "filter1.cutoff").unwrap();
    let start = tx.control().normalized();
    let baseline = tx.control().value().clone();

    assert!(tx.change(&mut d, Gesture::Step(1.)).unwrap());
    assert!(
        tx.change(&mut d, Gesture::SetPosition(start)).unwrap(),
        "returning to the exact start should mutate the in-progress value"
    );
    assert_eq!(tx.control().value(), &baseline);
    assert_eq!(
        tx.cancel(&mut d).unwrap(),
        ScalarGestureEnd::Cancel { restored: false }
    );
    assert_eq!(d.value("filter1.cutoff"), Some(baseline));
    assert_eq!(d.last_touched(), last_before);
}
