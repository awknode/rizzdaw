use rizz_workspace_model::{
    Axis, FloatingRoot, GeometryError, GeometryField, GroupId, LayoutNode, PanelCatalog, PanelId,
    PanelSpec, Rect, Size, SolveOutcome, SplitGroup, TabGroup, ValidationError, WindowId,
    Workspace, logical_size_from_physical,
};

const ARRANGE: PanelId = PanelId(1);
const NOTES: PanelId = PanelId(2);
const AUTOMATION: PanelId = PanelId(3);
const FORGE: PanelId = PanelId(4);
const MIXER: PanelId = PanelId(5);
const DEVICES: PanelId = PanelId(6);

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("test size must be valid")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("test rect must be valid")
}

fn spec(id: PanelId, kind: &str, width: f64, height: f64) -> PanelSpec {
    PanelSpec {
        id,
        kind: kind.to_owned(),
        min_size: size(width, height),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![
        spec(ARRANGE, "arrange", 960.0, 300.0),
        spec(NOTES, "notes", 720.0, 420.0),
        spec(AUTOMATION, "automation", 680.0, 360.0),
        spec(FORGE, "forge", 640.0, 480.0),
        spec(MIXER, "mixer", 360.0, 240.0),
        spec(DEVICES, "devices", 400.0, 260.0),
    ])
    .expect("fixture catalog")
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

fn fixture() -> (Workspace, PanelCatalog) {
    let arrange = tabs(10, &[ARRANGE], ARRANGE);
    let notes_and_automation = tabs(12, &[NOTES, AUTOMATION], NOTES);
    let forge = tabs(13, &[FORGE], FORGE);
    let bottom = split(11, Axis::Horizontal, 5_000, notes_and_automation, forge);
    let main = split(9, Axis::Vertical, 3_500, arrange, bottom);

    let mixer = tabs(21, &[MIXER], MIXER);
    let devices = tabs(22, &[DEVICES], DEVICES);
    let floating_split = split(20, Axis::Horizontal, 4_500, mixer, devices);
    let floating = FloatingRoot {
        window: WindowId(1),
        rect: rect(64.0, 72.0, 900.0, 400.0),
        root: floating_split,
    };

    (Workspace::new(main, vec![floating]), catalog())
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

fn solved(
    workspace: &Workspace,
    catalog: &PanelCatalog,
    width: f64,
    height: f64,
) -> rizz_workspace_model::LayoutSolution {
    match workspace
        .solve(catalog, rect(0.0, 0.0, width, height))
        .expect("fixture validates")
    {
        SolveOutcome::Solved(solution) => solution,
        SolveOutcome::InsufficientSpace(failure) => {
            panic!("unexpected compact failure: {failure:?}")
        }
    }
}

#[test]
fn ws01_fixture_nested_minima_are_host_supplied() {
    let (workspace, panels) = fixture();
    let metrics = workspace.validate(&panels).expect("valid fixture");

    assert_eq!(metrics.panel_count, 6);
    assert_eq!(metrics.max_depth, 3);
    assert_close(metrics.main_minimum.width(), 1360.0);
    assert_close(metrics.main_minimum.height(), 780.0);
    let floating_minimum = metrics
        .floating_minimums
        .get(&WindowId(1))
        .copied()
        .expect("floating minimum");
    assert_close(floating_minimum.width(), 760.0);
    assert_close(floating_minimum.height(), 260.0);
}

#[test]
fn ws01_fixture_solves_partitioned_panel_and_splitter_rects() {
    let (workspace, panels) = fixture();
    let solution = solved(&workspace, &panels, 1920.0, 1080.0);

    assert_eq!(solution.panels.len(), 6);
    assert_eq!(solution.splitters.len(), 3);

    let arrange = solution.panel_rect(ARRANGE).expect("arrange rect");
    assert_rect(arrange.rect, 0.0, 0.0, 1920.0, 378.0);
    assert!(arrange.active);
    assert_eq!(arrange.window, WindowId::MAIN);

    let notes = solution.panel_rect(NOTES).expect("notes rect");
    assert_rect(notes.rect, 0.0, 378.0, 960.0, 702.0);
    assert!(notes.active);

    let automation = solution.panel_rect(AUTOMATION).expect("automation rect");
    assert_rect(automation.rect, 0.0, 378.0, 960.0, 702.0);
    assert!(!automation.active);

    let forge = solution.panel_rect(FORGE).expect("forge rect");
    assert_rect(forge.rect, 960.0, 378.0, 960.0, 702.0);

    let mixer = solution.panel_rect(MIXER).expect("mixer rect");
    assert_rect(mixer.rect, 64.0, 72.0, 405.0, 400.0);
    assert_eq!(mixer.window, WindowId(1));

    let devices = solution.panel_rect(DEVICES).expect("devices rect");
    assert_rect(devices.rect, 469.0, 72.0, 495.0, 400.0);

    let main_splitter = solution.splitter_rect(GroupId(9)).expect("main splitter");
    assert_rect(main_splitter.rect, 0.0, 375.0, 1920.0, 6.0);
    let bottom_splitter = solution
        .splitter_rect(GroupId(11))
        .expect("bottom splitter");
    assert_rect(bottom_splitter.rect, 957.0, 378.0, 6.0, 702.0);
    let floating_splitter = solution
        .splitter_rect(GroupId(20))
        .expect("floating splitter");
    assert_rect(floating_splitter.rect, 466.0, 72.0, 6.0, 400.0);

    let repeated = solved(&workspace, &panels, 1920.0, 1080.0);
    assert_eq!(solution, repeated);
}

#[test]
fn ws01_nested_minima_override_ratios_at_compact_but_feasible_sizes() {
    let (workspace, panels) = fixture();
    let solution = solved(&workspace, &panels, 1360.0, 780.0);

    let arrange = solution.panel_rect(ARRANGE).expect("arrange rect");
    assert_rect(arrange.rect, 0.0, 0.0, 1360.0, 300.0);
    let notes = solution.panel_rect(NOTES).expect("notes rect");
    assert_rect(notes.rect, 0.0, 300.0, 720.0, 480.0);
    let forge = solution.panel_rect(FORGE).expect("forge rect");
    assert_rect(forge.rect, 720.0, 300.0, 640.0, 480.0);
}

#[test]
fn ws01_resizing_preserves_ratio_when_minima_are_satisfied() {
    let (workspace, panels) = fixture();
    let small = solved(&workspace, &panels, 1920.0, 1080.0);
    let large = solved(&workspace, &panels, 2560.0, 1440.0);

    assert_close(small.panel_rect(NOTES).expect("notes").rect.width(), 960.0);
    assert_close(large.panel_rect(NOTES).expect("notes").rect.width(), 1280.0);
    assert_close(
        small.panel_rect(ARRANGE).expect("arrange").rect.height(),
        378.0,
    );
    assert_close(
        large.panel_rect(ARRANGE).expect("arrange").rect.height(),
        504.0,
    );
}

#[test]
fn ws01_scale_matrix_and_deterministic_compact_failure() {
    let (workspace, panels) = fixture();

    for physical_width in [1920.0, 2560.0] {
        for scale_percent in [100.0, 125.0, 150.0] {
            let logical = logical_size_from_physical(
                physical_width,
                physical_width * 9.0 / 16.0,
                scale_percent,
            )
            .expect("valid scale matrix input");
            let outcome = workspace
                .solve(&panels, rect(0.0, 0.0, logical.width(), logical.height()))
                .expect("fixture validates");

            if physical_width == 1920.0 && scale_percent == 150.0 {
                let SolveOutcome::InsufficientSpace(failure) = outcome else {
                    panic!("1920x1080 at 150% must be compact");
                };
                assert_eq!(failure.window, WindowId::MAIN);
                assert_close(failure.required.width(), 1360.0);
                assert_close(failure.required.height(), 780.0);
                assert_close(failure.available.width(), 1280.0);
                assert_close(failure.available.height(), 720.0);
            } else {
                let SolveOutcome::Solved(solution) = outcome else {
                    panic!(
                        "{physical_width}x{} at {scale_percent}% must fit",
                        physical_width * 9.0 / 16.0
                    );
                };
                assert_eq!(solution.panels.len(), 6);
                assert!(
                    solution
                        .panels
                        .iter()
                        .all(|panel| panel.rect.width().is_finite()
                            && panel.rect.height().is_finite())
                );
            }
        }
    }
}

#[test]
fn ws01_rejects_invalid_topology_before_use() {
    let (_, panels) = fixture();

    let repeated = Workspace::new(
        split(
            30,
            Axis::Horizontal,
            5_000,
            tabs(31, &[NOTES], NOTES),
            tabs(32, &[NOTES], NOTES),
        ),
        Vec::new(),
    );
    assert_eq!(
        repeated.validate(&panels),
        Err(ValidationError::RepeatedPanelOwnership { panel: NOTES })
    );

    let empty = Workspace::new(tabs(33, &[], NOTES), Vec::new());
    assert_eq!(
        empty.validate(&panels),
        Err(ValidationError::EmptyTabGroup { group: GroupId(33) })
    );

    let bad_active = Workspace::new(tabs(34, &[NOTES], AUTOMATION), Vec::new());
    assert_eq!(
        bad_active.validate(&panels),
        Err(ValidationError::ActiveTabNotMember {
            group: GroupId(34),
            panel: AUTOMATION,
        })
    );

    let unknown = Workspace::new(tabs(35, &[PanelId(99)], PanelId(99)), Vec::new());
    assert_eq!(
        unknown.validate(&panels),
        Err(ValidationError::UnknownPanel { panel: PanelId(99) })
    );

    let bad_ratio = Workspace::new(
        split(
            36,
            Axis::Horizontal,
            10_000,
            tabs(37, &[NOTES], NOTES),
            tabs(38, &[FORGE], FORGE),
        ),
        Vec::new(),
    );
    assert_eq!(
        bad_ratio.validate(&panels),
        Err(ValidationError::InvalidSplitRatio {
            group: GroupId(36),
            ratio_bp: 10_000,
        })
    );

    let duplicate_group = Workspace::new(
        split(
            39,
            Axis::Horizontal,
            5_000,
            tabs(39, &[NOTES], NOTES),
            tabs(40, &[FORGE], FORGE),
        ),
        Vec::new(),
    );
    assert_eq!(
        duplicate_group.validate(&panels),
        Err(ValidationError::DuplicateGroup { group: GroupId(39) })
    );
}

#[test]
fn ws01_rejects_invalid_bounds_and_window_ids() {
    let (_, panels) = fixture();
    let leaf = || tabs(50, &[NOTES], NOTES);

    let main_float = Workspace::new(
        leaf(),
        vec![FloatingRoot {
            window: WindowId::MAIN,
            rect: rect(0.0, 0.0, 800.0, 600.0),
            root: leaf(),
        }],
    );
    assert_eq!(
        main_float.validate(&panels),
        Err(ValidationError::FloatingWindowUsesMainId)
    );

    let duplicate_window = Workspace::new(
        leaf(),
        vec![
            FloatingRoot {
                window: WindowId(2),
                rect: rect(0.0, 0.0, 800.0, 600.0),
                root: leaf(),
            },
            FloatingRoot {
                window: WindowId(2),
                rect: rect(10.0, 10.0, 800.0, 600.0),
                root: leaf(),
            },
        ],
    );
    assert_eq!(
        duplicate_window.validate(&panels),
        Err(ValidationError::DuplicateWindow {
            window: WindowId(2)
        })
    );

    let too_many_floats = Workspace::new(
        leaf(),
        (1..=9)
            .map(|window| FloatingRoot {
                window: WindowId(window),
                rect: rect(0.0, 0.0, 800.0, 600.0),
                root: leaf(),
            })
            .collect(),
    );
    assert_eq!(
        too_many_floats.validate(&panels),
        Err(ValidationError::TooManyFloatingRoots { count: 9 })
    );
}

#[test]
fn ws01_rejects_depth_panel_count_and_minimum_overflow() {
    let mut specs = Vec::new();
    for id in 100..109 {
        specs.push(spec(PanelId(id), "depth", 10.0, 10.0));
    }
    let depth_panels = PanelCatalog::new(specs).expect("depth catalog");
    let mut node = tabs(200, &[PanelId(100)], PanelId(100));
    for index in 0..8u64 {
        let leaf_id = PanelId(101 + index);
        node = split(
            300 + index,
            Axis::Horizontal,
            5_000,
            node,
            tabs(400 + index, &[leaf_id], leaf_id),
        );
    }
    let deep = Workspace::new(node, Vec::new());
    assert!(matches!(
        deep.validate(&depth_panels),
        Err(ValidationError::MaxDepthExceeded { depth: 9, .. })
    ));

    let many_specs = (0..65)
        .map(|id| spec(PanelId(id), "many", 10.0, 10.0))
        .collect::<Vec<_>>();
    let many_catalog = PanelCatalog::new(many_specs).expect("many catalog");
    let many_ids = (0..65).map(PanelId).collect::<Vec<_>>();
    let many = Workspace::new(
        LayoutNode::Tabs(TabGroup {
            id: GroupId(500),
            members: many_ids,
            active: PanelId(0),
        }),
        Vec::new(),
    );
    assert_eq!(
        many.validate(&many_catalog),
        Err(ValidationError::TooManyPanels { count: 65 })
    );

    let overflow_catalog = PanelCatalog::new(vec![
        spec(PanelId(600), "huge-a", f64::MAX, 1.0),
        spec(PanelId(601), "huge-b", f64::MAX, 1.0),
    ])
    .expect("overflow catalog");
    let overflow = Workspace::new(
        split(
            602,
            Axis::Horizontal,
            5_000,
            tabs(603, &[PanelId(600)], PanelId(600)),
            tabs(604, &[PanelId(601)], PanelId(601)),
        ),
        Vec::new(),
    );
    assert_eq!(
        overflow.validate(&overflow_catalog),
        Err(ValidationError::MinimumSizeOverflow {
            group: GroupId(602)
        })
    );
}

#[test]
fn ws01_rejects_duplicate_or_empty_catalog_entries() {
    let duplicate = PanelCatalog::new(vec![
        spec(NOTES, "notes", 10.0, 10.0),
        spec(NOTES, "notes-copy", 10.0, 10.0),
    ]);
    assert_eq!(
        duplicate,
        Err(ValidationError::DuplicatePanelSpec { panel: NOTES })
    );

    let empty_kind = PanelCatalog::new(vec![spec(NOTES, "", 10.0, 10.0)]);
    assert_eq!(
        empty_kind,
        Err(ValidationError::EmptyPanelKind { panel: NOTES })
    );
}

#[test]
fn ws01_geometry_constructors_reject_nonfinite_negative_and_overflowing_values() {
    assert_eq!(
        Size::new(f64::NAN, 1.0),
        Err(GeometryError::NonFinite {
            field: GeometryField::Width
        })
    );
    assert_eq!(
        Size::new(1.0, -1.0),
        Err(GeometryError::NegativeExtent {
            field: GeometryField::Height
        })
    );
    assert_eq!(
        Rect::new(f64::INFINITY, 0.0, 1.0, 1.0),
        Err(GeometryError::NonFinite {
            field: GeometryField::X
        })
    );
    assert_eq!(
        Rect::new(f64::MAX, 0.0, f64::MAX, 1.0),
        Err(GeometryError::Overflow {
            field: GeometryField::X
        })
    );
    assert_eq!(
        logical_size_from_physical(1920.0, 1080.0, 0.0),
        Err(GeometryError::NonPositiveScale)
    );
    assert_eq!(
        logical_size_from_physical(1920.0, 1080.0, f64::NAN),
        Err(GeometryError::NonFinite {
            field: GeometryField::Scale
        })
    );
}
