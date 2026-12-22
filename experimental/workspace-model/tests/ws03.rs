use rizz_workspace_model::{
    Axis, ClosedItem, EqualArrangement, FloatingRoot, GroupId, GroupMoveTarget, LayoutNode,
    PanelCatalog, PanelId, PanelMoveTarget, PanelSpec, Rect, RedockPlacement, Size, SolveOutcome,
    SplitGroup, SplitSide, TabGroup, TransactionError, WindowId, Workspace,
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

fn small_catalog() -> PanelCatalog {
    PanelCatalog::new(vec![
        spec(ARRANGE, "arrange", 100.0, 100.0),
        spec(NOTES, "notes", 100.0, 100.0),
        spec(AUTOMATION, "automation", 100.0, 100.0),
        spec(FORGE, "forge", 100.0, 100.0),
        spec(MIXER, "mixer", 100.0, 100.0),
        spec(DEVICES, "devices", 100.0, 100.0),
    ])
    .expect("small fixture catalog")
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

fn solution(workspace: &Workspace, panels: &PanelCatalog) -> rizz_workspace_model::LayoutSolution {
    solution_at(workspace, panels, main_rect())
}

fn solution_at(
    workspace: &Workspace,
    panels: &PanelCatalog,
    area: Rect,
) -> rizz_workspace_model::LayoutSolution {
    match workspace.solve(panels, area).expect("workspace validates") {
        SolveOutcome::Solved(solution) => solution,
        SolveOutcome::InsufficientSpace(failure) => {
            panic!("unexpected compact failure: {failure:?}")
        }
    }
}

fn assert_close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "expected {expected} +/- {tolerance}, got {actual}"
    );
}

