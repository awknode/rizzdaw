use rizz_workspace_model::{
    Axis, DropEdge, FloatingRoot, GroupEdgeMoveRequest, GroupId, LayoutNode, PanelCatalog, PanelId,
    PanelSpec, Rect, Size, SolveOutcome, SplitGroup, TabGroup, TransactionError, WindowId,
    Workspace, WorkspaceCommand, WorkspaceCommandPlan, preview_moved_group_rectangles,
};

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("valid size")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("valid rect")
}

fn spec(id: u64, min_width: f64) -> PanelSpec {
    PanelSpec {
        id: PanelId(id),
        kind: format!("panel-{id}"),
        min_size: size(min_width, 10.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![
        spec(1, 700.0),
        spec(2, 10.0),
        spec(11, 100.0),
        spec(12, 100.0),
    ])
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

fn fixture() -> Workspace {
    Workspace::new(
        split(100, Axis::Horizontal, 5_000, tab(1, 1), tab(2, 2)),
        vec![FloatingRoot {
            window: WindowId(1),
            rect: rect(10.0, 20.0, 500.0, 300.0),
            root: split(200, Axis::Vertical, 5_000, tab(201, 11), tab(202, 12)),
        }],
    )
}

fn move_request() -> GroupEdgeMoveRequest {
    GroupEdgeMoveRequest {
        group: GroupId(200),
        target_window: WindowId::MAIN,
        edge: DropEdge::Right,
        new_split_group: GroupId(901),
        ratio_bp: 5_000,
    }
}

fn collapse_then_move_plan() -> WorkspaceCommandPlan {
    WorkspaceCommandPlan::new(vec![
        WorkspaceCommand::CollapseGroup { group: GroupId(2) },
        WorkspaceCommand::MoveGroupToWindowEdge {
            request: move_request(),
        },
    ])
    .expect("plan")
}

fn assert_rect(actual: Rect, x: f64, y: f64, width: f64, height: f64) {
    assert_eq!(actual, rect(x, y, width, height));
}

#[test]
fn ws19_preview_uses_solver_minima_after_collapse_not_speculative_half() {
    let panels = catalog();
    let workspace = fixture();
    let before = workspace.clone();
    let plan = collapse_then_move_plan();

    let preview = preview_moved_group_rectangles(
        &workspace,
        &panels,
        rect(0.0, 0.0, 1_000.0, 600.0),
        &plan,
        &[GroupId(200)],
    )
    .expect("preview");

    assert_eq!(
        workspace, before,
        "preview does not mutate the base workspace"
    );
    let SolveOutcome::Solved(_) = preview.outcome else {
        panic!("preview should solve")
    };
    assert_eq!(preview.groups.len(), 1);
    let group = &preview.groups[0];
    assert_eq!(group.topology_window, Some(WindowId::MAIN));
    assert_rect(
        group.bounding_rect.expect("visible bounding rect"),
        700.0,
        0.0,
        300.0,
        600.0,
    );
    assert_eq!(group.panel_rects.len(), 2);
    assert_rect(group.panel_rects[0].rect, 700.0, 0.0, 300.0, 300.0);
    assert_rect(group.panel_rects[1].rect, 700.0, 300.0, 300.0, 300.0);
    assert_ne!(
        group.bounding_rect.expect("bounds").x(),
        500.0,
        "the answer is not the speculative 50% edge rectangle"
    );
}

#[test]
fn ws19_preview_matches_exact_committed_plan_solution() {
    let panels = catalog();
    let workspace = fixture();
    let plan = collapse_then_move_plan();
    let preview = preview_moved_group_rectangles(
        &workspace,
        &panels,
        rect(0.0, 0.0, 1_000.0, 600.0),
        &plan,
        &[GroupId(200)],
    )
    .expect("preview");

    let mut committed = workspace.clone();
    let mut transaction = committed.begin_transaction();
    plan.execute(&mut transaction, &panels).expect("execute");
    transaction.commit(&mut committed, &panels).expect("commit");
    let SolveOutcome::Solved(solution) = committed
        .solve(&panels, rect(0.0, 0.0, 1_000.0, 600.0))
        .expect("committed solve")
    else {
        panic!("committed workspace should solve")
    };
    let committed_rects = solution
        .panels
        .iter()
        .copied()
        .filter(|entry| entry.panel == PanelId(11) || entry.panel == PanelId(12))
        .collect::<Vec<_>>();
    assert_eq!(preview.groups[0].panel_rects, committed_rects);
}

#[test]
fn ws19_collapsed_moved_group_has_topology_but_no_rectangles() {
    let panels = catalog();
    let workspace = fixture();
    let plan = WorkspaceCommandPlan::new(vec![
        WorkspaceCommand::MoveGroupToWindowEdge {
            request: move_request(),
        },
        WorkspaceCommand::CollapseGroup {
            group: GroupId(200),
        },
    ])
    .expect("plan");

    let preview = preview_moved_group_rectangles(
        &workspace,
        &panels,
        rect(0.0, 0.0, 1_000.0, 600.0),
        &plan,
        &[GroupId(200)],
    )
    .expect("preview");
    assert_eq!(preview.groups[0].topology_window, Some(WindowId::MAIN));
    assert_eq!(preview.groups[0].bounding_rect, None);
    assert!(preview.groups[0].panel_rects.is_empty());
}

#[test]
fn ws19_insufficient_space_is_explicit_and_invalid_requests_are_rejected() {
    let panels = catalog();
    let workspace = fixture();
    let plan = collapse_then_move_plan();
    let preview = preview_moved_group_rectangles(
        &workspace,
        &panels,
        rect(0.0, 0.0, 500.0, 600.0),
        &plan,
        &[GroupId(200)],
    )
    .expect("insufficient space is still a solver outcome");
    assert!(matches!(
        preview.outcome,
        SolveOutcome::InsufficientSpace(_)
    ));
    assert!(preview.groups[0].panel_rects.is_empty());
    assert_eq!(preview.groups[0].bounding_rect, None);

    assert_eq!(
        preview_moved_group_rectangles(
            &workspace,
            &panels,
            rect(0.0, 0.0, 1_000.0, 600.0),
            &plan,
            &[],
        ),
        Err(TransactionError::InvalidGeometryPreview {
            reason: "at least one group is required"
        })
    );
    assert_eq!(
        preview_moved_group_rectangles(
            &workspace,
            &panels,
            rect(0.0, 0.0, 1_000.0, 600.0),
            &plan,
            &[GroupId(200), GroupId(200)],
        ),
        Err(TransactionError::InvalidGeometryPreview {
            reason: "duplicate group preview request"
        })
    );
    assert_eq!(
        preview_moved_group_rectangles(
            &workspace,
            &panels,
            rect(0.0, 0.0, 1_000.0, 600.0),
            &plan,
            &[GroupId(999)],
        ),
        Err(TransactionError::UnknownGroup {
            group: GroupId(999)
        })
    );
}
