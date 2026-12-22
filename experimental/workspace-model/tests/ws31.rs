use rizz_workspace_model::{
    Axis, CommandPlanError, FocusRestoration, GroupId, LayoutNode, PanelCatalog, PanelId,
    PanelMoveTarget, PanelSpec, Rect, Size, SolveOutcome, SplitGroup, TabGroup, WindowId,
    Workspace, WorkspaceCommand, plan_focus_restoration_after_topology_change,
};

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("size")
}

fn spec(id: u64) -> PanelSpec {
    PanelSpec {
        id: PanelId(id),
        kind: format!("panel-{id}"),
        min_size: size(10.0, 10.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![spec(1), spec(2), spec(3)]).expect("catalog")
}

fn tab(id: u64, panel: u64) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: vec![PanelId(panel)],
        active: PanelId(panel),
    })
}

fn split(id: u64, ratio_bp: u16, first: LayoutNode, second: LayoutNode) -> LayoutNode {
    LayoutNode::Split(SplitGroup {
        id: GroupId(id),
        axis: Axis::Horizontal,
        ratio_bp,
        first: Box::new(first),
        second: Box::new(second),
    })
}

fn three_fixture() -> Workspace {
    Workspace::new(
        split(
            9,
            3_333,
            tab(10, 1),
            split(11, 5_000, tab(12, 2), tab(13, 3)),
        ),
        Vec::new(),
    )
}

fn two_fixture() -> Workspace {
    Workspace::new(split(9, 5_000, tab(10, 1), tab(12, 2)), Vec::new())
}

fn solved(workspace: &Workspace, panels: &PanelCatalog) -> rizz_workspace_model::LayoutSolution {
    let outcome = workspace
        .solve(
            panels,
            Rect::new(0.0, 0.0, 1_200.0, 600.0).expect("main rect"),
        )
        .expect("validate");
    let SolveOutcome::Solved(solution) = outcome else {
        panic!("fixture should solve: {outcome:?}")
    };
    solution
}

fn restore(
    before: &rizz_workspace_model::LayoutSolution,
    after: &rizz_workspace_model::LayoutSolution,
    panel: u64,
) -> Result<FocusRestoration, CommandPlanError> {
    plan_focus_restoration_after_topology_change(before, after, PanelId(panel), &[WindowId::MAIN])
}

#[test]
fn ws31_visible_focus_outside_collapsed_group_is_preserved() {
    let panels = catalog();
    let mut workspace = three_fixture();
    let before = solved(&workspace, &panels);
    let mut transaction = workspace.begin_transaction();
    transaction
        .collapse_group(&panels, GroupId(12))
        .expect("collapse");
    transaction.commit(&mut workspace, &panels).expect("commit");
    let after = solved(&workspace, &panels);

    assert_eq!(
        restore(&before, &after, 1),
        Ok(FocusRestoration::Preserved { panel: PanelId(1) })
    );
}

#[test]
fn ws31_focus_inside_collapsed_group_falls_back_to_only_visible_owner() {
    let panels = catalog();
    let mut workspace = two_fixture();
    let before = solved(&workspace, &panels);
    let mut transaction = workspace.begin_transaction();
    transaction
        .collapse_group(&panels, GroupId(12))
        .expect("collapse");
    transaction.commit(&mut workspace, &panels).expect("commit");
    let after = solved(&workspace, &panels);

    let FocusRestoration::Restored {
        panel,
        group,
        window,
        plan,
    } = restore(&before, &after, 2).expect("restore")
    else {
        panic!("collapsed focus should restore")
    };
    assert_eq!(panel, PanelId(1));
    assert_eq!(group, GroupId(10));
    assert_eq!(window, WindowId::MAIN);
    assert_eq!(
        plan.commands(),
        &[WorkspaceCommand::ActivateTab { panel: PanelId(1) }]
    );
}

#[test]
fn ws31_closed_focus_uses_nearest_visible_owner_with_deterministic_tie() {
    let panels = catalog();
    let mut workspace = three_fixture();
    let before = solved(&workspace, &panels);
    let mut transaction = workspace.begin_transaction();
    transaction
        .close_panel(&panels, PanelId(2))
        .expect("close focus");
    transaction.commit(&mut workspace, &panels).expect("commit");
    let after = solved(&workspace, &panels);

    let FocusRestoration::Restored { panel, group, .. } =
        restore(&before, &after, 2).expect("restore")
    else {
        panic!("closed focus should restore")
    };
    assert_eq!(panel, PanelId(3));
    assert_eq!(group, GroupId(13));
}

#[test]
fn ws31_moved_inactive_focus_falls_back_to_nearest_visible_owner() {
    let panels = catalog();
    let mut workspace = three_fixture();
    let before = solved(&workspace, &panels);
    let mut transaction = workspace.begin_transaction();
    transaction
        .move_panel(
            &panels,
            PanelId(2),
            PanelMoveTarget::Tabs {
                group: GroupId(10),
                index: 1,
                activate: false,
            },
        )
        .expect("move focus without activation");
    transaction.commit(&mut workspace, &panels).expect("commit");
    let after = solved(&workspace, &panels);

    let FocusRestoration::Restored { panel, group, .. } =
        restore(&before, &after, 2).expect("restore")
    else {
        panic!("inactive moved focus should restore")
    };
    assert_eq!(panel, PanelId(3));
    assert_eq!(group, GroupId(13));
}

#[test]
fn ws31_collapsed_root_has_no_visible_owner() {
    let panels = catalog();
    let mut workspace = two_fixture();
    let before = solved(&workspace, &panels);
    let mut transaction = workspace.begin_transaction();
    transaction
        .collapse_group(&panels, GroupId(9))
        .expect("collapse root");
    transaction.commit(&mut workspace, &panels).expect("commit");
    let outcome = workspace
        .solve(
            &panels,
            Rect::new(0.0, 0.0, 1_200.0, 600.0).expect("main rect"),
        )
        .expect("validate");
    let SolveOutcome::Solved(after) = outcome else {
        panic!("collapsed root should still solve empty")
    };
    assert!(after.panels.is_empty());
    assert_eq!(
        restore(&before, &after, 2),
        Ok(FocusRestoration::NoVisibleOwner)
    );
}

#[test]
fn ws31_prior_focus_must_exist_and_be_active() {
    let panels = catalog();
    let workspace = two_fixture();
    let mut before = solved(&workspace, &panels);
    let after = before.clone();
    assert_eq!(
        restore(&before, &after, 99),
        Err(CommandPlanError::UnknownPanel { panel: PanelId(99) })
    );
    for entry in &mut before.panels {
        if entry.panel == PanelId(2) {
            entry.active = false;
        }
    }
    assert_eq!(
        restore(&before, &after, 2),
        Err(CommandPlanError::InvalidCommand {
            reason: "focus source is not the active tab"
        })
    );
}
