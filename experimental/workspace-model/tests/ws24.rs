use rizz_workspace_model::{
    GeometryRecoveryError, GeometryRecoveryPolicy, MonitorWorkArea, Rect,
    relocate_window_proportionally,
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

fn assert_rect(actual: Rect, x: f64, y: f64, width: f64, height: f64) {
    assert!((actual.x() - x).abs() < 1e-9, "x {} != {x}", actual.x());
    assert!((actual.y() - y).abs() < 1e-9, "y {} != {y}", actual.y());
    assert!(
        (actual.width() - width).abs() < 1e-9,
        "width {} != {width}",
        actual.width()
    );
    assert!(
        (actual.height() - height).abs() < 1e-9,
        "height {} != {height}",
        actual.height()
    );
}

#[test]
fn ws24_shrinking_work_area_scales_origin_and_extents_proportionally() {
    let old = monitor(Some("same"), 0.0, 0.0, 1_000.0, 800.0, 100.0);
    let new = monitor(Some("same"), 0.0, 0.0, 500.0, 400.0, 100.0);
    let result = relocate_window_proportionally(
        rect(100.0, 80.0, 500.0, 400.0),
        &old,
        &[new],
        GeometryRecoveryPolicy::default(),
    )
    .expect("relocation");

    assert_eq!(result.reference_monitor_index, 0);
    assert_eq!(result.reference_monitor_key.as_deref(), Some("same"));
    assert_rect(result.proportional_rect, 50.0, 40.0, 250.0, 200.0);
    assert_rect(result.recovery.rect, 50.0, 40.0, 250.0, 200.0);
    assert!(result.recovery.diagnostics.desired_was_reachable);
}

#[test]
fn ws24_dpi_scale_change_uses_logical_work_areas_before_scaling() {
    let old = monitor(Some("display"), 0.0, 0.0, 1_000.0, 800.0, 100.0);
    let new = monitor(Some("display"), 200.0, 100.0, 1_500.0, 1_200.0, 200.0);
    let result = relocate_window_proportionally(
        rect(100.0, 80.0, 500.0, 400.0),
        &old,
        &[new],
        GeometryRecoveryPolicy::default(),
    )
    .expect("dpi relocation");

    assert_rect(result.proportional_rect, 175.0, 110.0, 375.0, 300.0);
    assert_rect(result.recovery.rect, 175.0, 110.0, 375.0, 300.0);
}

#[test]
fn ws24_stable_key_selects_matching_reference_not_first_new_monitor() {
    let old = monitor(Some("target"), 0.0, 0.0, 1_000.0, 800.0, 100.0);
    let other = monitor(Some("other"), 0.0, 0.0, 500.0, 400.0, 100.0);
    let target = monitor(Some("target"), 1_000.0, 0.0, 500.0, 400.0, 100.0);
    let result = relocate_window_proportionally(
        rect(100.0, 80.0, 500.0, 400.0),
        &old,
        &[other, target],
        GeometryRecoveryPolicy::default(),
    )
    .expect("keyed relocation");

    assert_eq!(result.reference_monitor_index, 1);
    assert_eq!(result.reference_monitor_key.as_deref(), Some("target"));
    assert_rect(result.proportional_rect, 1_050.0, 40.0, 250.0, 200.0);
}

#[test]
fn ws24_missing_key_deterministically_uses_first_valid_new_monitor() {
    let old = monitor(None, 0.0, 0.0, 1_000.0, 800.0, 100.0);
    let invalid = monitor(Some("bad"), 0.0, 0.0, 500.0, 400.0, 0.0);
    let valid = monitor(Some("valid"), 100.0, 50.0, 500.0, 400.0, 100.0);
    let result = relocate_window_proportionally(
        rect(100.0, 80.0, 500.0, 400.0),
        &old,
        &[invalid, valid],
        GeometryRecoveryPolicy::default(),
    )
    .expect("unnamed relocation");

    assert_eq!(result.reference_monitor_index, 1);
    assert_eq!(result.reference_monitor_key.as_deref(), Some("valid"));
    assert_rect(result.proportional_rect, 150.0, 90.0, 250.0, 200.0);
}

#[test]
fn ws24_offscreen_proportional_rect_is_preserved_then_recovered_by_ws14() {
    let old = monitor(Some("same"), 0.0, 0.0, 1_000.0, 800.0, 100.0);
    let new = monitor(Some("same"), 0.0, 0.0, 500.0, 400.0, 100.0);
    let result = relocate_window_proportionally(
        rect(-950.0, 80.0, 500.0, 400.0),
        &old,
        &[new],
        GeometryRecoveryPolicy::default(),
    )
    .expect("offscreen relocation");

    assert_rect(result.proportional_rect, -475.0, 40.0, 250.0, 200.0);
    assert_rect(result.recovery.rect, 0.0, 40.0, 250.0, 200.0);
    assert!(!result.recovery.diagnostics.desired_was_reachable);
    assert!(result.recovery.diagnostics.moved);
    assert!(!result.recovery.diagnostics.resized);
}

#[test]
fn ws24_full_area_window_stays_proportionally_full_area() {
    let old = monitor(Some("same"), 0.0, 0.0, 1_000.0, 800.0, 100.0);
    let new = monitor(Some("same"), 0.0, 0.0, 500.0, 400.0, 100.0);
    let result = relocate_window_proportionally(
        rect(0.0, 0.0, 1_000.0, 800.0),
        &old,
        &[new],
        GeometryRecoveryPolicy::default(),
    )
    .expect("full relocation");

    assert_rect(result.proportional_rect, 0.0, 0.0, 500.0, 400.0);
    assert_rect(result.recovery.rect, 0.0, 0.0, 500.0, 400.0);
}

#[test]
fn ws24_invalid_old_or_new_monitor_geometry_is_explicit() {
    let valid = monitor(Some("same"), 0.0, 0.0, 1_000.0, 800.0, 100.0);
    let invalid = monitor(Some("same"), 0.0, 0.0, 1_000.0, 800.0, 0.0);
    let desired = rect(0.0, 0.0, 100.0, 100.0);
    assert_eq!(
        relocate_window_proportionally(
            desired,
            &invalid,
            std::slice::from_ref(&valid),
            GeometryRecoveryPolicy::default()
        ),
        Err(GeometryRecoveryError::NoUsableMonitor)
    );
    assert_eq!(
        relocate_window_proportionally(
            desired,
            &valid,
            &[invalid],
            GeometryRecoveryPolicy::default()
        ),
        Err(GeometryRecoveryError::NoUsableMonitor)
    );
}
