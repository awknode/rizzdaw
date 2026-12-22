use rizz_workspace_model::{
    Axis, CommandPlanError, DropCommandIds, DropEdge, DropTarget, DropZoneKind, DropZonePolicy,
    FloatingRoot, GroupId, LayoutNode, PanelCatalog, PanelId, PanelSpec, Rect, Size, SolveOutcome,
    SplitGroup, SplitSide, SplitStepDirection, TabGroup, TabKeyboardDirection, WindowId, Workspace,
    WorkspaceCommand, WorkspaceCommandPlan, directional_drop_target, drop_zones,
    hit_test_drop_zone, plan_group_move_to_drop, plan_keyboard_group_move,
    plan_keyboard_panel_move, plan_keyboard_split_step, plan_keyboard_tab_cycle,
    plan_keyboard_tab_reorder, plan_panel_move_to_drop, preview_command_plan,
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

fn main_rect() -> Rect {
    rect(0.0, 0.0, 1920.0, 1080.0)
}

fn solution(workspace: &Workspace, panels: &PanelCatalog) -> rizz_workspace_model::LayoutSolution {
    match workspace
        .solve(panels, main_rect())
        .expect("workspace validates")
    {
        SolveOutcome::Solved(solution) => solution,
        SolveOutcome::InsufficientSpace(failure) => {
            panic!("unexpected compact failure: {failure:?}")
        }
    }
}

fn find_group(node: &LayoutNode, group: GroupId) -> Option<&LayoutNode> {
    if node.group_id() == group {
        return Some(node);
    }
    match node {
        LayoutNode::Tabs(_) => None,
        LayoutNode::Split(split) => {
            find_group(&split.first, group).or_else(|| find_group(&split.second, group))
        }
    }
}

fn workspace_group(workspace: &Workspace, group: GroupId) -> Option<&LayoutNode> {
    find_group(workspace.main(), group).or_else(|| {
        workspace
            .floats()
            .iter()
            .find_map(|floating| find_group(&floating.root, group))
    })
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-8,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn ws06_drop_zones_cover_center_and_edges_with_bounded_inner_rects() {
    let (workspace, panels) = fixture();
    let solution = solution(&workspace, &panels);
    let zones = drop_zones(&solution, DropZonePolicy::default());
    assert_eq!(zones.len(), 25, "five tab groups times five zones");

    for zone in &zones {
        assert!(zone.zone_rect.width() >= 0.0);
        assert!(zone.zone_rect.height() >= 0.0);
        assert!(zone.zone_rect.x() + 1e-9 >= zone.target_rect.x());
        assert!(zone.zone_rect.y() + 1e-9 >= zone.target_rect.y());
        assert!(
            zone.zone_rect.x() + zone.zone_rect.width()
                <= zone.target_rect.x() + zone.target_rect.width() + 1e-9
        );
        assert!(
            zone.zone_rect.y() + zone.zone_rect.height()
                <= zone.target_rect.y() + zone.target_rect.height() + 1e-9
        );
    }

    let notes = solution.panel_rect(NOTES).expect("notes rect").rect;
    assert_close(notes.x(), 0.0);
    assert_close(notes.y(), 378.0);
    assert_close(notes.width(), 960.0);
    assert_close(notes.height(), 702.0);

    let center =
        hit_test_drop_zone(&solution, 480.0, 800.0, DropZonePolicy::default()).expect("center hit");
    assert_eq!(center.target.group, GroupId(12));
    assert_eq!(center.target.kind, DropZoneKind::Center);
    assert_close(center.zone_rect.x(), 240.0);
    assert_close(center.zone_rect.width(), 480.0);

    let left =
        hit_test_drop_zone(&solution, 10.0, 700.0, DropZonePolicy::default()).expect("left hit");
    assert_eq!(left.target.group, GroupId(12));
    assert_eq!(left.target.kind, DropZoneKind::Edge(DropEdge::Left));
    assert_close(left.zone_rect.width(), 240.0);

    let front_center = hit_test_drop_zone(&solution, 650.0, 400.0, DropZonePolicy::default())
        .expect("front float center hit");
    assert_eq!(front_center.target.window, WindowId(1));
    assert_eq!(front_center.target.group, GroupId(22));
    assert_eq!(front_center.target.kind, DropZoneKind::Center);
    assert!(hit_test_drop_zone(&solution, f64::NAN, 0.0, DropZonePolicy::default()).is_none());
}

#[test]
fn ws06_center_drop_plan_appends_with_post_removal_index_and_exact_preview() {
    let (mut workspace, panels) = fixture();
    let before = workspace.clone();
    let target = DropTarget {
        window: WindowId::MAIN,
        group: GroupId(12),
        kind: DropZoneKind::Center,
    };
    let plan = plan_panel_move_to_drop(
        &workspace,
        DEVICES,
        target,
        DropCommandIds {
            new_split_group: GroupId(100),
            new_tab_group: GroupId(101),
        },
        true,
    )
    .expect("plan center drop");

    let WorkspaceCommand::MovePanel { target, .. } = &plan.commands()[0] else {
        panic!("expected panel move")
    };
    assert_eq!(
        *target,
        rizz_workspace_model::PanelMoveTarget::Tabs {
            group: GroupId(12),
            index: 2,
            activate: true,
        }
    );

    let preview = preview_command_plan(&workspace, &panels, main_rect(), &plan)
        .expect("preview command plan");
    assert_eq!(workspace, before, "preview does not mutate");
    let SolveOutcome::Solved(preview_solution) = preview.outcome else {
        panic!("preview unexpectedly compact")
    };
    let devices = preview_solution
        .panel_rect(DEVICES)
        .expect("preview devices");
    let notes = preview_solution.panel_rect(NOTES).expect("preview notes");
    assert_eq!(devices.group, GroupId(12));
    assert_eq!(devices.rect, notes.rect);
    assert!(devices.active);

    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, &panels).expect("execute");
    transaction.commit(&mut workspace, &panels).expect("commit");
    let LayoutNode::Tabs(group) = workspace_group(&workspace, GroupId(12)).expect("group 12")
    else {
        panic!("group 12 must remain tabs")
    };
    assert_eq!(group.members, vec![NOTES, AUTOMATION, DEVICES]);
    assert_eq!(group.active, DEVICES);
}

#[test]
fn ws06_hit_test_keyboard_and_menu_targets_produce_identical_plans() {
    let (workspace, panels) = fixture();
    let solution = solution(&workspace, &panels);
    let hit = hit_test_drop_zone(&solution, 480.0, 800.0, DropZonePolicy::default())
        .expect("hit target")
        .target();
    let manual_keyboard_target = DropTarget {
        window: WindowId::MAIN,
        group: GroupId(12),
        kind: DropZoneKind::Center,
    };
    assert_eq!(hit, manual_keyboard_target);

    let ids = DropCommandIds {
        new_split_group: GroupId(100),
        new_tab_group: GroupId(101),
    };
    let pointer_plan =
        plan_panel_move_to_drop(&workspace, DEVICES, hit, ids, true).expect("pointer/menu plan");
    let keyboard_plan =
        plan_panel_move_to_drop(&workspace, DEVICES, manual_keyboard_target, ids, true)
            .expect("keyboard plan");
    assert_eq!(pointer_plan, keyboard_plan);
}

#[test]
fn ws06_directional_keyboard_move_matches_equivalent_edge_drop_plan() {
    let (workspace, panels) = fixture();
    let solution = solution(&workspace, &panels);
    let ids = DropCommandIds {
        new_split_group: GroupId(110),
        new_tab_group: GroupId(111),
    };

    let directional =
        directional_drop_target(&solution, WindowId::MAIN, GroupId(10), DropEdge::Bottom)
            .expect("downward neighbor");
    assert_eq!(directional.window, WindowId(1));
    assert_eq!(directional.group, GroupId(22));
    assert_eq!(directional.kind, DropZoneKind::Edge(DropEdge::Bottom));

    let keyboard =
        plan_keyboard_panel_move(&workspace, &solution, ARRANGE, DropEdge::Bottom, ids, true)
            .expect("keyboard directional plan");
    let equivalent_drop = plan_panel_move_to_drop(
        &workspace,
        ARRANGE,
        DropTarget {
            window: WindowId(1),
            group: GroupId(22),
            kind: DropZoneKind::Edge(DropEdge::Bottom),
        },
        ids,
        true,
    )
    .expect("equivalent drop plan");
    assert_eq!(keyboard, equivalent_drop);

    let group_keyboard = plan_keyboard_group_move(
        &workspace,
        &solution,
        GroupId(13),
        DropEdge::Left,
        GroupId(120),
    )
    .expect("group keyboard plan");
    let group_drop = plan_group_move_to_drop(
        &workspace,
        GroupId(13),
        DropTarget {
            window: WindowId::MAIN,
            group: GroupId(12),
            kind: DropZoneKind::Edge(DropEdge::Left),
        },
        GroupId(120),
    )
    .expect("group edge drop plan");
    assert_eq!(group_keyboard, group_drop);

    let split_group_keyboard = plan_keyboard_group_move(
        &workspace,
        &solution,
        GroupId(11),
        DropEdge::Top,
        GroupId(121),
    )
    .expect("split group keyboard plan");
    let WorkspaceCommand::MoveGroup {
        target:
            rizz_workspace_model::GroupMoveTarget::BesideGroup {
                target_group,
                axis,
                side,
                ..
            },
        ..
    } = &split_group_keyboard.commands()[0]
    else {
        panic!("expected whole-group split move")
    };
    assert_eq!(*target_group, GroupId(10));
    assert_eq!(*axis, Axis::Vertical);
    assert_eq!(*side, SplitSide::First);
}

#[test]
fn ws06_keyboard_command_batch_executes_same_transaction_operations() {
    let (mut workspace, panels) = fixture();
    let plan = WorkspaceCommandPlan::new(vec![
        WorkspaceCommand::ActivateTab { panel: AUTOMATION },
        WorkspaceCommand::SetSplitRatio {
            group: GroupId(11),
            ratio_bp: 6_250,
        },
        WorkspaceCommand::MaximizeGroup {
            window: WindowId::MAIN,
            group: GroupId(12),
        },
    ])
    .expect("bounded command batch");

    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, &panels)
        .expect("execute batch");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit batch");
    assert_eq!(workspace.revision(), 1);

    let LayoutNode::Tabs(group) = workspace_group(&workspace, GroupId(12)).expect("group 12")
    else {
        panic!("group 12 must remain tabs")
    };
    assert_eq!(group.active, AUTOMATION);
    let LayoutNode::Split(split) = workspace_group(&workspace, GroupId(11)).expect("group 11")
    else {
        panic!("group 11 must remain split")
    };
    assert_eq!(split.ratio_bp, 6_250);
    assert_eq!(
        workspace.maximized_groups().get(&WindowId::MAIN),
        Some(&GroupId(12))
    );
}

