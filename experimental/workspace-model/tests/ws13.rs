use rizz_workspace_model::{
    Axis, FloatingRoot, GatherToMainRequest, GroupId, LayoutNode, PanelCatalog, PanelId, PanelSpec,
    Rect, Size, SplitGroup, TabGroup, TransactionError, ValidationError, WindowId, Workspace,
    WorkspaceCommand, WorkspaceCommandPlan,
};

const MAIN_A: PanelId = PanelId(1);
const TARGET: PanelId = PanelId(2);
const OTHER: PanelId = PanelId(3);
const CLOSED: PanelId = PanelId(4);
const F1A: PanelId = PanelId(11);
const F1B: PanelId = PanelId(12);
const F2A: PanelId = PanelId(21);
const F2B: PanelId = PanelId(22);
const DEEP_TARGET: PanelId = PanelId(30);
const DEEP_FLOAT: PanelId = PanelId(31);

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("valid size")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("valid rect")
}

fn spec(id: PanelId, kind: &str) -> PanelSpec {
    PanelSpec {
        id,
        kind: kind.to_owned(),
        min_size: size(10.0, 10.0),
    }
}

fn catalog() -> PanelCatalog {
    let mut specs = vec![
        spec(MAIN_A, "main-a"),
        spec(TARGET, "target"),
        spec(OTHER, "other"),
        spec(CLOSED, "closed"),
        spec(F1A, "f1a"),
        spec(F1B, "f1b"),
        spec(F2A, "f2a"),
        spec(F2B, "f2b"),
        spec(DEEP_TARGET, "deep-target"),
        spec(DEEP_FLOAT, "deep-float"),
    ];
    for index in 0..7 {
        specs.push(spec(PanelId(100 + index), "deep-filler"));
    }
    PanelCatalog::new(specs).expect("catalog")
}

fn tabs(id: u64, members: &[PanelId], active: PanelId) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: members.to_vec(),
        active,
    })
}

fn one_tab(id: u64, panel: PanelId) -> LayoutNode {
    tabs(id, &[panel], panel)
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
    let main = split(
        100,
        Axis::Horizontal,
        5_000,
        one_tab(1, MAIN_A),
        split(
            101,
            Axis::Vertical,
            6_000,
            one_tab(2, TARGET),
            tabs(3, &[OTHER, CLOSED], OTHER),
        ),
    );
    let float1 = FloatingRoot {
        window: WindowId(1),
        rect: rect(10.0, 20.0, 500.0, 300.0),
        root: split(
            201,
            Axis::Horizontal,
            7_000,
            one_tab(202, F1A),
            one_tab(203, F1B),
        ),
    };
    let float2 = FloatingRoot {
        window: WindowId(2),
        rect: rect(40.0, 50.0, 500.0, 300.0),
        root: split(
            301,
            Axis::Vertical,
            3_000,
            one_tab(302, F2A),
            one_tab(303, F2B),
        ),
    };
    Workspace::new(main, vec![float1, float2])
}

fn gather_request() -> GatherToMainRequest {
    GatherToMainRequest {
        windows: vec![WindowId(2), WindowId(1)],
        target_group: GroupId(2),
        axis: Axis::Horizontal,
        new_split_groups: vec![GroupId(901), GroupId(902)],
    }
}

fn close_closed_panel(workspace: &mut Workspace, panels: &PanelCatalog) {
    let mut transaction = workspace.begin_transaction();
    transaction
        .close_panel(panels, CLOSED)
        .expect("stage close");
    transaction.commit(workspace, panels).expect("commit close");
}