fn assert_rect(actual: Rect, x: f64, y: f64, width: f64, height: f64) {
    assert_close(actual.x(), x, 1e-8);
    assert_close(actual.y(), y, 1e-8);
    assert_close(actual.width(), width, 1e-8);
    assert_close(actual.height(), height, 1e-8);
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

fn move_to_float(
    workspace: &mut Workspace,
    panels: &PanelCatalog,
    panel: PanelId,
    window: u64,
    group: u64,
) {
    let mut transaction = workspace.begin_transaction();
    transaction
        .move_panel(
            panels,
            panel,
            PanelMoveTarget::NewFloatingRoot {
                window: WindowId(window),
                rect: rect(400.0, 100.0, 900.0, 600.0),
                new_tab_group: GroupId(group),
            },
        )
        .expect("stage float move");
    transaction
        .commit(workspace, panels)
        .expect("commit float move");
}

#[test]
fn ws03_close_and_reopen_panel_keeps_bounded_ownership() {
    let (mut workspace, panels) = fixture();
    let mut close = workspace.begin_transaction();
    close.close_panel(&panels, DEVICES).expect("stage close");
    close.commit(&mut workspace, &panels).expect("commit close");

    assert_eq!(workspace.closed_items(), &[ClosedItem::Panel(DEVICES)]);
    assert!(solution(&workspace, &panels).panel_rect(DEVICES).is_none());
    assert_eq!(
        workspace.validate(&panels).expect("valid").panel_count,
        6,
        "closed panels remain in the bounded ownership inventory"
    );

    let mut reopen = workspace.begin_transaction();
    reopen
        .reopen_panel(
            &panels,
            DEVICES,
            PanelMoveTarget::Tabs {
                group: GroupId(12),
                index: 1,
                activate: true,
            },
        )
        .expect("stage reopen");
    reopen
        .commit(&mut workspace, &panels)
        .expect("commit reopen");

    assert!(workspace.closed_items().is_empty());
    let devices = solution(&workspace, &panels)
        .panel_rect(DEVICES)
        .expect("devices visible");
    assert_eq!(devices.window, WindowId::MAIN);
    assert!(devices.active);
}

#[test]
fn ws03_close_and_reopen_group_preserves_exact_subtree() {
    let (mut workspace, panels) = fixture();
    let mut close = workspace.begin_transaction();
    close
        .close_group(&panels, GroupId(11))
        .expect("stage close");
    close.commit(&mut workspace, &panels).expect("commit close");

    assert!(matches!(
        workspace.closed_items().first(),
        Some(ClosedItem::Group(node)) if node.group_id() == GroupId(11)
    ));
    assert!(!workspace_group_exists(&workspace, GroupId(11)));
    assert!(solution(&workspace, &panels).panel_rect(NOTES).is_none());

    let mut reopen = workspace.begin_transaction();
    reopen
        .reopen_group(
            &panels,
            GroupId(11),
            GroupMoveTarget::BesideGroup {
                target_group: GroupId(10),
                new_split_group: GroupId(80),
                axis: Axis::Vertical,
                ratio_bp: 4_000,
                side: SplitSide::Second,
            },
        )
        .expect("stage reopen group");
    reopen
        .commit(&mut workspace, &panels)
        .expect("commit reopen group");

    assert!(workspace.closed_items().is_empty());
    assert!(workspace_group_exists(&workspace, GroupId(11)));
    assert!(workspace_group_exists(&workspace, GroupId(12)));
    assert!(solution(&workspace, &panels).panel_rect(NOTES).is_some());
}

#[test]
fn ws03_collapse_and_expand_preserves_topology_and_geometry() {
    let (mut workspace, panels) = fixture();
    let before_solution = solution(&workspace, &panels);
    let before_topology = workspace.main().clone();

    let mut collapse = workspace.begin_transaction();
    collapse
        .collapse_group(&panels, GroupId(11))
        .expect("stage collapse");
    collapse
        .commit(&mut workspace, &panels)
        .expect("commit collapse");

    assert!(workspace.collapsed_groups().contains(&GroupId(11)));
    assert_eq!(workspace.main(), &before_topology);
    let collapsed_solution = solution(&workspace, &panels);
    assert!(collapsed_solution.panel_rect(NOTES).is_none());
    assert!(collapsed_solution.panel_rect(FORGE).is_none());
    let arrange = collapsed_solution.panel_rect(ARRANGE).expect("arrange");
    assert_rect(arrange.rect, 0.0, 0.0, 1920.0, 1080.0);
    assert!(collapsed_solution.splitter_rect(GroupId(9)).is_none());

    let mut expand = workspace.begin_transaction();
    expand
        .expand_group(&panels, GroupId(11))
        .expect("stage expand");
    expand
        .commit(&mut workspace, &panels)
        .expect("commit expand");

    assert!(workspace.collapsed_groups().is_empty());
    assert_eq!(solution(&workspace, &panels), before_solution);
}

#[test]
fn ws03_maximize_is_window_local_projection_and_restore_is_exact() {
    let (mut workspace, panels) = fixture();
    let before_solution = solution(&workspace, &panels);
    let before_main = workspace.main().clone();

    let mut maximize = workspace.begin_transaction();
    maximize
        .maximize_group(&panels, WindowId::MAIN, GroupId(12))
        .expect("stage maximize");
    maximize
        .commit(&mut workspace, &panels)
        .expect("commit maximize");

    assert_eq!(
        workspace.maximized_groups().get(&WindowId::MAIN),
        Some(&GroupId(12))
    );
    assert_eq!(workspace.main(), &before_main);
    let maximized = solution(&workspace, &panels);
    let notes = maximized.panel_rect(NOTES).expect("notes maximized");
    assert_rect(notes.rect, 0.0, 0.0, 1920.0, 1080.0);
    assert!(maximized.panel_rect(ARRANGE).is_none());
    assert!(maximized.panel_rect(FORGE).is_none());
    assert!(
        maximized.panel_rect(MIXER).is_some(),
        "other window unaffected"
    );

    let mut restore = workspace.begin_transaction();
    restore
        .restore_window(&panels, WindowId::MAIN)
        .expect("stage restore");
    restore
        .commit(&mut workspace, &panels)
        .expect("commit restore");

    assert!(workspace.maximized_groups().is_empty());
    assert_eq!(workspace.main(), &before_main);
    assert_eq!(solution(&workspace, &panels), before_solution);
}

#[test]
fn ws03_redock_window_preserves_root_and_retires_float() {
    let (mut workspace, panels) = fixture();
    let mut transaction = workspace.begin_transaction();
    transaction
        .redock_window(
            &panels,
            WindowId(1),
            RedockPlacement {
                target_group: GroupId(12),
                new_split_group: GroupId(90),
                axis: Axis::Horizontal,
                ratio_bp: 5_000,
                side: SplitSide::Second,
            },
        )
        .expect("stage redock");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit redock");

    assert!(workspace.floats().is_empty());
    assert!(workspace_group_exists(&workspace, GroupId(20)));
    assert!(workspace_group_exists(&workspace, GroupId(90)));
    let solved = solution_at(&workspace, &panels, rect(0.0, 0.0, 2560.0, 1440.0));
    assert_eq!(
        solved.panel_rect(MIXER).expect("mixer").window,
        WindowId::MAIN
    );
    assert_eq!(
        solved.panel_rect(DEVICES).expect("devices").window,
        WindowId::MAIN
    );
}

#[test]
fn ws03_gather_floats_places_four_floats_in_equal_2x2_cells() {
    let (mut workspace, panels) = fixture();
    move_to_float(&mut workspace, &panels, AUTOMATION, 2, 70);
    move_to_float(&mut workspace, &panels, FORGE, 3, 71);
    move_to_float(&mut workspace, &panels, NOTES, 4, 72);
    assert_eq!(workspace.floats().len(), 4);

    let mut gather = workspace.begin_transaction();
    gather
        .gather_floats(
            &panels,
            rect(100.0, 50.0, 1200.0, 600.0),
            EqualArrangement::Grid2x2,
        )
        .expect("stage gather");
    gather
        .commit(&mut workspace, &panels)
        .expect("commit gather");

    let expected = [
        (WindowId(1), 100.0, 50.0),
        (WindowId(2), 700.0, 50.0),
        (WindowId(3), 100.0, 350.0),
        (WindowId(4), 700.0, 350.0),
    ];
    for (window, x, y) in expected {
        let floating = workspace
            .floats()
            .iter()
            .find(|floating| floating.window == window)
            .expect("floating root");
        assert_rect(floating.rect, x, y, 600.0, 300.0);
    }
}

#[test]
fn ws03_arrange_window_horizontal_preserves_terminal_tab_groups() {
    let (mut workspace, _) = fixture();
    let panels = small_catalog();
    let mut arrange = workspace.begin_transaction();
    arrange
        .arrange_window(
            &panels,
            WindowId::MAIN,
            EqualArrangement::Horizontal,
            &[GroupId(80), GroupId(81)],
        )
        .expect("stage horizontal arrangement");
    arrange
        .commit(&mut workspace, &panels)
        .expect("commit horizontal arrangement");

    assert!(workspace_group_exists(&workspace, GroupId(10)));
    assert!(workspace_group_exists(&workspace, GroupId(12)));
    assert!(workspace_group_exists(&workspace, GroupId(13)));
    assert!(workspace_group_exists(&workspace, GroupId(80)));
    assert!(workspace_group_exists(&workspace, GroupId(81)));
    let solved = solution(&workspace, &panels);
    for panel in [ARRANGE, NOTES, FORGE] {
        let width = solved.panel_rect(panel).expect("panel").rect.width();
        assert_close(width, 640.0, 0.2);
    }
}

#[test]
fn ws03_arrange_window_vertical_preserves_terminal_tab_groups() {
    let (mut workspace, _) = fixture();
    let panels = small_catalog();
    let mut arrange = workspace.begin_transaction();
    arrange
        .arrange_window(
            &panels,
            WindowId::MAIN,
            EqualArrangement::Vertical,
            &[GroupId(80), GroupId(81)],
        )
        .expect("stage vertical arrangement");
    arrange
        .commit(&mut workspace, &panels)
        .expect("commit vertical arrangement");

    let solved = solution(&workspace, &panels);
    for panel in [ARRANGE, NOTES, FORGE] {
        let height = solved.panel_rect(panel).expect("panel").rect.height();
        assert_close(height, 360.0, 0.2);
    }
}

#[test]
fn ws03_arrange_window_2x2_produces_equal_quadrants() {
    let (mut workspace, panels) = fixture();
    let mut move_devices = workspace.begin_transaction();
    move_devices
        .move_panel(
            &panels,
            DEVICES,
            PanelMoveTarget::BesideGroup {
                target_group: GroupId(10),
                new_split_group: GroupId(90),
                new_tab_group: GroupId(91),
                axis: Axis::Horizontal,
                ratio_bp: 5_000,
                side: SplitSide::First,
            },
        )
        .expect("stage devices move");
    move_devices
        .commit(&mut workspace, &panels)
        .expect("commit devices move");

    let mut arrange = workspace.begin_transaction();
    arrange
        .arrange_window(
            &panels,
            WindowId::MAIN,
            EqualArrangement::Grid2x2,
            &[GroupId(100), GroupId(101), GroupId(102)],
        )
        .expect("stage grid arrangement");
    arrange
        .commit(&mut workspace, &panels)
        .expect("commit grid arrangement");

    let solved = solution(&workspace, &panels);
    assert_rect(
        solved.panel_rect(DEVICES).expect("devices").rect,
        0.0,
        0.0,
        960.0,
        540.0,
    );
    assert_rect(
        solved.panel_rect(ARRANGE).expect("arrange").rect,
        960.0,
        0.0,
        960.0,
        540.0,
    );
    assert_rect(
        solved.panel_rect(NOTES).expect("notes").rect,
        0.0,
        540.0,
        960.0,
        540.0,
    );
    assert_rect(
        solved.panel_rect(FORGE).expect("forge").rect,
        960.0,
        540.0,
        960.0,
        540.0,
    );
}

#[test]
fn ws03_collapsing_ancestor_clears_dependent_maximize() {
    let (mut workspace, panels) = fixture();
    let mut maximize = workspace.begin_transaction();
    maximize
        .maximize_group(&panels, WindowId::MAIN, GroupId(12))
        .expect("stage maximize");
    maximize
        .commit(&mut workspace, &panels)
        .expect("commit maximize");

    let mut collapse = workspace.begin_transaction();
    collapse
        .collapse_group(&panels, GroupId(11))
        .expect("stage ancestor collapse");
    assert_eq!(
        collapse.collapse_group(&panels, GroupId(12)),
        Err(TransactionError::GroupCollapsed { group: GroupId(12) })
    );
    collapse
        .commit(&mut workspace, &panels)
        .expect("commit ancestor collapse");

    assert!(workspace.collapsed_groups().contains(&GroupId(11)));
    assert!(workspace.maximized_groups().is_empty());
    assert!(solution(&workspace, &panels).panel_rect(NOTES).is_none());
}

#[test]
fn ws03_invalid_lifecycle_operations_are_atomic() {
    let (workspace, panels) = fixture();
    let initial = workspace.clone();
    let mut transaction = workspace.begin_transaction();

    transaction
        .close_panel(&panels, DEVICES)
        .expect("stage initial close");
    assert_eq!(
        transaction.close_panel(&panels, DEVICES),
        Err(TransactionError::PanelAlreadyClosed { panel: DEVICES })
    );
    assert_ne!(transaction.staged_workspace(), &initial);

    let before_error = transaction.staged_workspace().clone();
    assert_eq!(
        transaction.restore_window(&panels, WindowId::MAIN),
        Err(TransactionError::WindowNotMaximized {
            window: WindowId::MAIN
        })
    );
    assert_eq!(transaction.staged_workspace(), &before_error);

    assert_eq!(
        transaction.collapse_group(&panels, GroupId(99)),
        Err(TransactionError::UnknownGroup { group: GroupId(99) })
    );
    assert_eq!(transaction.staged_workspace(), &before_error);

    assert_eq!(
        transaction.arrange_window(
            &panels,
            WindowId::MAIN,
            EqualArrangement::Horizontal,
            &[GroupId(200)],
        ),
        Err(TransactionError::ArrangementGroupCount {
            needed: 2,
            provided: 1,
        })
    );
    assert_eq!(transaction.staged_workspace(), &before_error);
    assert_eq!(workspace, initial, "committed workspace remains untouched");
}