#[test]
fn ws06_command_plan_bounds_and_invalid_drop_targets_are_explicit() {
    let (workspace, panels) = fixture();
    assert_eq!(
        WorkspaceCommandPlan::new(Vec::new()).unwrap_err(),
        CommandPlanError::EmptyPlan
    );
    let too_many = vec![WorkspaceCommand::ActivateTab { panel: NOTES }; 17];
    assert_eq!(
        WorkspaceCommandPlan::new(too_many).unwrap_err(),
        CommandPlanError::TooManySteps { count: 17 }
    );

    let center = DropTarget {
        window: WindowId::MAIN,
        group: GroupId(12),
        kind: DropZoneKind::Center,
    };
    assert_eq!(
        plan_group_move_to_drop(&workspace, GroupId(13), center, GroupId(200)).unwrap_err(),
        CommandPlanError::InvalidDropTarget {
            reason: "whole groups require an edge split target"
        }
    );
    assert_eq!(
        plan_panel_move_to_drop(
            &workspace,
            PanelId(999),
            center,
            DropCommandIds {
                new_split_group: GroupId(200),
                new_tab_group: GroupId(201),
            },
            true,
        )
        .unwrap_err(),
        CommandPlanError::UnknownPanel {
            panel: PanelId(999)
        }
    );

    let missing = DropTarget {
        window: WindowId::MAIN,
        group: GroupId(999),
        kind: DropZoneKind::Center,
    };
    assert_eq!(
        plan_panel_move_to_drop(
            &workspace,
            NOTES,
            missing,
            DropCommandIds {
                new_split_group: GroupId(200),
                new_tab_group: GroupId(201),
            },
            true,
        )
        .unwrap_err(),
        CommandPlanError::TargetGroupNotFound {
            group: GroupId(999)
        }
    );

    let solution = solution(&workspace, &panels);
    assert!(
        directional_drop_target(&solution, WindowId(99), GroupId(10), DropEdge::Left).is_none(),
        "unknown windows have no directional target"
    );
}

