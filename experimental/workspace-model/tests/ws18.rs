use rizz_workspace_model::{
    Axis, DropEdge, FloatingRoot, GroupEdgeMoveRequest, GroupId, LayoutNode, PanelCatalog, PanelId,
    PanelSpec, Rect, Size, SplitGroup, SplitSide, TabGroup, TransactionError, ValidationError,
    WindowId, Workspace, WorkspaceCommand, WorkspaceCommandPlan,
};

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("valid size")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("valid rect")
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(
        (1..=40)
            .map(|id| PanelSpec {
                id: PanelId(id),
                kind: format!("panel-{id}"),
                min_size: size(10.0, 10.0),
            })
            .collect::<Vec<_>>(),
    )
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
        split(
            100,
            Axis::Horizontal,
            5_000,
            tab(1, 1),
            split(200, Axis::Vertical, 7_000, tab(2, 2), tab(3, 3)),
        ),
        vec![FloatingRoot {
            window: WindowId(1),
            rect: rect(10.0, 20.0, 500.0, 300.0),
            root: tab(300, 4),
        }],
    )
}

fn edge_request(target_window: WindowId, edge: DropEdge) -> GroupEdgeMoveRequest {
    GroupEdgeMoveRequest {
        group: GroupId(200),
        target_window,
        edge,
        new_split_group: GroupId(901),
        ratio_bp: 4_000,
    }
}

fn preorder(node: &LayoutNode, output: &mut Vec<u64>) {
    output.push(node.group_id().0);
    if let LayoutNode::Split(split) = node {
        preorder(&split.first, output);
        preorder(&split.second, output);
    }
}

fn ratio(node: &LayoutNode, group: GroupId) -> Option<u16> {
    match node {
        LayoutNode::Tabs(_) => None,
        LayoutNode::Split(split) => {
            if split.id == group {
                Some(split.ratio_bp)
            } else {
                ratio(&split.first, group).or_else(|| ratio(&split.second, group))
            }
        }
    }
}

#[test]
fn ws18_split_subtree_moves_to_right_edge_preserving_internal_structure() {
    let panels = catalog();
    let mut workspace = fixture();
    let preflight = workspace
        .preflight_group_edge_move(edge_request(WindowId(1), DropEdge::Right))
        .expect("preflight");
    assert_eq!(preflight.source_window, WindowId::MAIN);
    assert_eq!(preflight.target_window, WindowId(1));
    assert_eq!(preflight.target_group, GroupId(300));
    assert_eq!(preflight.axis, Axis::Horizontal);
    assert_eq!(preflight.side, SplitSide::Second);
    assert_eq!(preflight.retires_window, None);

    let plan = WorkspaceCommandPlan::single(WorkspaceCommand::MoveGroupToWindowEdge {
        request: edge_request(WindowId(1), DropEdge::Right),
    });
    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, &panels).expect("execute");
    transaction.commit(&mut workspace, &panels).expect("commit");

    assert!(matches!(workspace.main(), LayoutNode::Tabs(tab) if tab.id == GroupId(1)));
    let mut order = Vec::new();
    preorder(&workspace.floats()[0].root, &mut order);
    assert_eq!(order, vec![901, 300, 200, 2, 3]);
    assert_eq!(
        ratio(&workspace.floats()[0].root, GroupId(901)),
        Some(4_000)
    );
    assert_eq!(
        ratio(&workspace.floats()[0].root, GroupId(200)),
        Some(7_000)
    );
}

