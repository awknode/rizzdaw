use rizz_workspace_model::{
    Axis, FloatingRoot, GroupId, LayoutNode, PanelCatalog, PanelId, PanelSpec, Rect, Size,
    SplitGroup, TabGroup, TabGroupStackMoveRequest, TransactionError, WindowId, Workspace,
    WorkspaceCommand, WorkspaceCommandPlan,
};

const MAIN_A: PanelId = PanelId(1);
const TARGET: PanelId = PanelId(2);
const SOURCE_A: PanelId = PanelId(11);
const SOURCE_B: PanelId = PanelId(12);
const FLOAT_KEEP: PanelId = PanelId(13);

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("valid size")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("valid rect")
}

fn spec(id: PanelId) -> PanelSpec {
    PanelSpec {
        id,
        kind: format!("panel-{}", id.0),
        min_size: size(10.0, 10.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![
        spec(MAIN_A),
        spec(TARGET),
        spec(SOURCE_A),
        spec(SOURCE_B),
        spec(FLOAT_KEEP),
    ])
    .expect("catalog")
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

fn fixture(source_is_whole_float: bool) -> Workspace {
    let source = tabs(202, &[SOURCE_A, SOURCE_B], SOURCE_B);
    let float_root = if source_is_whole_float {
        source
    } else {
        split(
            201,
            Axis::Horizontal,
            5_000,
            source,
            one_tab(203, FLOAT_KEEP),
        )
    };
    Workspace::new(
        split(
            100,
            Axis::Horizontal,
            5_000,
            one_tab(1, MAIN_A),
            one_tab(2, TARGET),
        ),
        vec![FloatingRoot {
            window: WindowId(1),
            rect: rect(10.0, 20.0, 500.0, 300.0),
            root: float_root,
        }],
    )
}

fn request(index: usize) -> TabGroupStackMoveRequest {
    TabGroupStackMoveRequest {
        source_group: GroupId(202),
        target_group: GroupId(2),
        index,
    }
}

fn tab_group(node: &LayoutNode, group: GroupId) -> Option<&TabGroup> {
    match node {
        LayoutNode::Tabs(tab) if tab.id == group => Some(tab),
        LayoutNode::Tabs(_) => None,
        LayoutNode::Split(split) => {
            tab_group(&split.first, group).or_else(|| tab_group(&split.second, group))
        }
    }
}

#[test]
fn ws17_preflight_and_cross_window_stack_move_preserve_order_and_selected_tab() {
    let panels = catalog();
    let mut workspace = fixture(false);
    let preflight = workspace
        .preflight_tab_group_stack_move(request(1))
        .expect("preflight");
    assert_eq!(preflight.source_window, WindowId(1));
    assert_eq!(preflight.target_window, WindowId::MAIN);
    assert_eq!(preflight.moved_panels, vec![SOURCE_A, SOURCE_B]);
    assert_eq!(preflight.active_panel, SOURCE_B);
    assert_eq!(preflight.index, 1);
    assert_eq!(preflight.retires_window, None);

    let plan = WorkspaceCommandPlan::single(WorkspaceCommand::MoveTabGroupIntoStack {
        request: request(1),
    });
    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, &panels)
        .expect("execute stack move");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit stack move");

    let target = tab_group(workspace.main(), GroupId(2)).expect("target group");
    assert_eq!(target.members, vec![TARGET, SOURCE_A, SOURCE_B]);
    assert_eq!(target.active, SOURCE_B);
    assert!(tab_group(workspace.main(), GroupId(202)).is_none());
    assert_eq!(workspace.floats().len(), 1);
    assert!(
        matches!(workspace.floats()[0].root, LayoutNode::Tabs(ref tab) if tab.id == GroupId(203))
    );
}

#[test]
fn ws17_last_float_is_retired_when_whole_source_root_moves_to_main_stack() {
    let panels = catalog();
    let mut workspace = fixture(true);
    let preflight = workspace
        .preflight_tab_group_stack_move(request(1))
        .expect("preflight");
    assert_eq!(preflight.retires_window, Some(WindowId(1)));

    let mut transaction = workspace.begin_transaction();
    transaction
        .move_tab_group_into_stack(&panels, request(1))
        .expect("stage move");
    transaction.commit(&mut workspace, &panels).expect("commit");

    assert!(workspace.floats().is_empty());
    let target = tab_group(workspace.main(), GroupId(2)).expect("target group");
    assert_eq!(target.members, vec![TARGET, SOURCE_A, SOURCE_B]);
    assert_eq!(target.active, SOURCE_B);
}

#[test]
fn ws17_invalid_index_and_group_kinds_are_preflight_errors_without_mutation() {
    let workspace = fixture(false);
    assert_eq!(
        workspace.preflight_tab_group_stack_move(request(2)),
        Err(TransactionError::InvalidTabIndex {
            group: GroupId(2),
            index: 2,
            len: 1
        })
    );
    assert_eq!(
        workspace.preflight_tab_group_stack_move(TabGroupStackMoveRequest {
            source_group: GroupId(201),
            target_group: GroupId(2),
            index: 0,
        }),
        Err(TransactionError::InvalidTabGroupMove {
            reason: "source group is not a tab group"
        })
    );
    assert_eq!(
        workspace.preflight_tab_group_stack_move(TabGroupStackMoveRequest {
            source_group: GroupId(202),
            target_group: GroupId(100),
            index: 0,
        }),
        Err(TransactionError::TargetNotTabGroup {
            group: GroupId(100)
        })
    );
    assert_eq!(
        workspace.preflight_tab_group_stack_move(TabGroupStackMoveRequest {
            source_group: GroupId(202),
            target_group: GroupId(202),
            index: 0,
        }),
        Err(TransactionError::InvalidTabGroupMove {
            reason: "source and target groups must differ"
        })
    );
}

#[test]
fn ws17_failed_batch_rolls_back_close_before_stack_move() {
    let panels = catalog();
    let workspace = fixture(false);
    let before = workspace.clone();
    let plan = WorkspaceCommandPlan::new(vec![
        WorkspaceCommand::CloseGroup { group: GroupId(2) },
        WorkspaceCommand::MoveTabGroupIntoStack {
            request: request(1),
        },
    ])
    .expect("plan");

    let mut transaction = workspace.begin_transaction();
    assert!(matches!(
        plan.execute(&mut transaction, &panels),
        Err(TransactionError::UnknownGroup { .. })
            | Err(TransactionError::TargetGroupNotFound { .. })
    ));
    assert_eq!(transaction.staged_workspace(), &before);
}

#[test]
fn ws17_collapsed_source_or_target_is_rejected_before_staging() {
    let panels = catalog();
    let mut workspace = fixture(false);
    let mut collapse = workspace.begin_transaction();
    collapse
        .collapse_group(&panels, GroupId(201))
        .expect("collapse source ancestor");
    collapse
        .commit(&mut workspace, &panels)
        .expect("commit collapse");
    let before = workspace.clone();

    assert_eq!(
        workspace.preflight_tab_group_stack_move(request(1)),
        Err(TransactionError::GroupCollapsed {
            group: GroupId(202)
        })
    );
    let mut transaction = workspace.begin_transaction();
    assert_eq!(
        transaction.move_tab_group_into_stack(&panels, request(1)),
        Err(TransactionError::GroupCollapsed {
            group: GroupId(202)
        })
    );
    assert_eq!(transaction.staged_workspace(), &before);
}