#[test]
fn ws06_keyboard_tab_cycle_reorder_and_split_step_use_same_commands() {
    let (mut workspace, panels) = fixture();

    let cycle = plan_keyboard_tab_cycle(&workspace, GroupId(12), TabKeyboardDirection::Next)
        .expect("cycle plan");
    assert_eq!(
        cycle.commands(),
        &[WorkspaceCommand::ActivateTab { panel: AUTOMATION }]
    );
    let mut transaction = workspace.begin_transaction();
    cycle
        .execute(&mut transaction, &panels)
        .expect("execute cycle");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit cycle");

    let wrap = plan_keyboard_tab_cycle(&workspace, GroupId(12), TabKeyboardDirection::Next)
        .expect("wrap cycle plan");
    assert_eq!(
        wrap.commands(),
        &[WorkspaceCommand::ActivateTab { panel: NOTES }]
    );

    let reorder = plan_keyboard_tab_reorder(&workspace, NOTES, TabKeyboardDirection::Next, true)
        .expect("reorder plan");
    assert_eq!(
        reorder.commands(),
        &[WorkspaceCommand::MovePanel {
            panel: NOTES,
            target: rizz_workspace_model::PanelMoveTarget::Tabs {
                group: GroupId(12),
                index: 1,
                activate: true,
            },
        }]
    );
    let mut transaction = workspace.begin_transaction();
    reorder
        .execute(&mut transaction, &panels)
        .expect("execute reorder");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit reorder");
    let LayoutNode::Tabs(group) = workspace_group(&workspace, GroupId(12)).expect("group 12")
    else {
        panic!("group 12 must remain tabs")
    };
    assert_eq!(group.members, vec![AUTOMATION, NOTES]);
    assert_eq!(group.active, NOTES);

    let step = plan_keyboard_split_step(&workspace, GroupId(11), SplitStepDirection::Increase, 125)
        .expect("split step");
    assert_eq!(
        step.commands(),
        &[WorkspaceCommand::SetSplitRatio {
            group: GroupId(11),
            ratio_bp: 5_125,
        }]
    );
    let clamped =
        plan_keyboard_split_step(&workspace, GroupId(11), SplitStepDirection::Decrease, 6_000)
            .expect("clamped split step");
    assert_eq!(
        clamped.commands(),
        &[WorkspaceCommand::SetSplitRatio {
            group: GroupId(11),
            ratio_bp: 1,
        }]
    );

    assert!(matches!(
        plan_keyboard_tab_reorder(&workspace, AUTOMATION, TabKeyboardDirection::Previous, true)
            .unwrap_err(),
        CommandPlanError::InvalidCommand { .. }
    ));
    assert_eq!(
        plan_keyboard_split_step(&workspace, GroupId(12), SplitStepDirection::Increase, 1)
            .unwrap_err(),
        CommandPlanError::TargetNotSplitGroup { group: GroupId(12) }
    );
}

