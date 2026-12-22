use rizz_workspace_model::{
    Axis, GridArrangementRequest, GridShape, GroupId, LayoutNode, PanelCatalog, PanelId, PanelSpec,
    Size, SplitGroup, TabGroup, TransactionError, ValidationError, WindowId, Workspace,
    WorkspaceCommand, WorkspaceCommandPlan, choose_grid_shape,
};

const SIDEBAR: PanelId = PanelId(1);
const P2: PanelId = PanelId(2);
const P3: PanelId = PanelId(3);
const P4: PanelId = PanelId(4);
const P5: PanelId = PanelId(5);

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("valid size")
}

fn spec(id: PanelId) -> PanelSpec {
    PanelSpec {
        id,
        kind: format!("panel-{}", id.0),
        min_size: size(10.0, 10.0),
    }
}

fn catalog() -> PanelCatalog {
    let mut specs = (1..=16).map(|id| spec(PanelId(id))).collect::<Vec<_>>();
    for index in 0..4 {
        specs.push(spec(PanelId(100 + index)));
    }
    PanelCatalog::new(specs).expect("catalog")
}

fn tabs(id: u64, panel: PanelId) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: vec![panel],
        active: panel,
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
    let target = split(
        101,
        Axis::Vertical,
        7_000,
        split(102, Axis::Horizontal, 2_000, tabs(2, P2), tabs(3, P3)),
        split(103, Axis::Horizontal, 8_000, tabs(4, P4), tabs(5, P5)),
    );
    Workspace::new(
        split(100, Axis::Horizontal, 2_500, tabs(1, SIDEBAR), target),
        Vec::new(),
    )
}

fn grid_request(
    groups: Vec<u64>,
    available_width: f64,
    available_height: f64,
) -> GridArrangementRequest {
    GridArrangementRequest {
        window: WindowId::MAIN,
        target_group: GroupId(101),
        groups: groups.into_iter().map(GroupId).collect(),
        available_size: size(available_width, available_height),
        new_split_groups: vec![GroupId(901), GroupId(902), GroupId(903)],
    }
}

fn preorder_groups(node: &LayoutNode, output: &mut Vec<u64>) {
    output.push(node.group_id().0);
    if let LayoutNode::Split(split) = node {
        preorder_groups(&split.first, output);
        preorder_groups(&split.second, output);
    }
}

