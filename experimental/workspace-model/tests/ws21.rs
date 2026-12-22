use rizz_workspace_model::{
    Axis, DropCommandIds, DropEdge, DropTarget, DropZoneKind, GroupId, LayoutNode, PanelCatalog,
    PanelId, PanelSpec, Rect, Size, SolveOutcome, SplitGroup, TabGroup, WindowId, Workspace,
    plan_group_move_to_drop, plan_next_legal_keyboard_group_move,
    plan_next_legal_keyboard_panel_move, plan_panel_move_to_drop,
};

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("valid size")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("valid rect")
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new((1..=40).map(|id| PanelSpec {
        id: PanelId(id),
        kind: format!("panel-{id}"),
        min_size: size(10.0, 10.0),
    }))
    .expect("catalog")
}

fn tab(id: u64, panel: u64) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: vec![PanelId(panel)],
        active: PanelId(panel),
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

fn solved(workspace: &Workspace, panels: &PanelCatalog) -> rizz_workspace_model::LayoutSolution {
    let SolveOutcome::Solved(solution) = workspace
        .solve(panels, rect(0.0, 0.0, 1_000.0, 600.0))
        .expect("solve")
    else {
        panic!("workspace should solve")
    };
    solution
}

fn simple_workspace() -> Workspace {
    Workspace::new(
        split(
            100,
            Axis::Horizontal,
            5_000,
            tab(1, 1),
            split(200, Axis::Horizontal, 5_000, tab(2, 2), tab(3, 3)),
        ),
        Vec::new(),
    )
}

fn deep_branch() -> LayoutNode {
    let mut root = tab(10, 10);
    for index in 0..5u64 {
        root = split(
            410 + index,
            Axis::Horizontal,
            5_000,
            root,
            tab(420 + index, 20 + index),
        );
    }
    root
}

fn deep_workspace() -> Workspace {
    Workspace::new(
        split(
            100,
            Axis::Horizontal,
            5_000,
            split(200, Axis::Vertical, 5_000, tab(201, 1), tab(202, 2)),
            split(300, Axis::Horizontal, 5_000, deep_branch(), tab(50, 30)),
        ),
        Vec::new(),
    )
}

fn ids() -> DropCommandIds {
    DropCommandIds {
        new_split_group: GroupId(901),
        new_tab_group: GroupId(902),
    }
}

#[test]
fn ws21_panel_traversal_matches_genuine_pointer_drop_plan() {
    let panels = catalog();
    let workspace = simple_workspace();
    let solution = solved(&workspace, &panels);
    let traversal = plan_next_legal_keyboard_panel_move(
        &workspace,
        &panels,
        &solution,
        PanelId(1),
        DropEdge::Right,
        ids(),
        true,
    )
    .expect("panel traversal")
    .expect("legal target");

    assert_eq!(traversal.skipped, Vec::new());
    assert_eq!(traversal.target.group, GroupId(2));
    assert_eq!(traversal.target.kind, DropZoneKind::Edge(DropEdge::Right));
    let pointer_plan =
        plan_panel_move_to_drop(&workspace, PanelId(1), traversal.target, ids(), true)
            .expect("pointer plan");
    assert_eq!(traversal.plan, pointer_plan);
}

#[test]
fn ws21_group_traversal_skips_depth_invalid_targets_until_legal_pointer_drop() {
    let panels = catalog();
    let workspace = deep_workspace();
    workspace
        .validate(&panels)
        .expect("depth-eight base validates");
    let solution = solved(&workspace, &panels);
    let traversal = plan_next_legal_keyboard_group_move(
        &workspace,
        &panels,
        &solution,
        GroupId(200),
        DropEdge::Right,
        GroupId(901),
    )
    .expect("group traversal")
    .expect("legal target after skips");

    assert!(
        !traversal.skipped.is_empty(),
        "deep nearest candidates must be skipped"
    );
    assert_eq!(traversal.skipped[0].group, GroupId(10));
    assert_ne!(traversal.target.group, GroupId(10));
    assert_eq!(traversal.target.kind, DropZoneKind::Edge(DropEdge::Right));
    let pointer_plan =
        plan_group_move_to_drop(&workspace, GroupId(200), traversal.target, GroupId(901))
            .expect("pointer plan");
    assert_eq!(traversal.plan, pointer_plan);

    let mut transaction = workspace.begin_transaction();
    traversal
        .plan
        .execute(&mut transaction, &panels)
        .expect("returned plan is transaction legal");
}

#[test]
fn ws21_no_legal_target_is_none_and_hidden_targets_are_not_traversed() {
    let panels = catalog();
    let mut workspace = simple_workspace();
    let mut collapse = workspace.begin_transaction();
    collapse
        .collapse_group(&panels, GroupId(200))
        .expect("collapse all rightward targets");
    collapse
        .commit(&mut workspace, &panels)
        .expect("commit collapse");
    let solution = solved(&workspace, &panels);
    assert_eq!(
        plan_next_legal_keyboard_panel_move(
            &workspace,
            &panels,
            &solution,
            PanelId(1),
            DropEdge::Right,
            ids(),
            true,
        )
        .expect("valid traversal"),
        None
    );
    assert_eq!(
        plan_next_legal_keyboard_group_move(
            &workspace,
            &panels,
            &solution,
            GroupId(999),
            DropEdge::Right,
            GroupId(901),
        ),
        Err(rizz_workspace_model::CommandPlanError::UnknownGroup {
            group: GroupId(999)
        })
    );
}

#[test]
fn ws21_directional_order_remains_deterministic_and_typed() {
    let panels = catalog();
    let workspace = simple_workspace();
    let solution = solved(&workspace, &panels);
    let first = plan_next_legal_keyboard_panel_move(
        &workspace,
        &panels,
        &solution,
        PanelId(1),
        DropEdge::Right,
        ids(),
        true,
    )
    .expect("first traversal");
    let second = plan_next_legal_keyboard_panel_move(
        &workspace,
        &panels,
        &solution,
        PanelId(1),
        DropEdge::Right,
        ids(),
        true,
    )
    .expect("second traversal");
    assert_eq!(first, second);
    let target: DropTarget = first.expect("target").target;
    assert_eq!(target.window, WindowId::MAIN);
}
