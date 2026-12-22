use rizz_workspace_model::{
    DropClientSurface, DropEdge, DropRouteOutcome, DropRoutingError, DropSurfaceState,
    DropZoneKind, DropZonePolicy, GroupId, LayoutSolution, PanelId, PanelRect, Rect, WindowId,
    route_drop_position,
};

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("valid rect")
}

fn solution(window: WindowId, group: GroupId, rect: Rect) -> LayoutSolution {
    LayoutSolution {
        panels: vec![PanelRect {
            panel: PanelId(group.0),
            group,
            window,
            rect,
            active: true,
        }],
        splitters: Vec::new(),
        split_groups: Vec::new(),
    }
}

fn surface<'a>(
    window: WindowId,
    client_rect: Rect,
    origin_x: f64,
    origin_y: f64,
    scale: f64,
    state: DropSurfaceState,
    solution: &'a LayoutSolution,
) -> DropClientSurface<'a> {
    DropClientSurface {
        window,
        client_rect,
        logical_origin_x: origin_x,
        logical_origin_y: origin_y,
        scale_percent: scale,
        state,
        solution,
    }
}

fn policy() -> DropZonePolicy {
    DropZonePolicy::default()
}

fn routed(outcome: DropRouteOutcome) -> rizz_workspace_model::RoutedDrop {
    let DropRouteOutcome::Routed(routed) = outcome else {
        panic!("expected routed outcome, got {outcome:?}")
    };
    routed
}

#[test]
fn ws15_cross_dpi_shared_seam_is_half_open_and_deterministic() {
    let right_solution = solution(WindowId::MAIN, GroupId(10), rect(0.0, 0.0, 400.0, 400.0));
    let left_solution = solution(WindowId(1), GroupId(20), rect(0.0, 0.0, 400.0, 400.0));
    let surfaces = vec![
        surface(
            WindowId::MAIN,
            rect(600.0, 0.0, 600.0, 600.0),
            0.0,
            0.0,
            100.0,
            DropSurfaceState::Active,
            &right_solution,
        ),
        surface(
            WindowId(1),
            rect(0.0, 0.0, 600.0, 600.0),
            0.0,
            0.0,
            150.0,
            DropSurfaceState::Active,
            &left_solution,
        ),
    ];

    let seam = routed(route_drop_position(600.0, 100.0, &surfaces, policy()).expect("seam route"));
    assert_eq!(seam.window, WindowId::MAIN);
    assert_eq!(seam.surface_index, 0);
    assert!((seam.logical_x - 0.0).abs() <= 1e-9);
    assert!((seam.logical_y - 100.0).abs() <= 1e-9);
    assert_eq!(
        seam.zone.expect("right seam zone").target.kind,
        DropZoneKind::Edge(DropEdge::Left)
    );

    let left = routed(route_drop_position(599.0, 100.0, &surfaces, policy()).expect("left route"));
    assert_eq!(left.window, WindowId(1));
    assert!((left.logical_x - (599.0 * 100.0 / 150.0)).abs() <= 1e-9);
    assert_eq!(
        left.zone.expect("left zone").target.kind,
        DropZoneKind::Edge(DropEdge::Right)
    );
}

#[test]
fn ws15_front_surface_occludes_rear_even_without_a_zone_and_clipping_routes_rear() {
    let rear_solution = solution(WindowId::MAIN, GroupId(10), rect(0.0, 0.0, 800.0, 800.0));
    let front_solution = solution(WindowId(1), GroupId(20), rect(0.0, 0.0, 50.0, 50.0));
    let surfaces = vec![
        surface(
            WindowId::MAIN,
            rect(0.0, 0.0, 800.0, 800.0),
            0.0,
            0.0,
            100.0,
            DropSurfaceState::Active,
            &rear_solution,
        ),
        surface(
            WindowId(1),
            rect(400.0, 0.0, 400.0, 800.0),
            0.0,
            0.0,
            100.0,
            DropSurfaceState::Active,
            &front_solution,
        ),
    ];

    let occluded =
        routed(route_drop_position(600.0, 400.0, &surfaces, policy()).expect("occluded route"));
    assert_eq!(occluded.window, WindowId(1));
    assert!(occluded.zone.is_none(), "front surface occludes rear zone");

    let clipped =
        routed(route_drop_position(300.0, 400.0, &surfaces, policy()).expect("rear route"));
    assert_eq!(clipped.window, WindowId::MAIN);
    assert_eq!(clipped.zone.expect("rear zone").target.group, GroupId(10));
}

