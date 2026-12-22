use rizz_workspace_model::{
    Axis, FloatingRoot, GroupId, LayoutNode, PanelCatalog, PanelId, PanelSpec, Rect, Size,
    SolveOutcome, SplitGroup, TabGroup, ValidationError, WindowId, Workspace, drop_zones,
};

const GENERATED_PANELS: usize = 18;
const GENERATED_FLOATS: usize = 2;
const GENERATED_DEPTH: usize = 8;

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("test size must be valid")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("test rect must be valid")
}

fn tabs(id: u64, members: &[PanelId], active: PanelId) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: members.to_vec(),
        active,
    })
}

fn split(id: u64, axis: Axis, ratio_bp: u16, first: LayoutNode, second: LayoutNode) -> LayoutNode {
    LayoutNode::Split(SplitGroup {
        id: GroupId(id),
        axis,
        ratio_bp,
        first: Box::new(first),
        second: Box::new(second),
    })
}

fn next_group(next: &mut u64) -> u64 {
    let id = *next;
    *next += 1;
    id
}

fn chain_tree(
    depth: usize,
    panel_count: usize,
    next_panel: &mut u64,
    next_group_id: &mut u64,
    ratio_bp: u16,
) -> LayoutNode {
    if depth == 1 {
        let start = *next_panel;
        let members = (start..start + panel_count as u64)
            .map(PanelId)
            .collect::<Vec<_>>();
        *next_panel += panel_count as u64;
        return tabs(next_group(next_group_id), &members, members[0]);
    }

    let leaf_panel = PanelId(*next_panel);
    *next_panel += 1;
    let first = tabs(next_group(next_group_id), &[leaf_panel], leaf_panel);
    let second = chain_tree(
        depth - 1,
        panel_count - 1,
        next_panel,
        next_group_id,
        ratio_bp,
    );
    let axis = if depth.is_multiple_of(2) {
        Axis::Horizontal
    } else {
        Axis::Vertical
    };
    split(next_group(next_group_id), axis, ratio_bp, first, second)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MinimumProfile {
    Zero,
    Tiny,
    Mixed,
    Huge,
    Overflow,
}

fn catalog(panel_count: usize, profile: MinimumProfile) -> PanelCatalog {
    let specs = (1..=panel_count as u64)
        .map(|id| {
            let mixed = [0.0, 0.125, 100.0, 2_048.0][id as usize % 4];
            let minimum = match profile {
                MinimumProfile::Zero => 0.0,
                MinimumProfile::Tiny => 1e-6,
                MinimumProfile::Mixed => mixed,
                MinimumProfile::Huge => 1.0e150,
                MinimumProfile::Overflow => f64::MAX / 2.0,
            };
            PanelSpec {
                id: PanelId(id),
                kind: format!("pathological-{id}"),
                min_size: size(minimum, minimum),
            }
        })
        .collect::<Vec<_>>();
    PanelCatalog::new(specs).expect("generated catalog")
}

fn generated_workspace(float_rect: Rect, ratio_bp: u16) -> Workspace {
    let mut next_panel = 1u64;
    let mut next_group_id = 100u64;
    let main_panel_count = GENERATED_PANELS - GENERATED_FLOATS;
    let main = chain_tree(
        GENERATED_DEPTH,
        main_panel_count,
        &mut next_panel,
        &mut next_group_id,
        ratio_bp,
    );
    let floats = (0..GENERATED_FLOATS)
        .map(|index| {
            let panel = PanelId(next_panel);
            next_panel += 1;
            FloatingRoot {
                window: WindowId(index as u64 + 1),
                rect: rect(
                    float_rect.x() + index as f64 * 32.0,
                    float_rect.y() + index as f64 * 24.0,
                    float_rect.width(),
                    float_rect.height(),
                ),
                root: tabs(next_group(&mut next_group_id), &[panel], panel),
            }
        })
        .collect::<Vec<_>>();
    Workspace::new(main, floats)
}

fn flat_workspace(panel_count: usize) -> (Workspace, PanelCatalog) {
    let members = (1..=panel_count as u64).map(PanelId).collect::<Vec<_>>();
    (
        Workspace::new(tabs(1, &members, members[0]), Vec::new()),
        catalog(panel_count, MinimumProfile::Mixed),
    )
}

fn floating_boundary_workspace(float_count: usize) -> (Workspace, PanelCatalog) {
    let panel_count = float_count + 1;
    let mut next_panel = 2u64;
    let floats = (0..float_count)
        .map(|index| {
            let panel = PanelId(next_panel);
            next_panel += 1;
            FloatingRoot {
                window: WindowId(index as u64 + 1),
                rect: rect(0.0, 0.0, 100.0, 100.0),
                root: tabs(100 + index as u64, &[panel], panel),
            }
        })
        .collect();
    (
        Workspace::new(tabs(1, &[PanelId(1)], PanelId(1)), floats),
        catalog(panel_count, MinimumProfile::Mixed),
    )
}

#[test]
fn wsa_exact_depth_panel_and_float_boundaries_are_corpus_cases() {
    let mut next_panel = 1u64;
    let mut next_group_id = 10u64;
    let valid_depth = chain_tree(8, 8, &mut next_panel, &mut next_group_id, 5_000);
    let workspace = Workspace::new(valid_depth, Vec::new());
    let panels = catalog(8, MinimumProfile::Mixed);
    let metrics = workspace.validate(&panels).expect("depth 8 is valid");
    assert_eq!(metrics.max_depth, 8);

    let mut next_panel = 1u64;
    let mut next_group_id = 10u64;
    let invalid_depth = chain_tree(9, 9, &mut next_panel, &mut next_group_id, 5_000);
    let workspace = Workspace::new(invalid_depth, Vec::new());
    let panels = catalog(9, MinimumProfile::Mixed);
    assert!(matches!(
        workspace.validate(&panels),
        Err(ValidationError::MaxDepthExceeded { depth: 9, .. })
    ));

    let (workspace, panels) = flat_workspace(64);
    assert_eq!(
        workspace
            .validate(&panels)
            .expect("64 panels are valid")
            .panel_count,
        64
    );
    let (workspace, panels) = flat_workspace(65);
    assert_eq!(
        workspace.validate(&panels).unwrap_err(),
        ValidationError::TooManyPanels { count: 65 }
    );

    let (workspace, panels) = floating_boundary_workspace(8);
    workspace
        .validate(&panels)
        .expect("8 floating roots are valid");
    let (workspace, panels) = floating_boundary_workspace(9);
    assert_eq!(
        workspace.validate(&panels).unwrap_err(),
        ValidationError::TooManyFloatingRoots { count: 9 }
    );
}

#[test]
fn wsa_generated_pathological_geometry_corpus_never_emits_partial_geometry() {
    let ratios = [1u16, 17, 5_000, 9_999];
    let viewports = [
        ("zero", rect(0.0, 0.0, 0.0, 0.0)),
        ("tiny", rect(0.0, 0.0, 1.0, 1.0)),
        ("standard", rect(0.0, 0.0, 1_920.0, 1_080.0)),
        ("fractional", rect(0.0, 0.0, 1_919.5, 1_079.25)),
        ("negative", rect(-4_096.0, -2_160.0, 8_192.0, 4_320.0)),
        ("huge-negative", rect(-1.0e150, -1.0e150, 2.0e150, 2.0e150)),
    ];
    let float_rects = [
        ("normal", rect(64.0, 72.0, 900.0, 700.0)),
        ("offscreen-negative", rect(-700.0, -500.0, 900.0, 700.0)),
        ("huge-negative", rect(-1.0e150, -1.0e150, 2.0e150, 2.0e150)),
    ];
    let minimum_profiles = [
        MinimumProfile::Zero,
        MinimumProfile::Tiny,
        MinimumProfile::Mixed,
        MinimumProfile::Huge,
        MinimumProfile::Overflow,
    ];

    let mut case_count = 0usize;
    let mut solved_count = 0usize;
    let mut insufficient_count = 0usize;
    let mut overflow_count = 0usize;
    for ratio_bp in ratios {
        for (viewport_name, viewport) in viewports {
            for (float_name, float_rect) in float_rects {
                for minimum_profile in minimum_profiles {
                    case_count += 1;
                    let case = format!(
                        "ratio={ratio_bp} viewport={viewport_name} float={float_name} minima={minimum_profile:?}"
                    );
                    let panels = catalog(GENERATED_PANELS, minimum_profile);
                    let workspace = generated_workspace(float_rect, ratio_bp);
                    match workspace.validate(&panels) {
                        Ok(metrics) => {
                            assert_eq!(metrics.panel_count, GENERATED_PANELS, "{case}");
                            assert_eq!(metrics.max_depth, GENERATED_DEPTH, "{case}");
                        }
                        Err(ValidationError::MinimumSizeOverflow { .. })
                            if minimum_profile == MinimumProfile::Overflow =>
                        {
                            overflow_count += 1;
                            continue;
                        }
                        Err(error) => panic!("{case}: unexpected validation error: {error}"),
                    }

                    let outcome = workspace
                        .solve(&panels, viewport)
                        .unwrap_or_else(|error| panic!("{case}: unexpected solve error: {error}"));
                    match outcome {
                        SolveOutcome::Solved(solution) => {
                            solved_count += 1;
                            assert_eq!(solution.panels.len(), GENERATED_PANELS, "{case}");
                            assert_eq!(solution.splitters.len(), GENERATED_DEPTH - 1, "{case}");
                            for panel in &solution.panels {
                                assert!(panel.rect.x().is_finite(), "{case}");
                                assert!(panel.rect.y().is_finite(), "{case}");
                                assert!(panel.rect.width().is_finite(), "{case}");
                                assert!(panel.rect.height().is_finite(), "{case}");
                                assert!(panel.rect.width() >= 0.0, "{case}");
                                assert!(panel.rect.height() >= 0.0, "{case}");
                                assert!(
                                    (panel.rect.x() + panel.rect.width()).is_finite(),
                                    "{case}"
                                );
                                assert!(
                                    (panel.rect.y() + panel.rect.height()).is_finite(),
                                    "{case}"
                                );
                            }
                            for splitter in &solution.splitters {
                                assert!(splitter.rect.x().is_finite(), "{case}");
                                assert!(splitter.rect.y().is_finite(), "{case}");
                                assert!(splitter.rect.width().is_finite(), "{case}");
                                assert!(splitter.rect.height().is_finite(), "{case}");
                            }
                            for zone in drop_zones(&solution, Default::default()) {
                                assert!(zone.zone_rect.x().is_finite(), "{case}");
                                assert!(zone.zone_rect.y().is_finite(), "{case}");
                                assert!(zone.zone_rect.width().is_finite(), "{case}");
                                assert!(zone.zone_rect.height().is_finite(), "{case}");
                            }
                        }
                        SolveOutcome::InsufficientSpace(failure) => {
                            insufficient_count += 1;
                            assert!(failure.required.width().is_finite(), "{case}");
                            assert!(failure.required.height().is_finite(), "{case}");
                            assert!(failure.available.width().is_finite(), "{case}");
                            assert!(failure.available.height().is_finite(), "{case}");
                            assert!(
                                failure.required.width() > failure.available.width() + 1e-9
                                    || failure.required.height()
                                        > failure.available.height() + 1e-9,
                                "{case}"
                            );
                        }
                    }
                }
            }
        }
    }

    eprintln!(
        "WSA_COUNTS cases={case_count} solved={solved_count} insufficient={insufficient_count} overflow={overflow_count}"
    );
    assert_eq!(case_count, 360);
    assert_eq!(overflow_count, 72);
    assert_eq!(
        solved_count + insufficient_count + overflow_count,
        case_count
    );
    assert!(solved_count > 0);
    assert!(insufficient_count > 0);
}