#[test]
fn ws06_reset_command_restores_snapshot_inside_revision_checked_transaction() {
    let (mut workspace, panels) = fixture();
    let snapshot = workspace.clone();

    let mut transaction = workspace.begin_transaction();
    transaction
        .activate_tab(&panels, AUTOMATION)
        .expect("stage activation");
    transaction
        .maximize_group(&panels, WindowId::MAIN, GroupId(12))
        .expect("stage maximize");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit alteration");
    assert_ne!(workspace.main(), snapshot.main());
    assert_eq!(workspace.revision(), 1);

    let reset = WorkspaceCommandPlan::single(WorkspaceCommand::ResetToWorkspace {
        workspace: Box::new(snapshot.clone()),
    });
    let mut transaction = workspace.begin_transaction();
    reset
        .execute(&mut transaction, &panels)
        .expect("execute reset");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit reset");

    assert_eq!(workspace.main(), snapshot.main());
    assert_eq!(workspace.floats(), snapshot.floats());
    assert_eq!(workspace.closed_items(), snapshot.closed_items());
    assert!(workspace.maximized_groups().is_empty());
    assert_eq!(workspace.revision(), 2);
}

#[test]
fn ws06_command_plan_failure_rolls_back_earlier_staged_steps() {
    let (workspace, panels) = fixture();
    let plan = WorkspaceCommandPlan::new(vec![
        WorkspaceCommand::ActivateTab { panel: AUTOMATION },
        WorkspaceCommand::ClosePanel {
            panel: PanelId(999),
        },
    ])
    .expect("plan");
    let mut transaction = workspace.begin_transaction();
    let before = transaction.staged_workspace().clone();

    assert!(matches!(
        plan.execute(&mut transaction, &panels),
        Err(rizz_workspace_model::TransactionError::UnknownPanel { .. })
    ));
    assert_eq!(transaction.staged_workspace(), &before);
}