fn terminal_groups(node: &LayoutNode, output: &mut Vec<u64>) {
    match node {
        LayoutNode::Tabs(group) => output.push(group.id.0),
        LayoutNode::Split(split) => {
            terminal_groups(&split.first, output);
            terminal_groups(&split.second, output);
        }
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
fn ws16_grid_shape_choice_is_aspect_aware_bounded_and_deterministic() {
    assert_eq!(
        choose_grid_shape(4, size(1_600.0, 900.0)),
        Some(GridShape {
            rows: 2,
            columns: 2
        })
    );
    assert_eq!(
        choose_grid_shape(6, size(1_600.0, 900.0)),
        Some(GridShape {
            rows: 2,
            columns: 3
        })
    );
    assert_eq!(
        choose_grid_shape(7, size(1_000.0, 1_000.0)),
        Some(GridShape {
            rows: 3,
            columns: 3
        })
    );
    assert_eq!(
        choose_grid_shape(2, size(1_000.0, 1_000.0)),
        Some(GridShape {
            rows: 1,
            columns: 2
        }),
        "exact aspect ties choose the wider deterministic shape"
    );
    assert_eq!(choose_grid_shape(0, size(1.0, 1.0)), None);
    assert_eq!(choose_grid_shape(4, size(0.0, 1.0)), None);
    assert_eq!(
        choose_grid_shape(65, size(1.0, 1.0)),
        None,
        "candidate space is bounded by the workspace panel limit"
    );
}

#[test]
fn ws16_grid_command_reorders_existing_terminal_groups_without_panel_duplication() {
    let panels = catalog();
    let mut workspace = fixture();
    let request = grid_request(vec![4, 2, 5, 3], 1_600.0, 900.0);
    let plan = WorkspaceCommandPlan::single(WorkspaceCommand::ArrangeGrid { request });

    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, &panels)
        .expect("execute grid command");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit grid command");

    let mut preorder = Vec::new();
    preorder_groups(workspace.main(), &mut preorder);
    assert_eq!(preorder, vec![100, 1, 903, 901, 4, 2, 902, 5, 3]);
    let mut terminals = Vec::new();
    terminal_groups(workspace.main(), &mut terminals);
    assert_eq!(terminals, vec![1, 4, 2, 5, 3]);
    assert_eq!(ratio(workspace.main(), GroupId(901)), Some(5_000));
    assert_eq!(ratio(workspace.main(), GroupId(902)), Some(5_000));
    assert_eq!(ratio(workspace.main(), GroupId(903)), Some(5_000));

    let metrics = workspace.validate(&panels).expect("grid validates");
    assert_eq!(
        metrics.panel_count, 5,
        "panels are reused, never duplicated"
    );
}

#[test]
fn ws16_minima_refusal_is_atomic() {
    let panels = catalog();
    let workspace = fixture();
    let before = workspace.clone();
    let request = grid_request(vec![2, 3, 4, 5], 15.0, 15.0);

    let mut transaction = workspace.begin_transaction();
    assert_eq!(
        transaction.arrange_grid(&panels, &request),
        Err(TransactionError::InvalidArrangement {
            reason: "grid minimum size exceeds available size"
        })
    );
    assert_eq!(transaction.staged_workspace(), &before);
}

#[test]
fn ws16_duplicate_missing_and_extra_group_selections_are_rejected() {
    let panels = catalog();
    let workspace = fixture();
    let before = workspace.clone();

    let mut duplicate = workspace.begin_transaction();
    assert_eq!(
        duplicate.arrange_grid(&panels, &grid_request(vec![2, 2, 3, 4], 1_600.0, 900.0),),
        Err(TransactionError::InvalidArrangement {
            reason: "duplicate grid group selection"
        })
    );
    assert_eq!(duplicate.staged_workspace(), &before);

    let mut missing = workspace.begin_transaction();
    assert_eq!(
        missing.arrange_grid(&panels, &grid_request(vec![2, 3, 4, 9], 1_600.0, 900.0),),
        Err(TransactionError::InvalidArrangement {
            reason: "grid group is missing from target terminal groups"
        })
    );
    assert_eq!(missing.staged_workspace(), &before);

    let mut short = workspace.begin_transaction();
    let mut short_request = grid_request(vec![2, 3, 4], 1_600.0, 900.0);
    short_request.new_split_groups.pop();
    assert_eq!(
        short.arrange_grid(&panels, &short_request),
        Err(TransactionError::InvalidArrangement {
            reason: "grid group selection does not match target terminal groups"
        })
    );
    assert_eq!(short.staged_workspace(), &before);
}

fn deep_grid_workspace() -> Workspace {
    let target = split(
        200,
        Axis::Horizontal,
        5_000,
        split(
            201,
            Axis::Horizontal,
            5_000,
            split(
                202,
                Axis::Horizontal,
                5_000,
                tabs(10, PanelId(10)),
                tabs(11, PanelId(11)),
            ),
            split(
                203,
                Axis::Horizontal,
                5_000,
                tabs(12, PanelId(12)),
                tabs(13, PanelId(13)),
            ),
        ),
        split(
            204,
            Axis::Horizontal,
            5_000,
            split(
                205,
                Axis::Horizontal,
                5_000,
                tabs(14, PanelId(14)),
                tabs(15, PanelId(15)),
            ),
            tabs(16, PanelId(16)),
        ),
    );
    let mut root = target;
    for index in 0..4u64 {
        root = split(
            500 + index,
            Axis::Vertical,
            5_000,
            tabs(600 + index, PanelId(100 + index)),
            root,
        );
    }
    Workspace::new(root, Vec::new())
}

#[test]
fn ws16_depth_overflow_refusal_is_atomic_at_depth_boundary() {
    let panels = catalog();
    let workspace = deep_grid_workspace();
    workspace
        .validate(&panels)
        .expect("depth-eight base validates");
    let before = workspace.clone();
    let request = GridArrangementRequest {
        window: WindowId::MAIN,
        target_group: GroupId(200),
        groups: (10..=16).map(GroupId).collect(),
        available_size: size(1_000.0, 1_000.0),
        new_split_groups: (901..=906).map(GroupId).collect(),
    };

    let mut transaction = workspace.begin_transaction();
    let error = transaction
        .arrange_grid(&panels, &request)
        .expect_err("depth-nine grid must be refused");
    let TransactionError::Validation(ValidationError::MaxDepthExceeded { depth, .. }) = error
    else {
        panic!("expected max-depth refusal, got {error:?}");
    };
    assert_eq!(depth, 9);
    assert_eq!(transaction.staged_workspace(), &before);
}

#[test]
fn ws16_wrong_split_id_count_is_explicit_and_non_mutating() {
    let panels = catalog();
    let workspace = fixture();
    let before = workspace.clone();
    let mut request = grid_request(vec![2, 3, 4, 5], 1_600.0, 900.0);
    request.new_split_groups.pop();

    let mut transaction = workspace.begin_transaction();
    assert_eq!(
        transaction.arrange_grid(&panels, &request),
        Err(TransactionError::ArrangementGroupCount {
            needed: 3,
            provided: 2
        })
    );
    assert_eq!(transaction.staged_workspace(), &before);
}
