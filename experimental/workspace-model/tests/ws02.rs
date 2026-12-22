use rizz_workspace_model::{
    Axis, FloatingRoot, GroupId, GroupMoveTarget, LayoutNode, PanelCatalog, PanelId,
    PanelMoveTarget, PanelSpec, Rect, Size, SolveOutcome, SplitGroup, SplitSide, TabGroup,
    TransactionError, ValidationError, WindowId, Workspace,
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
    let floating_split = split(
        20,
        Axis::Horizontal,
        4_500,
        tabs(21, &[MIXER], MIXER),
        tabs(22, &[DEVICES], DEVICES),
    );
    let floating = FloatingRoot {
        window: WindowId(1),
        rect: rect(64.0, 72.0, 1800.0, 800.0),
        root: floating_split,
    };
    (Workspace::new(main, vec![floating]), catalog())
}

fn main_rect() -> Rect {
    rect(0.0, 0.0, 1920.0, 1080.0)
}

fn group_exists(node: &LayoutNode, group: GroupId) -> bool {
    if node.group_id() == group {
        return true;
    }
    match node {
        LayoutNode::Tabs(_) => false,
        LayoutNode::Split(split) => {
            group_exists(&split.first, group) || group_exists(&split.second, group)
        }
    }
}

fn workspace_group_exists(workspace: &Workspace, group: GroupId) -> bool {
    group_exists(workspace.main(), group)
        || workspace
            .floats()
            .iter()
            .any(|floating| group_exists(&floating.root, group))
}

fn solved_panel_window(workspace: &Workspace, panels: &PanelCatalog, panel: PanelId) -> WindowId {
    match workspace
        .solve(panels, main_rect())
        .expect("workspace validates")
    {
        SolveOutcome::Solved(solution) => {
            solution
                .panel_rect(panel)
                .expect("panel has solved rect")
                .window
        }
        SolveOutcome::InsufficientSpace(failure) => {
            panic!("unexpected compact failure: {failure:?}")
        }
    }
}

#[test]
fn ws02_preview_commit_cross_window_panel_move_is_revision_checked() {
    let (mut workspace, panels) = fixture();
    assert_eq!(workspace.revision(), 0);

    let mut transaction = workspace.begin_transaction();
    transaction
        .move_panel(
            &panels,
            DEVICES,
            PanelMoveTarget::Tabs {
                group: GroupId(12),
                index: 1,
                activate: true,
            },
        )
        .expect("stage cross-window panel move");

    assert_eq!(workspace.revision(), 0);
    assert_eq!(
        solved_panel_window(&workspace, &panels, DEVICES),
        WindowId(1)
    );

    let preview = transaction
        .preview(&panels, main_rect())
        .expect("preview staged move");
    assert_eq!(preview.base_revision, 0);
    let SolveOutcome::Solved(preview_solution) = preview.outcome else {
        panic!("preview must solve");
    };
    let preview_devices = preview_solution
        .panel_rect(DEVICES)
        .expect("preview devices rect");
    assert_eq!(preview_devices.window, WindowId::MAIN);
    assert!(preview_devices.active);

    let revision = transaction
        .commit(&mut workspace, &panels)
        .expect("commit staged move");
    assert_eq!(revision, 1);
    assert_eq!(workspace.revision(), 1);
    workspace.validate(&panels).expect("commit validates");
    assert_eq!(
        solved_panel_window(&workspace, &panels, DEVICES),
        WindowId::MAIN
    );
    assert!(!workspace_group_exists(&workspace, GroupId(20)));
    assert!(workspace_group_exists(&workspace, GroupId(21)));
}

#[test]
fn ws02_second_transaction_at_same_base_is_stale_after_first_commit() {
    let (mut workspace, panels) = fixture();
    let mut first = workspace.begin_transaction();
    let mut second = workspace.begin_transaction();

    first
        .move_panel(
            &panels,
            DEVICES,
            PanelMoveTarget::Tabs {
                group: GroupId(12),
                index: 2,
                activate: false,
            },
        )
        .expect("stage first move");
    second
        .move_panel(
            &panels,
            MIXER,
            PanelMoveTarget::Tabs {
                group: GroupId(12),
                index: 2,
                activate: false,
            },
        )
        .expect("stage second move");

    first
        .commit(&mut workspace, &panels)
        .expect("first commit wins");
    assert_eq!(
        second.commit(&mut workspace, &panels),
        Err(TransactionError::StaleRevision {
            expected: 0,
            actual: 1,
        })
    );
    assert_eq!(workspace.revision(), 1);
    assert_eq!(solved_panel_window(&workspace, &panels, MIXER), WindowId(1));
}

#[test]
fn ws02_cancel_drops_staged_move_without_mutating_workspace() {
    let (workspace, panels) = fixture();
    let before = workspace.clone();
    let mut transaction = workspace.begin_transaction();
    transaction
        .move_panel(
            &panels,
            NOTES,
            PanelMoveTarget::NewFloatingRoot {
                window: WindowId(7),
                rect: rect(20.0, 20.0, 800.0, 500.0),
                new_tab_group: GroupId(70),
            },
        )
        .expect("stage move");

    assert_ne!(transaction.staged_workspace(), &before);
    assert_eq!(transaction.cancel(), 0);
    assert_eq!(workspace, before);
    assert_eq!(workspace.revision(), 0);
}