#[test]
fn ws18_edge_mapping_and_last_float_retirement_are_deterministic() {
    let panels = catalog();
    let moving = split(200, Axis::Vertical, 7_000, tab(2, 2), tab(3, 3));
    let mut workspace = Workspace::new(
        tab(1, 1),
        vec![FloatingRoot {
            window: WindowId(1),
            rect: rect(10.0, 20.0, 500.0, 300.0),
            root: moving,
        }],
    );
    let request = edge_request(WindowId::MAIN, DropEdge::Left);
    let preflight = workspace
        .preflight_group_edge_move(request)
        .expect("preflight");
    assert_eq!(preflight.axis, Axis::Horizontal);
    assert_eq!(preflight.side, SplitSide::First);
    assert_eq!(preflight.retires_window, Some(WindowId(1)));
    let fresh = fixture();
    let top = fresh
        .preflight_group_edge_move(edge_request(WindowId(1), DropEdge::Top))
        .expect("top preflight");
    assert_eq!(top.axis, Axis::Vertical);
    assert_eq!(top.side, SplitSide::First);
    let bottom = fresh
        .preflight_group_edge_move(edge_request(WindowId(1), DropEdge::Bottom))
        .expect("bottom preflight");
    assert_eq!(bottom.axis, Axis::Vertical);
    assert_eq!(bottom.side, SplitSide::Second);

    let mut transaction = workspace.begin_transaction();
    transaction
        .move_group_to_window_edge(&panels, request)
        .expect("stage");
    transaction.commit(&mut workspace, &panels).expect("commit");
    assert!(workspace.floats().is_empty());
    let mut order = Vec::new();
    preorder(workspace.main(), &mut order);
    assert_eq!(order, vec![901, 200, 2, 3, 1]);
}

#[test]
fn ws18_collapsed_source_or_target_and_ancestor_cycle_are_rejected() {
    let panels = catalog();
    let workspace = fixture();

    let mut collapsed_source = workspace.clone();
    let mut transaction = collapsed_source.begin_transaction();
    transaction
        .collapse_group(&panels, GroupId(200))
        .expect("collapse source");
    transaction
        .commit(&mut collapsed_source, &panels)
        .expect("commit collapse");
    assert_eq!(
        collapsed_source.preflight_group_edge_move(edge_request(WindowId(1), DropEdge::Right)),
        Err(TransactionError::GroupCollapsed {
            group: GroupId(200)
        })
    );

    let mut collapsed_target = workspace.clone();
    let mut transaction = collapsed_target.begin_transaction();
    transaction
        .collapse_group(&panels, GroupId(300))
        .expect("collapse target");
    transaction
        .commit(&mut collapsed_target, &panels)
        .expect("commit collapse");
    assert_eq!(
        collapsed_target.preflight_group_edge_move(edge_request(WindowId(1), DropEdge::Right)),
        Err(TransactionError::GroupCollapsed {
            group: GroupId(300)
        })
    );

    assert_eq!(
        workspace.preflight_group_edge_move(GroupEdgeMoveRequest {
            group: GroupId(100),
            target_window: WindowId::MAIN,
            edge: DropEdge::Right,
            new_split_group: GroupId(901),
            ratio_bp: 4_000,
        }),
        Err(TransactionError::InvalidGroupMove {
            reason: "target window root is inside the moving subtree"
        })
    );
}

fn deep_root() -> LayoutNode {
    let mut root = tab(30, 30);
    for index in 0..7u64 {
        root = split(
            700 + index,
            Axis::Horizontal,
            5_000,
            tab(800 + index, 20 + index),
            root,
        );
    }
    root
}

#[test]
fn ws18_depth_overflow_is_rejected_without_staged_mutation() {
    let panels = catalog();
    let workspace = Workspace::new(
        split(
            100,
            Axis::Horizontal,
            5_000,
            tab(1, 1),
            split(200, Axis::Vertical, 7_000, tab(2, 2), tab(3, 3)),
        ),
        vec![FloatingRoot {
            window: WindowId(1),
            rect: rect(10.0, 20.0, 500.0, 300.0),
            root: deep_root(),
        }],
    );
    workspace
        .validate(&panels)
        .expect("depth-eight target validates");
    let before = workspace.clone();
    let mut transaction = workspace.begin_transaction();
    let error = transaction
        .move_group_to_window_edge(&panels, edge_request(WindowId(1), DropEdge::Right))
        .expect_err("wrapping a depth-eight window must overflow");
    let TransactionError::Validation(ValidationError::MaxDepthExceeded { depth, .. }) = error
    else {
        panic!("expected max-depth error, got {error:?}");
    };
    assert_eq!(depth, 9);
    assert_eq!(transaction.staged_workspace(), &before);
}