#[test]
fn ws06_invalid_reset_snapshot_rolls_back_full_plan() {
    let (workspace, panels) = fixture();
    let mut invalid_snapshot = workspace.clone();
    // Build an invalid topology externally rather than relying on private state:
    // ratio zero violates the public split contract during validation.
    let invalid_main = split(
        9,
        Axis::Vertical,
        0,
        tabs(10, &[ARRANGE], ARRANGE),
        tabs(12, &[NOTES], NOTES),
    );
    invalid_snapshot = Workspace::new(invalid_main, invalid_snapshot.floats().to_vec());

    let plan = WorkspaceCommandPlan::new(vec![
        WorkspaceCommand::ActivateTab { panel: AUTOMATION },
        WorkspaceCommand::ResetToWorkspace {
            workspace: Box::new(invalid_snapshot),
        },
    ])
    .expect("plan");
    let mut transaction = workspace.begin_transaction();
    let before = transaction.staged_workspace().clone();
    assert!(matches!(
        plan.execute(&mut transaction, &panels),
        Err(rizz_workspace_model::TransactionError::Validation(_))
    ));
    assert_eq!(transaction.staged_workspace(), &before);
}

#[test]
fn ws06_fractional_scale_drop_zones_remain_finite_and_ordered() {
    let (workspace, panels) = fixture();
    let scaled_rect = rect(0.0, 0.0, 1536.0, 864.0);
    let SolveOutcome::Solved(solution) = workspace
        .solve(&panels, scaled_rect)
        .expect("scaled workspace validates")
    else {
        panic!("scaled fixture unexpectedly compact")
    };
    let zones = drop_zones(&solution, DropZonePolicy::new(0.2).expect("policy"));
    assert_eq!(zones.len(), 25);
    for zone in zones {
        for value in [
            zone.zone_rect.x(),
            zone.zone_rect.y(),
            zone.zone_rect.width(),
            zone.zone_rect.height(),
        ] {
            assert!(value.is_finite());
        }
        assert!(zone.zone_rect.width() >= 0.0);
        assert!(zone.zone_rect.height() >= 0.0);
    }
    assert!(DropZonePolicy::new(0.0).is_none());
    assert!(DropZonePolicy::new(0.6).is_none());
    assert!(DropZonePolicy::new(f64::NAN).is_none());
}
