use rizz_workspace_model::{
    Axis, FloatingRoot, GroupId, LayoutNode, PanelCatalog, PanelId, PanelSpec, Rect, Size,
    SolveOutcome, SplitGroup, TabGroup, TransactionError, WindowId, Workspace, WorkspaceCommand,
    WorkspaceCommandPlan,
};

const A: PanelId = PanelId(1);
const B: PanelId = PanelId(2);
const C: PanelId = PanelId(3);
const D: PanelId = PanelId(4);
const MAIN_ONLY: PanelId = PanelId(5);
const FLOAT_LEFT: PanelId = PanelId(6);
const FLOAT_RIGHT: PanelId = PanelId(7);

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("valid test size")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("valid test rect")
}

fn spec(id: PanelId, kind: &str) -> PanelSpec {
    PanelSpec {
        id,
        kind: kind.to_owned(),
        min_size: size(10.0, 10.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![
        spec(A, "a"),
        spec(B, "b"),
        spec(C, "c"),
        spec(D, "d"),
        spec(MAIN_ONLY, "main-only"),
        spec(FLOAT_LEFT, "float-left"),
        spec(FLOAT_RIGHT, "float-right"),
    ])
    .expect("fixture catalog")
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

fn uneven_workspace() -> Workspace {
    Workspace::new(
        split(
            100,
            Axis::Horizontal,
            9_000,
            tabs(1, A),
            split(
                101,
                Axis::Vertical,
                1_000,
                tabs(2, B),
                split(102, Axis::Horizontal, 9_000, tabs(3, C), tabs(4, D)),
            ),
        ),
        Vec::new(),
    )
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

fn ratios(workspace: &Workspace) -> [u16; 3] {
    [
        ratio(workspace.main(), GroupId(100)).expect("root ratio"),
        ratio(workspace.main(), GroupId(101)).expect("middle ratio"),
        ratio(workspace.main(), GroupId(102)).expect("inner ratio"),
    ]
}

fn assert_close(actual: f64, expected: f64, epsilon: f64) {
    assert!(
        (actual - expected).abs() <= epsilon,
        "expected {expected} ± {epsilon}, got {actual}"
    );
}

fn solved(workspace: &Workspace, panels: &PanelCatalog) -> rizz_workspace_model::LayoutSolution {
    match workspace
        .solve(panels, rect(0.0, 0.0, 1_200.0, 900.0))
        .expect("workspace validates")
    {
        SolveOutcome::Solved(solution) => solution,
        SolveOutcome::InsufficientSpace(failure) => panic!("unexpected failure: {failure:?}"),
    }
}

fn area(workspace: &Workspace, panels: &PanelCatalog, panel: PanelId) -> f64 {
    let rect = solved(workspace, panels)
        .panel_rect(panel)
        .unwrap_or_else(|| panic!("panel {panel:?} geometry"))
        .rect;
    rect.width() * rect.height()
}

fn group_ids(node: &LayoutNode, output: &mut Vec<u64>) {
    output.push(node.group_id().0);
    if let LayoutNode::Split(split) = node {
        group_ids(&split.first, output);
        group_ids(&split.second, output);
    }
}

#[test]
fn ws12_equalize_subtree_updates_only_that_subtree_in_one_revision() {
    let panels = catalog();
    let mut workspace = uneven_workspace();
    let before = workspace.clone();

    let mut transaction = workspace.begin_transaction();
    transaction
        .equalize_subtree(&panels, GroupId(101))
        .expect("stage subtree equalize");
    assert_ne!(transaction.staged_workspace(), &before);
    let revision = transaction
        .commit(&mut workspace, &panels)
        .expect("commit subtree equalize");

    assert_eq!(revision, 1);
    assert_eq!(workspace.revision(), 1);
    assert_eq!(ratios(&workspace), [9_000, 3_333, 5_000]);
    assert!(workspace.collapsed_groups().is_empty());
    assert!(workspace.maximized_groups().is_empty());
}

#[test]
fn ws12_equalize_window_handles_uneven_leaf_counts_and_orthogonal_splits() {
    let panels = catalog();
    let mut workspace = uneven_workspace();
    let plan = WorkspaceCommandPlan::single(WorkspaceCommand::EqualizeWindow {
        window: WindowId::MAIN,
    });
    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, &panels)
        .expect("execute equalize command");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit equalize command");

    assert_eq!(ratios(&workspace), [2_500, 3_333, 5_000]);

    let solution = solved(&workspace, &panels);
    let a = solution.panel_rect(A).expect("a rect").rect;
    let b = solution.panel_rect(B).expect("b rect").rect;
    let c = solution.panel_rect(C).expect("c rect").rect;
    let d = solution.panel_rect(D).expect("d rect").rect;
    assert_close(a.width(), 300.0, 0.01);
    assert_close(b.height(), 300.0, 0.05);
    assert_close(c.width(), 450.0, 0.05);
    assert_close(d.width(), 450.0, 0.05);

    let areas = [
        a.width() * a.height(),
        b.width() * b.height(),
        c.width() * c.height(),
        d.width() * d.height(),
    ];
    for tile_area in areas {
        assert_close(tile_area, 270_000.0, 100.0);
    }

    let mut ids = Vec::new();
    group_ids(workspace.main(), &mut ids);
    assert_eq!(ids, vec![100, 1, 101, 2, 102, 3, 4]);
}

#[test]
fn ws12_collapsed_leaves_do_not_take_visible_share_and_hidden_state_is_preserved() {
    let panels = catalog();
    let mut workspace = uneven_workspace();
    let mut collapse = workspace.begin_transaction();
    collapse
        .collapse_group(&panels, GroupId(3))
        .expect("stage collapse");
    collapse
        .commit(&mut workspace, &panels)
        .expect("commit collapse");
    let collapsed_before = workspace.collapsed_groups().clone();

    let mut transaction = workspace.begin_transaction();
    transaction
        .equalize_window(&panels, WindowId::MAIN)
        .expect("stage window equalize");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit window equalize");

    assert_eq!(workspace.collapsed_groups(), &collapsed_before);
    assert_eq!(ratios(&workspace), [3_333, 5_000, 9_000]);
    assert!(solved(&workspace, &panels).panel_rect(C).is_none());

    let visible_areas = [
        area(&workspace, &panels, A),
        area(&workspace, &panels, B),
        area(&workspace, &panels, D),
    ];
    for tile_area in visible_areas {
        assert_close(tile_area, 360_000.0, 100.0);
    }
}

#[test]
fn ws12_equalize_floating_window_is_window_local() {
    let panels = catalog();
    let main = tabs(5, MAIN_ONLY);
    let float = FloatingRoot {
        window: WindowId(1),
        rect: rect(20.0, 30.0, 500.0, 300.0),
        root: split(
            200,
            Axis::Horizontal,
            9_000,
            tabs(6, FLOAT_LEFT),
            tabs(7, FLOAT_RIGHT),
        ),
    };
    let mut workspace = Workspace::new(main, vec![float]);

    let mut transaction = workspace.begin_transaction();
    transaction
        .equalize_window(&panels, WindowId(1))
        .expect("stage floating equalize");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit floating equalize");

    let floating = &workspace.floats()[0];
    assert_eq!(ratio(&floating.root, GroupId(200)), Some(5_000));
    assert_eq!(workspace.main().group_id(), GroupId(5));
    assert_eq!(
        transaction_error_for_unknown_window(&workspace, &panels),
        TransactionError::UnknownWindow {
            window: WindowId(9)
        }
    );
}

fn transaction_error_for_unknown_window(
    workspace: &Workspace,
    panels: &PanelCatalog,
) -> TransactionError {
    workspace
        .begin_transaction()
        .equalize_window(panels, WindowId(9))
        .expect_err("unknown window must fail")
}

#[test]
fn ws12_tab_subtree_is_noop_and_invalid_target_leaves_staged_workspace_unchanged() {
    let panels = catalog();
    let workspace = uneven_workspace();
    let initial = workspace.clone();

    let mut tab_transaction = workspace.begin_transaction();
    tab_transaction
        .equalize_subtree(&panels, GroupId(1))
        .expect("tab subtree equalize is an explicit no-op");
    assert_eq!(tab_transaction.staged_workspace(), &initial);

    let mut invalid = workspace.begin_transaction();
    assert_eq!(
        invalid.equalize_subtree(&panels, GroupId(99)),
        Err(TransactionError::UnknownGroup { group: GroupId(99) })
    );
    assert_eq!(invalid.staged_workspace(), &initial);
}

#[test]
fn ws12_equalize_inside_failed_batch_rolls_back_as_one_transaction() {
    let panels = catalog();
    let workspace = uneven_workspace();
    let initial = workspace.clone();
    let plan = WorkspaceCommandPlan::new(vec![
        WorkspaceCommand::EqualizeWindow {
            window: WindowId::MAIN,
        },
        WorkspaceCommand::SetSplitRatio {
            group: GroupId(100),
            ratio_bp: 0,
        },
    ])
    .expect("two-step plan");

    let mut transaction = workspace.begin_transaction();
    assert!(plan.execute(&mut transaction, &panels).is_err());
    assert_eq!(transaction.staged_workspace(), &initial);
}