#[test]
fn ws02_whole_group_cross_window_move_preserves_subtree_in_new_float() {
    let (mut workspace, panels) = fixture();
    let mut transaction = workspace.begin_transaction();
    transaction
        .move_group(
            &panels,
            GroupId(11),
            GroupMoveTarget::NewFloatingRoot {
                window: WindowId(2),
                rect: rect(200.0, 120.0, 1500.0, 700.0),
            },
        )
        .expect("stage whole-group move");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit whole-group move");

    workspace.validate(&panels).expect("commit validates");
    assert_eq!(workspace.main().group_id(), GroupId(10));
    let floating = workspace
        .floats()
        .iter()
        .find(|floating| floating.window == WindowId(2))
        .expect("new floating root");
    assert_eq!(floating.root.group_id(), GroupId(11));
    assert!(group_exists(&floating.root, GroupId(12)));
    assert!(group_exists(&floating.root, GroupId(13)));
    assert_eq!(solved_panel_window(&workspace, &panels, NOTES), WindowId(2));
    assert_eq!(solved_panel_window(&workspace, &panels, FORGE), WindowId(2));
    assert_eq!(
        solved_panel_window(&workspace, &panels, ARRANGE),
        WindowId::MAIN
    );
}

#[test]
fn ws02_whole_group_can_move_beside_group_in_another_existing_window() {
    let (mut workspace, panels) = fixture();
    let mut transaction = workspace.begin_transaction();
    transaction
        .move_group(
            &panels,
            GroupId(11),
            GroupMoveTarget::BesideGroup {
                target_group: GroupId(21),
                new_split_group: GroupId(80),
                axis: Axis::Vertical,
                ratio_bp: 6_000,
                side: SplitSide::Second,
            },
        )
        .expect("stage whole-group beside move");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit beside move");

    assert!(workspace_group_exists(&workspace, GroupId(80)));
    assert_eq!(solved_panel_window(&workspace, &panels, NOTES), WindowId(1));
    assert_eq!(solved_panel_window(&workspace, &panels, MIXER), WindowId(1));
    assert_eq!(
        solved_panel_window(&workspace, &panels, ARRANGE),
        WindowId::MAIN
    );
}

#[test]
fn ws02_panel_can_move_beside_group_with_host_supplied_group_ids() {
    let (mut workspace, panels) = fixture();
    let mut transaction = workspace.begin_transaction();
    transaction
        .move_panel(
            &panels,
            FORGE,
            PanelMoveTarget::BesideGroup {
                target_group: GroupId(10),
                new_split_group: GroupId(90),
                new_tab_group: GroupId(91),
                axis: Axis::Horizontal,
                ratio_bp: 4_000,
                side: SplitSide::First,
            },
        )
        .expect("stage panel beside move");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit panel beside move");

    workspace.validate(&panels).expect("commit validates");
    assert!(workspace_group_exists(&workspace, GroupId(90)));
    assert!(workspace_group_exists(&workspace, GroupId(91)));
    assert_eq!(
        solved_panel_window(&workspace, &panels, FORGE),
        WindowId::MAIN
    );
}

#[test]
fn ws02_invalid_moves_are_rejected_before_staged_mutation() {
    let (workspace, panels) = fixture();
    let initial = workspace.clone();
    let mut transaction = workspace.begin_transaction();

    assert_eq!(
        transaction.move_panel(
            &panels,
            PanelId(99),
            PanelMoveTarget::Tabs {
                group: GroupId(12),
                index: 0,
                activate: false,
            },
        ),
        Err(TransactionError::UnknownPanel { panel: PanelId(99) })
    );
    assert_eq!(transaction.staged_workspace(), &initial);

    assert_eq!(
        transaction.move_panel(
            &panels,
            NOTES,
            PanelMoveTarget::Tabs {
                group: GroupId(99),
                index: 0,
                activate: false,
            },
        ),
        Err(TransactionError::TargetGroupNotFound { group: GroupId(99) })
    );
    assert_eq!(transaction.staged_workspace(), &initial);

    assert_eq!(
        transaction.move_panel(
            &panels,
            NOTES,
            PanelMoveTarget::Tabs {
                group: GroupId(11),
                index: 0,
                activate: false,
            },
        ),
        Err(TransactionError::TargetNotTabGroup { group: GroupId(11) })
    );
    assert_eq!(transaction.staged_workspace(), &initial);

    assert_eq!(
        transaction.move_panel(
            &panels,
            NOTES,
            PanelMoveTarget::Tabs {
                group: GroupId(12),
                index: 2,
                activate: false,
            },
        ),
        Err(TransactionError::InvalidTabIndex {
            group: GroupId(12),
            index: 2,
            len: 1,
        })
    );
    assert_eq!(transaction.staged_workspace(), &initial);

    assert!(matches!(
        transaction.move_panel(
            &panels,
            NOTES,
            PanelMoveTarget::BesideGroup {
                target_group: GroupId(13),
                new_split_group: GroupId(92),
                new_tab_group: GroupId(93),
                axis: Axis::Horizontal,
                ratio_bp: 0,
                side: SplitSide::First,
            },
        ),
        Err(TransactionError::Validation(
            ValidationError::InvalidSplitRatio {
                group: GroupId(92),
                ratio_bp: 0,
            }
        ))
    ));
    assert_eq!(transaction.staged_workspace(), &initial);
}

#[test]
fn ws02_group_move_into_own_subtree_is_rejected_without_mutation() {
    let (workspace, panels) = fixture();
    let initial = workspace.clone();
    let mut transaction = workspace.begin_transaction();

    assert_eq!(
        transaction.move_group(
            &panels,
            GroupId(11),
            GroupMoveTarget::BesideGroup {
                target_group: GroupId(12),
                new_split_group: GroupId(94),
                axis: Axis::Horizontal,
                ratio_bp: 5_000,
                side: SplitSide::First,
            },
        ),
        Err(TransactionError::TargetGroupNotFound { group: GroupId(12) })
    );
    assert_eq!(transaction.staged_workspace(), &initial);
}