fn preorder_groups(node: &LayoutNode, output: &mut Vec<u64>) {
    output.push(node.group_id().0);
    if let LayoutNode::Split(split) = node {
        preorder_groups(&split.first, output);
        preorder_groups(&split.second, output);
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
fn ws13_gather_to_main_preserves_selected_subtree_ids_order_and_closed_items() {
    let panels = catalog();
    let mut workspace = fixture();
    close_closed_panel(&mut workspace, &panels);
    let closed_before = workspace.closed_items().to_vec();

    let mut transaction = workspace.begin_transaction();
    transaction
        .gather_to_main(&panels, &gather_request())
        .expect("stage gather");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit gather");

    assert!(workspace.floats().is_empty());
    assert_eq!(workspace.closed_items(), closed_before.as_slice());
    let mut ids = Vec::new();
    preorder_groups(workspace.main(), &mut ids);
    assert_eq!(
        ids,
        vec![100, 1, 101, 901, 2, 902, 301, 302, 303, 201, 202, 203, 3],
        "target is first, then floating roots in request order, with internal subtree IDs preserved"
    );
    assert_eq!(ratio(workspace.main(), GroupId(901)), Some(3_333));
    assert_eq!(ratio(workspace.main(), GroupId(902)), Some(5_000));
    assert_eq!(ratio(workspace.main(), GroupId(301)), Some(3_000));
    assert_eq!(ratio(workspace.main(), GroupId(201)), Some(7_000));
    workspace
        .validate(&panels)
        .expect("gathered workspace validates");
}

#[test]
fn ws13_gather_command_cancel_is_undo_equivalent() {
    let panels = catalog();
    let workspace = fixture();
    let before = workspace.clone();
    let plan = WorkspaceCommandPlan::single(WorkspaceCommand::GatherToMain {
        request: gather_request(),
    });

    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, &panels)
        .expect("execute gather command");
    assert_ne!(transaction.staged_workspace(), &before);
    assert_eq!(transaction.cancel(), 0);
    assert_eq!(workspace, before);
}

#[test]
fn ws13_stale_plan_inside_batch_rolls_back_closed_and_gathered_state() {
    let panels = catalog();
    let workspace = fixture();
    let before = workspace.clone();
    let plan = WorkspaceCommandPlan::new(vec![
        WorkspaceCommand::CloseGroup { group: GroupId(2) },
        WorkspaceCommand::GatherToMain {
            request: gather_request(),
        },
    ])
    .expect("batch plan");

    let mut transaction = workspace.begin_transaction();
    assert!(plan.execute(&mut transaction, &panels).is_err());
    assert_eq!(transaction.staged_workspace(), &before);
    assert!(transaction.staged_workspace().closed_items().is_empty());
    assert_eq!(transaction.staged_workspace().floats().len(), 2);
}

#[test]
fn ws13_deep_overflow_is_refused_before_mutation() {
    let panels = catalog();
    let mut deep = one_tab(90, DEEP_TARGET);
    for index in 0..7u64 {
        deep = split(
            500 + index,
            Axis::Vertical,
            5_000,
            one_tab(80 + index, PanelId(100 + index)),
            deep,
        );
    }
    let floating = FloatingRoot {
        window: WindowId(1),
        rect: rect(0.0, 0.0, 200.0, 200.0),
        root: one_tab(91, DEEP_FLOAT),
    };
    let workspace = Workspace::new(deep, vec![floating]);
    workspace
        .validate(&panels)
        .expect("depth-eight base is valid");
    let before = workspace.clone();
    let request = GatherToMainRequest {
        windows: vec![WindowId(1)],
        target_group: GroupId(90),
        axis: Axis::Horizontal,
        new_split_groups: vec![GroupId(901)],
    };

    let mut transaction = workspace.begin_transaction();
    let error = transaction
        .gather_to_main(&panels, &request)
        .expect_err("depth nine gather must be refused");
    let TransactionError::Validation(ValidationError::MaxDepthExceeded { depth, .. }) = error
    else {
        panic!("expected max-depth validation refusal, got {error:?}");
    };
    assert_eq!(depth, 9);
    assert_eq!(transaction.staged_workspace(), &before);
}

#[test]
fn ws13_invalid_selection_and_id_count_are_explicit_and_non_mutating() {
    let panels = catalog();
    let workspace = fixture();
    let before = workspace.clone();

    let mut empty = workspace.begin_transaction();
    let mut request = gather_request();
    request.windows.clear();
    assert_eq!(
        empty.gather_to_main(&panels, &request),
        Err(TransactionError::InvalidGather {
            reason: "at least one floating window is required"
        })
    );
    assert_eq!(empty.staged_workspace(), &before);

    let mut duplicate = workspace.begin_transaction();
    let mut request = gather_request();
    request.windows = vec![WindowId(1), WindowId(1)];
    assert_eq!(
        duplicate.gather_to_main(&panels, &request),
        Err(TransactionError::InvalidGather {
            reason: "duplicate floating window selection"
        })
    );
    assert_eq!(duplicate.staged_workspace(), &before);

    let mut short_ids = workspace.begin_transaction();
    let mut request = gather_request();
    request.new_split_groups.pop();
    assert_eq!(
        short_ids.gather_to_main(&panels, &request),
        Err(TransactionError::ArrangementGroupCount {
            needed: 2,
            provided: 1
        })
    );
    assert_eq!(short_ids.staged_workspace(), &before);

    let mut missing = workspace.begin_transaction();
    let mut request = gather_request();
    request.windows = vec![WindowId(9), WindowId(1)];
    assert_eq!(
        missing.gather_to_main(&panels, &request),
        Err(TransactionError::UnknownWindow {
            window: WindowId(9)
        })
    );
    assert_eq!(missing.staged_workspace(), &before);
}