#[test]
fn ws15_origin_and_scale_transform_is_exact() {
    let floated = solution(WindowId(1), GroupId(20), rect(0.0, 0.0, 400.0, 400.0));
    let surfaces = vec![surface(
        WindowId(1),
        rect(400.0, 100.0, 600.0, 600.0),
        50.0,
        60.0,
        150.0,
        DropSurfaceState::Active,
        &floated,
    )];

    let routed =
        routed(route_drop_position(500.0, 220.0, &surfaces, policy()).expect("scaled route"));
    assert!((routed.logical_x - (50.0 + 100.0 * 100.0 / 150.0)).abs() <= 1e-9);
    assert!((routed.logical_y - (60.0 + 120.0 * 100.0 / 150.0)).abs() <= 1e-9);
    assert_eq!(routed.zone.expect("scaled zone").target.window, WindowId(1));
}

#[test]
fn ws15_hidden_is_transparent_but_stale_front_surface_occludes_without_hit() {
    let rear_solution = solution(WindowId::MAIN, GroupId(10), rect(0.0, 0.0, 800.0, 800.0));
    let front_solution = solution(WindowId(1), GroupId(20), rect(0.0, 0.0, 800.0, 800.0));
    let make_surfaces = |state| {
        vec![
            surface(
                WindowId::MAIN,
                rect(0.0, 0.0, 800.0, 800.0),
                0.0,
                0.0,
                100.0,
                DropSurfaceState::Active,
                &rear_solution,
            ),
            surface(
                WindowId(1),
                rect(0.0, 0.0, 800.0, 800.0),
                0.0,
                0.0,
                100.0,
                state,
                &front_solution,
            ),
        ]
    };

    let hidden = make_surfaces(DropSurfaceState::Hidden);
    let hidden_route =
        routed(route_drop_position(400.0, 400.0, &hidden, policy()).expect("hidden route"));
    assert_eq!(hidden_route.window, WindowId::MAIN);
    assert!(hidden_route.zone.is_some());

    let stale = make_surfaces(DropSurfaceState::Stale);
    assert_eq!(
        route_drop_position(400.0, 400.0, &stale, policy()).expect("stale route"),
        DropRouteOutcome::StaleSurface {
            window: WindowId(1),
            surface_index: 1
        }
    );
}

#[test]
fn ws15_invalid_active_surface_is_error_but_excluded_states_are_not_converted() {
    let solution = solution(WindowId::MAIN, GroupId(10), rect(0.0, 0.0, 100.0, 100.0));
    let active = vec![surface(
        WindowId::MAIN,
        rect(0.0, 0.0, 100.0, 100.0),
        0.0,
        0.0,
        0.0,
        DropSurfaceState::Active,
        &solution,
    )];
    assert_eq!(
        route_drop_position(10.0, 10.0, &active, policy()),
        Err(DropRoutingError::InvalidSurface {
            window: WindowId::MAIN,
            reason: "scale must be finite and positive"
        })
    );

    let stale = vec![surface(
        WindowId::MAIN,
        rect(0.0, 0.0, 100.0, 100.0),
        0.0,
        0.0,
        0.0,
        DropSurfaceState::Stale,
        &solution,
    )];
    assert_eq!(
        route_drop_position(10.0, 10.0, &stale, policy()).expect("stale not converted"),
        DropRouteOutcome::StaleSurface {
            window: WindowId::MAIN,
            surface_index: 0
        }
    );
}

#[test]
fn ws15_no_surface_nonfinite_point_and_wrong_window_solution_are_explicit() {
    let solution = solution(WindowId(9), GroupId(90), rect(0.0, 0.0, 100.0, 100.0));
    let surfaces = vec![surface(
        WindowId::MAIN,
        rect(0.0, 0.0, 100.0, 100.0),
        0.0,
        0.0,
        100.0,
        DropSurfaceState::Active,
        &solution,
    )];

    assert_eq!(
        route_drop_position(200.0, 10.0, &surfaces, policy()).expect("outside"),
        DropRouteOutcome::NoSurface
    );
    assert_eq!(
        route_drop_position(f64::NAN, 10.0, &surfaces, policy()).expect("nonfinite"),
        DropRouteOutcome::NoSurface
    );
    let inside = routed(route_drop_position(10.0, 10.0, &surfaces, policy()).expect("inside"));
    assert_eq!(inside.window, WindowId::MAIN);
    assert!(
        inside.zone.is_none(),
        "zones owned by another window must not hit through the routed client"
    );
}
