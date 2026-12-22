use rizz_workspace_model::{
    GeometryRecoveryError, GeometryRecoveryPolicy, MonitorWorkArea, Rect, recover_window_geometry,
};

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("valid rect")
}

fn monitor(
    key: Option<&str>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    scale: f64,
) -> MonitorWorkArea {
    MonitorWorkArea {
        key: key.map(str::to_owned),
        physical_work_area: rect(x, y, width, height),
        scale_percent: scale,
    }
}

fn policy() -> GeometryRecoveryPolicy {
    GeometryRecoveryPolicy::default()
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-8,
        "expected {expected}, got {actual}"
    );
}

fn assert_rect(actual: Rect, x: f64, y: f64, width: f64, height: f64) {
    assert_close(actual.x(), x);
    assert_close(actual.y(), y);
    assert_close(actual.width(), width);
    assert_close(actual.height(), height);
}

#[test]
fn ws14_reachable_window_is_retained_with_negative_origin_and_dpi_monitor() {
    let monitors = vec![
        monitor(Some("left"), -1_920.0, 0.0, 1_920.0, 1_080.0, 100.0),
        monitor(Some("right"), 0.0, 0.0, 2_560.0, 1_440.0, 150.0),
    ];
    let desired = rect(100.0, 100.0, 400.0, 300.0);

    let recovered = recover_window_geometry(desired, Some("right"), &monitors, policy())
        .expect("reachable window recovers");

    assert_eq!(recovered.rect, desired);
    assert_eq!(recovered.monitor_index, 1);
    assert_eq!(recovered.monitor_key.as_deref(), Some("right"));
    assert!(recovered.diagnostics.desired_was_reachable);
    assert!(recovered.diagnostics.preferred_key_matched);
    assert!(!recovered.diagnostics.moved);
    assert!(!recovered.diagnostics.resized);
    assert!(!recovered.diagnostics.fallback_monitor_used);
}

#[test]
fn ws14_body_visible_but_title_above_work_area_is_recovered() {
    let monitors = vec![monitor(
        Some("display"),
        -1_920.0,
        0.0,
        1_920.0,
        1_080.0,
        100.0,
    )];
    let desired = rect(-1_000.0, -100.0, 400.0, 200.0);

    let recovered = recover_window_geometry(desired, Some("display"), &monitors, policy())
        .expect("title recovery");

    assert_rect(recovered.rect, -1_000.0, 0.0, 400.0, 200.0);
    assert!(!recovered.diagnostics.desired_was_reachable);
    assert!(recovered.diagnostics.moved);
    assert!(!recovered.diagnostics.resized);
    assert!(!recovered.diagnostics.fallback_monitor_used);
}

#[test]
fn ws14_disconnected_preferred_monitor_uses_negative_origin_high_dpi_fallback() {
    let monitors = vec![monitor(
        Some("current"),
        -2_560.0,
        0.0,
        2_560.0,
        1_440.0,
        150.0,
    )];
    let desired = rect(5_000.0, 500.0, 800.0, 600.0);

    let recovered = recover_window_geometry(desired, Some("old-display"), &monitors, policy())
        .expect("disconnected monitor recovery");
    let logical_origin = -2_560.0 * 100.0 / 150.0;
    let logical_width = 2_560.0 * 100.0 / 150.0;

    assert_close(recovered.rect.x(), logical_origin + (logical_width - 800.0));
    assert_close(recovered.rect.y(), 960.0 - 600.0);
    assert_close(recovered.rect.width(), 800.0);
    assert_close(recovered.rect.height(), 600.0);
    assert_eq!(recovered.monitor_key.as_deref(), Some("current"));
    assert!(recovered.diagnostics.preferred_monitor_disconnected);
    assert!(recovered.diagnostics.fallback_monitor_used);
    assert!(recovered.diagnostics.moved);
    assert!(!recovered.diagnostics.resized);
}

#[test]
fn ws14_oversized_and_zero_sized_windows_are_bounded_to_work_area() {
    let monitors = vec![monitor(Some("small"), 0.0, 0.0, 1_000.0, 700.0, 100.0)];

    let oversized = recover_window_geometry(
        rect(5_000.0, 100.0, 2_000.0, 1_500.0),
        Some("small"),
        &monitors,
        policy(),
    )
    .expect("oversized recovery");
    assert_rect(oversized.rect, 0.0, 0.0, 1_000.0, 700.0);
    assert!(oversized.diagnostics.resized);
    assert!(oversized.diagnostics.moved);

    let zero = recover_window_geometry(
        rect(5_000.0, 5_000.0, 0.0, 0.0),
        Some("small"),
        &monitors,
        policy(),
    )
    .expect("zero-sized recovery");
    assert_rect(zero.rect, 952.0, 676.0, 48.0, 24.0);
    assert!(zero.diagnostics.resized);
    assert!(zero.diagnostics.moved);
}

