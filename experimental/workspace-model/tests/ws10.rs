use rizz_workspace_model::{
    Axis, DropCommandIds, DropEdge, DropTarget, DropZoneKind, DropZonePolicy, FloatingRoot,
    GroupId, LayoutNode, PanelCatalog, PanelId, PanelSpec, Rect, Size, SolveOutcome, SplitGroup,
    TabGroup, WindowId, Workspace, hit_test_drop_zone, plan_group_move_to_drop,
    plan_keyboard_group_move, plan_keyboard_panel_move, plan_panel_move_to_drop,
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

fn spec(id: PanelId, kind: &str) -> PanelSpec {
    PanelSpec {
        id,
        kind: kind.to_owned(),
        min_size: size(100.0, 100.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![
        spec(ARRANGE, "arrange"),
        spec(NOTES, "notes"),
        spec(AUTOMATION, "automation"),
        spec(FORGE, "forge"),
        spec(MIXER, "mixer"),
        spec(DEVICES, "devices"),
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
        rect: rect(64.0, 72.0, 900.0, 700.0),
        root: floating_split,
    };
    (Workspace::new(main, vec![floating]), catalog())
}

fn solution(workspace: &Workspace, panels: &PanelCatalog) -> rizz_workspace_model::LayoutSolution {
    match workspace
        .solve(panels, rect(0.0, 0.0, 1_920.0, 1_080.0))
        .expect("workspace validates")
    {
        SolveOutcome::Solved(solution) => solution,
        SolveOutcome::InsufficientSpace(failure) => {
            panic!("unexpected compact failure: {failure:?}")
        }
    }
}

fn click_point(rect: Rect, edge: DropEdge) -> (f64, f64) {
    match edge {
        DropEdge::Left => (
            rect.x() + rect.width() * 0.125,
            rect.y() + rect.height() * 0.5,
        ),
        DropEdge::Right => (
            rect.x() + rect.width() * 0.875,
            rect.y() + rect.height() * 0.5,
        ),
        DropEdge::Top => (
            rect.x() + rect.width() * 0.5,
            rect.y() + rect.height() * 0.125,
        ),
        DropEdge::Bottom => (
            rect.x() + rect.width() * 0.5,
            rect.y() + rect.height() * 0.875,
        ),
    }
}

fn click_target(
    solution: &rizz_workspace_model::LayoutSolution,
    panel: PanelId,
    edge: DropEdge,
) -> DropTarget {
    let rect = solution.panel_rect(panel).expect("target panel rect").rect;
    let (x, y) = click_point(rect, edge);
    hit_test_drop_zone(solution, x, y, DropZonePolicy::default())
        .unwrap_or_else(|| panic!("no drop zone at ({x}, {y})"))
        .target
}

#[derive(Clone, Copy)]
struct EquivalenceContext<'a> {
    workspace: &'a Workspace,
    solution: &'a rizz_workspace_model::LayoutSolution,
    panels: &'a PanelCatalog,
}

fn assert_panel_equivalence(
    context: EquivalenceContext<'_>,
    moving_panel: PanelId,
    direction: DropEdge,
    target_panel: PanelId,
    expected: DropTarget,
    ids: DropCommandIds,
) {
    let keyboard = plan_keyboard_panel_move(
        context.workspace,
        context.solution,
        moving_panel,
        direction,
        ids,
        true,
    )
    .expect("keyboard panel plan");
    let clicked = click_target(context.solution, target_panel, direction);
    assert_eq!(clicked, expected);
    let click = plan_panel_move_to_drop(context.workspace, moving_panel, clicked, ids, true)
        .expect("click panel plan");
    assert_eq!(keyboard, click);

    let mut transaction = context.workspace.begin_transaction();
    keyboard
        .execute(&mut transaction, context.panels)
        .expect("equivalent plan executes");
}

fn assert_group_equivalence(
    context: EquivalenceContext<'_>,
    moving_group: GroupId,
    direction: DropEdge,
    target_panel: PanelId,
    expected: DropTarget,
    new_split_group: GroupId,
) {
    let keyboard = plan_keyboard_group_move(
        context.workspace,
        context.solution,
        moving_group,
        direction,
        new_split_group,
    )
    .expect("keyboard group plan");
    let clicked = click_target(context.solution, target_panel, direction);
    assert_eq!(clicked, expected);
    let click = plan_group_move_to_drop(context.workspace, moving_group, clicked, new_split_group)
        .expect("click group plan");
    assert_eq!(keyboard, click);

    let mut transaction = context.workspace.begin_transaction();
    keyboard
        .execute(&mut transaction, context.panels)
        .expect("equivalent group plan executes");
}

#[test]
fn ws10_panel_keyboard_and_click_plans_match_across_float_edges() {
    let (workspace, panels) = fixture();
    let solution = solution(&workspace, &panels);
    let context = EquivalenceContext {
        workspace: &workspace,
        solution: &solution,
        panels: &panels,
    };
    let ids = DropCommandIds {
        new_split_group: GroupId(300),
        new_tab_group: GroupId(301),
    };

    assert_panel_equivalence(
        context,
        AUTOMATION,
        DropEdge::Right,
        DEVICES,
        DropTarget {
            window: WindowId(1),
            group: GroupId(22),
            kind: DropZoneKind::Edge(DropEdge::Right),
        },
        ids,
    );
    assert_panel_equivalence(
        context,
        AUTOMATION,
        DropEdge::Top,
        MIXER,
        DropTarget {
            window: WindowId(1),
            group: GroupId(21),
            kind: DropZoneKind::Edge(DropEdge::Top),
        },
        ids,
    );
    assert_panel_equivalence(
        context,
        MIXER,
        DropEdge::Right,
        DEVICES,
        DropTarget {
            window: WindowId(1),
            group: GroupId(22),
            kind: DropZoneKind::Edge(DropEdge::Right),
        },
        ids,
    );
    assert_panel_equivalence(
        context,
        MIXER,
        DropEdge::Bottom,
        NOTES,
        DropTarget {
            window: WindowId::MAIN,
            group: GroupId(12),
            kind: DropZoneKind::Edge(DropEdge::Bottom),
        },
        ids,
    );
    assert_panel_equivalence(
        context,
        DEVICES,
        DropEdge::Left,
        MIXER,
        DropTarget {
            window: WindowId(1),
            group: GroupId(21),
            kind: DropZoneKind::Edge(DropEdge::Left),
        },
        ids,
    );
    assert_panel_equivalence(
        context,
        DEVICES,
        DropEdge::Right,
        ARRANGE,
        DropTarget {
            window: WindowId::MAIN,
            group: GroupId(10),
            kind: DropZoneKind::Edge(DropEdge::Right),
        },
        ids,
    );
}

#[test]
fn ws10_group_keyboard_and_click_plans_match_across_float_edges() {
    let (workspace, panels) = fixture();
    let solution = solution(&workspace, &panels);
    let context = EquivalenceContext {
        workspace: &workspace,
        solution: &solution,
        panels: &panels,
    };

    assert_group_equivalence(
        context,
        GroupId(21),
        DropEdge::Right,
        DEVICES,
        DropTarget {
            window: WindowId(1),
            group: GroupId(22),
            kind: DropZoneKind::Edge(DropEdge::Right),
        },
        GroupId(310),
    );
    assert_group_equivalence(
        context,
        GroupId(22),
        DropEdge::Bottom,
        NOTES,
        DropTarget {
            window: WindowId::MAIN,
            group: GroupId(12),
            kind: DropZoneKind::Edge(DropEdge::Bottom),
        },
        GroupId(311),
    );
    assert_group_equivalence(
        context,
        GroupId(12),
        DropEdge::Right,
        DEVICES,
        DropTarget {
            window: WindowId(1),
            group: GroupId(22),
            kind: DropZoneKind::Edge(DropEdge::Right),
        },
        GroupId(312),
    );
}

#[test]
fn ws10_front_float_intercepts_covered_rear_main_edge_click() {
    let (workspace, panels) = fixture();
    let solution = solution(&workspace, &panels);

    let covered = hit_test_drop_zone(&solution, 800.0, 350.0, DropZonePolicy::default())
        .expect("covered point hits front float")
        .target;
    assert_eq!(
        covered,
        DropTarget {
            window: WindowId(1),
            group: GroupId(22),
            kind: DropZoneKind::Center,
        }
    );

    let arrange = solution.panel_rect(ARRANGE).expect("arrange rect").rect;
    assert!(arrange.x() <= 800.0 && 800.0 <= arrange.x() + arrange.width());
    assert!(arrange.y() <= 350.0 && 350.0 <= arrange.y() + arrange.height());
}
