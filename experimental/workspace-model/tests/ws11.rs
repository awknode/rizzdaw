use rizz_workspace_model::{
    Axis, FloatingRoot, GroupId, LayoutNode, PanelCatalog, PanelId, PanelSpec, Rect, Size,
    SolveOutcome, SplitGroup, SplitStepDirection, TabGroup, WindowId, Workspace, WorkspaceCommand,
    plan_pointer_split_drag, plan_solved_keyboard_split_step,
};

const ARRANGE: PanelId = PanelId(1);
const NOTES: PanelId = PanelId(2);
const AUTOMATION: PanelId = PanelId(3);
const FORGE: PanelId = PanelId(4);
const MIXER: PanelId = PanelId(5);
const DEVICES: PanelId = PanelId(6);
const LEFT: PanelId = PanelId(101);
const RIGHT: PanelId = PanelId(102);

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

fn solve_rect(
    workspace: &Workspace,
    catalog: &PanelCatalog,
    main_rect: Rect,
) -> rizz_workspace_model::LayoutSolution {
    match workspace
        .solve(catalog, main_rect)
        .expect("fixture validates")
    {
        SolveOutcome::Solved(solution) => solution,
        SolveOutcome::InsufficientSpace(failure) => {
            panic!("unexpected compact failure: {failure:?}")
        }
    }
}

fn solved(workspace: &Workspace, catalog: &PanelCatalog) -> rizz_workspace_model::LayoutSolution {
    solve_rect(workspace, catalog, rect(0.0, 0.0, 1920.0, 1080.0))
}

fn single_ratio(plan: rizz_workspace_model::WorkspaceCommandPlan) -> (GroupId, u16) {
    let [WorkspaceCommand::SetSplitRatio { group, ratio_bp }] = plan.commands() else {
        panic!("plan must contain one SetSplitRatio command")
    };
    (*group, *ratio_bp)
}

#[test]
fn ws11_split_extents_centers_intervals_and_hit_thickness_are_keyed() {
    let (workspace, panels) = fixture();
    let solution = solved(&workspace, &panels);
    assert_eq!(solution.split_groups.len(), 3);

    let main = solution
        .split_group_geometry(WindowId::MAIN, GroupId(9))
        .expect("main split geometry");
    assert_eq!(main.axis, Axis::Vertical);
    assert_rect(main.extent, 0.0, 0.0, 1920.0, 1080.0);
    assert_close(main.actual_center, 378.0);
    assert_close(main.legal_start, 300.0);
    assert_close(main.legal_end, 600.0);
    assert_close(main.hit_thickness, 6.0);
    assert_rect(
        main.hit_rect.expect("main hit rect"),
        0.0,
        375.0,
        1920.0,
        6.0,
    );
    assert!(!main.pinned());
    assert!(
        solution
            .split_group_geometry(WindowId(1), GroupId(9))
            .is_none(),
        "lookup is keyed by both window and group"
    );

    let nested = solution
        .split_group_geometry(WindowId::MAIN, GroupId(11))
        .expect("nested split geometry");
    assert_eq!(nested.axis, Axis::Horizontal);
    assert_rect(nested.extent, 0.0, 378.0, 1920.0, 702.0);
    assert_close(nested.actual_center, 960.0);
    assert_close(nested.legal_start, 720.0);
    assert_close(nested.legal_end, 1280.0);
    assert_rect(
        nested.hit_rect.expect("nested hit rect"),
        957.0,
        378.0,
        6.0,
        702.0,
    );

    let floating = solution
        .split_group_geometry(WindowId(1), GroupId(20))
        .expect("floating split geometry");
    assert_rect(floating.extent, 64.0, 72.0, 900.0, 400.0);
    assert_close(floating.actual_center, 469.0);
    assert_close(floating.legal_start, 424.0);
    assert_close(floating.legal_end, 564.0);
}

#[test]
fn ws11_pointer_ratios_clamp_to_legal_interval_and_use_shared_command_shape() {
    let (workspace, panels) = fixture();
    let solution = solved(&workspace, &panels);
    let main = solution
        .split_group_geometry(WindowId::MAIN, GroupId(9))
        .expect("main split geometry");

    assert_close(main.clamped_pointer_center(-20.0), 300.0);
    assert_eq!(main.clamped_pointer_ratio(-20.0), 2_778);
    assert_close(main.clamped_pointer_center(5_000.0), 600.0);
    assert_eq!(main.clamped_pointer_ratio(5_000.0), 5_556);
    assert_eq!(main.clamped_pointer_ratio(420.0), 3_889);
    assert_eq!(main.clamped_pointer_ratio(f64::NAN), 3_500);

    let low = plan_pointer_split_drag(&solution, WindowId::MAIN, GroupId(9), -20.0)
        .expect("low pointer drag plan");
    assert_eq!(single_ratio(low), (GroupId(9), 2_778));
    let high = plan_pointer_split_drag(&solution, WindowId::MAIN, GroupId(9), 5_000.0)
        .expect("high pointer drag plan");
    assert_eq!(single_ratio(high), (GroupId(9), 5_556));
}