#[test]
fn ws14_duplicate_preferred_keys_choose_first_deterministically_and_report() {
    let monitors = vec![
        monitor(Some("duplicate"), 0.0, 0.0, 500.0, 500.0, 100.0),
        monitor(Some("duplicate"), 1_000.0, 0.0, 500.0, 500.0, 100.0),
    ];

    let recovered = recover_window_geometry(
        rect(5_000.0, 100.0, 300.0, 200.0),
        Some("duplicate"),
        &monitors,
        policy(),
    )
    .expect("duplicate key recovery");

    assert_eq!(recovered.monitor_index, 0);
    assert_rect(recovered.rect, 200.0, 100.0, 300.0, 200.0);
    assert!(recovered.diagnostics.preferred_key_matched);
    assert!(recovered.diagnostics.duplicate_preferred_key);
    assert!(!recovered.diagnostics.fallback_monitor_used);
}

#[test]
fn ws14_missing_monitor_identity_never_false_matches_and_is_diagnostic() {
    let monitors = vec![monitor(None, 0.0, 0.0, 800.0, 600.0, 100.0)];

    let recovered = recover_window_geometry(
        rect(2_000.0, 100.0, 300.0, 200.0),
        None,
        &monitors,
        policy(),
    )
    .expect("missing identity recovery");

    assert_eq!(recovered.monitor_index, 0);
    assert_eq!(recovered.monitor_key, None);
    assert!(recovered.diagnostics.preferred_key_missing);
    assert!(!recovered.diagnostics.preferred_key_matched);
    assert!(!recovered.diagnostics.preferred_monitor_disconnected);
    assert!(recovered.diagnostics.fallback_monitor_used);
}

#[test]
fn ws14_invalid_monitors_are_counted_and_no_usable_monitor_is_explicit() {
    let invalid = vec![
        monitor(Some("bad-scale"), 0.0, 0.0, 800.0, 600.0, 0.0),
        monitor(Some("zero"), 0.0, 0.0, 0.0, 600.0, 100.0),
    ];
    assert_eq!(
        recover_window_geometry(rect(0.0, 0.0, 100.0, 100.0), None, &invalid, policy()),
        Err(GeometryRecoveryError::NoUsableMonitor)
    );

    let mut monitors = invalid;
    monitors.push(monitor(Some("good"), 0.0, 0.0, 800.0, 600.0, 100.0));
    let recovered = recover_window_geometry(
        rect(2_000.0, 100.0, 100.0, 100.0),
        Some("good"),
        &monitors,
        policy(),
    )
    .expect("valid monitor remains usable");
    assert_eq!(recovered.monitor_index, 2);
    assert_eq!(recovered.diagnostics.monitor_count, 3);
    assert_eq!(recovered.diagnostics.valid_monitor_count, 1);
    assert_eq!(recovered.diagnostics.invalid_monitor_count, 2);
}

#[test]
fn ws14_small_fully_visible_window_is_reachable_without_forced_resize() {
    let monitors = vec![monitor(Some("display"), 0.0, 0.0, 800.0, 600.0, 100.0)];
    let desired = rect(100.0, 100.0, 20.0, 20.0);

    let recovered = recover_window_geometry(desired, Some("display"), &monitors, policy())
        .expect("small reachable window");

    assert_eq!(recovered.rect, desired);
    assert!(recovered.diagnostics.desired_was_reachable);
    assert!(!recovered.diagnostics.resized);
}

#[test]
fn ws14_invalid_policy_is_explicit() {
    let monitors = vec![monitor(Some("display"), 0.0, 0.0, 800.0, 600.0, 100.0)];
    let invalid = GeometryRecoveryPolicy {
        title_height: 0.0,
        minimum_title_width: 48.0,
        minimum_title_height: 8.0,
    };
    assert_eq!(
        recover_window_geometry(rect(0.0, 0.0, 100.0, 100.0), None, &monitors, invalid),
        Err(GeometryRecoveryError::InvalidPolicy {
            reason: "title height must be finite and positive"
        })
    );
}