#[test]
fn ws11_solution_aware_steps_respect_minima_and_share_set_ratio_command() {
    let (workspace, panels) = fixture();
    let solution = solved(&workspace, &panels);
    let main = solution
        .split_group_geometry(WindowId::MAIN, GroupId(9))
        .expect("main split geometry");

    assert_eq!(
        main.stepped_ratio_bp(SplitStepDirection::Increase, 1_000),
        4_500
    );
    assert_eq!(
        main.stepped_ratio_bp(SplitStepDirection::Decrease, 4_000),
        2_778,
        "the step clamps at the arrange minimum rather than the global 1 bp bound"
    );

    let increase = plan_solved_keyboard_split_step(
        &solution,
        WindowId::MAIN,
        GroupId(9),
        SplitStepDirection::Increase,
        1_000,
    )
    .expect("increase step plan");
    assert_eq!(single_ratio(increase), (GroupId(9), 4_500));
    let decrease = plan_solved_keyboard_split_step(
        &solution,
        WindowId::MAIN,
        GroupId(9),
        SplitStepDirection::Decrease,
        4_000,
    )
    .expect("decrease step plan");
    assert_eq!(single_ratio(decrease), (GroupId(9), 2_778));
}

#[test]
fn ws11_exact_minima_pin_split_and_step_is_noop() {
    let panels = PanelCatalog::new(vec![
        spec(LEFT, "left", 500.0, 100.0),
        spec(RIGHT, "right", 500.0, 100.0),
    ])
    .expect("pinned catalog");
    let workspace = Workspace::new(
        split(
            30,
            Axis::Horizontal,
            3_000,
            tabs(31, &[LEFT], LEFT),
            tabs(32, &[RIGHT], RIGHT),
        ),
        Vec::new(),
    );
    let solution = solve_rect(&workspace, &panels, rect(0.0, 0.0, 1_000.0, 100.0));
    let geometry = solution
        .split_group_geometry(WindowId::MAIN, GroupId(30))
        .expect("pinned geometry");

    assert_rect(geometry.extent, 0.0, 0.0, 1_000.0, 100.0);
    assert_close(geometry.actual_center, 500.0);
    assert_close(geometry.legal_start, 500.0);
    assert_close(geometry.legal_end, 500.0);
    assert!(geometry.pinned());
    assert_eq!(geometry.clamped_pointer_ratio(0.0), 3_000);
    assert_eq!(geometry.clamped_pointer_ratio(999.0), 3_000);
    assert_eq!(
        geometry.stepped_ratio_bp(SplitStepDirection::Increase, 500),
        3_000
    );
    assert_eq!(
        geometry.stepped_ratio_bp(SplitStepDirection::Decrease, 500),
        3_000
    );

    let step = plan_solved_keyboard_split_step(
        &solution,
        WindowId::MAIN,
        GroupId(30),
        SplitStepDirection::Increase,
        500,
    )
    .expect("pinned step is representable as a no-op");
    assert_eq!(single_ratio(step), (GroupId(30), 3_000));
}

#[test]
fn ws11_collapsed_child_removes_hit_travel_but_preserves_split_extent() {
    let (mut workspace, panels) = fixture();
    let mut transaction = workspace.begin_transaction();
    transaction
        .collapse_group(&panels, GroupId(12))
        .expect("stage leaf collapse");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit leaf collapse");

    let solution = solved(&workspace, &panels);
    let nested = solution
        .split_group_geometry(WindowId::MAIN, GroupId(11))
        .expect("collapsed-child split geometry");
    assert_rect(nested.extent, 0.0, 378.0, 1920.0, 702.0);
    assert!(nested.hit_rect.is_none());
    assert!(nested.pinned());
    assert_close(nested.actual_center, 0.0);
    assert_close(nested.legal_start, 0.0);
    assert_close(nested.legal_end, 0.0);
    assert_eq!(nested.clamped_pointer_ratio(900.0), 5_000);
    assert_eq!(
        nested.stepped_ratio_bp(SplitStepDirection::Increase, 500),
        5_000
    );
    assert!(solution.splitter_rect(GroupId(11)).is_none());

    let forge = solution.panel_rect(FORGE).expect("forge remains visible");
    assert_rect(forge.rect, 0.0, 378.0, 1920.0, 702.0);
}

#[test]
fn ws11_fractional_negative_origin_geometry_remains_ordered_and_finite() {
    let (workspace, panels) = fixture();
    let solution = solve_rect(&workspace, &panels, rect(-20.5, 10.25, 1_920.5, 1_080.25));
    let main = solution
        .split_group_geometry(WindowId::MAIN, GroupId(9))
        .expect("fractional main split");

    assert_rect(main.extent, -20.5, 10.25, 1_920.5, 1_080.25);
    assert_close(main.actual_center, 388.3375);
    assert_close(main.legal_start, 310.25);
    assert_close(main.legal_end, 610.5);
    assert!(main.legal_start <= main.actual_center);
    assert!(main.actual_center <= main.legal_end);
    assert_eq!(main.clamped_pointer_ratio(main.actual_center), 3_500);
    assert!(main.hit_rect.expect("fractional hit rect").y().is_finite());

    let nested = solution
        .split_group_geometry(WindowId::MAIN, GroupId(11))
        .expect("fractional nested split");
    assert_close(nested.extent.y(), main.actual_center);
    assert!(nested.legal_start.is_finite());
    assert!(nested.legal_end.is_finite());
    assert!(nested.legal_start <= nested.legal_end);
}
