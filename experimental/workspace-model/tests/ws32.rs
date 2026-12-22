use rizz_workspace_model::{
    Axis, GroupId, LayoutNode, PanelCatalog, PanelId, PanelMoveTarget, PanelSpec, Rect, Size,
    SolveOutcome, SplitGroup, SplitSide, TabGroup, TransactionError, Workspace, WorkspaceCommand,
    WorkspaceCommandPlan, preview_command_plan,
};

fn main_rect() -> Rect {
    Rect::new(0.0, 0.0, 1_200.0, 600.0).expect("main rect")
}

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("size")
}

fn catalog_tier(minimum_width: f64) -> PanelCatalog {
    PanelCatalog::new(
        [1, 2, 3]
            .into_iter()
            .map(|id| PanelSpec {
                id: PanelId(id),
                kind: format!("panel-{id}"),
                min_size: size(minimum_width, 10.0),
            })
            .collect::<Vec<_>>(),
    )
    .expect("catalog")
}

fn tab(id: u64, members: &[u64], active: u64) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: members.iter().copied().map(PanelId).collect(),
        active: PanelId(active),
    })
}

fn fixture() -> Workspace {
    Workspace::new(
        LayoutNode::Split(SplitGroup {
            id: GroupId(100),
            axis: Axis::Horizontal,
            ratio_bp: 5_000,
            first: Box::new(tab(1, &[1], 1)),
            second: Box::new(tab(2, &[2, 3], 2)),
        }),
        Vec::new(),
    )
}

fn move_plan() -> WorkspaceCommandPlan {
    WorkspaceCommandPlan::single(WorkspaceCommand::MovePanel {
        panel: PanelId(3),
        target: PanelMoveTarget::BesideGroup {
            target_group: GroupId(2),
            new_split_group: GroupId(900),
            new_tab_group: GroupId(901),
            axis: Axis::Horizontal,
            ratio_bp: 5_000,
            side: SplitSide::Second,
        },
    })
}

fn ratio_plan() -> WorkspaceCommandPlan {
    WorkspaceCommandPlan::single(WorkspaceCommand::SetSplitRatio {
        group: GroupId(100),
        ratio_bp: 9_000,
    })
}

fn committed_outcome(
    workspace: &Workspace,
    panels: &PanelCatalog,
    plan: &WorkspaceCommandPlan,
) -> SolveOutcome {
    let mut committed = workspace.clone();
    let mut transaction = committed.begin_transaction();
    plan.execute(&mut transaction, panels)
        .expect("execute commit");
    transaction.commit(&mut committed, panels).expect("commit");
    committed
        .solve(panels, main_rect())
        .expect("solve committed")
}

fn assert_preview_matches_commit(
    workspace: &Workspace,
    panels: &PanelCatalog,
    plan: &WorkspaceCommandPlan,
    expect_admitted: bool,
    minimum_width: f64,
) {
    let before = workspace.clone();
    let preview = preview_command_plan(workspace, panels, main_rect(), plan).expect("preview");
    assert_eq!(workspace, &before, "preview must not mutate base workspace");
    let committed = committed_outcome(workspace, panels, plan);
    assert_eq!(
        preview.outcome, committed,
        "preview/admission outcome mismatch"
    );
    assert_eq!(
        matches!(committed, SolveOutcome::Solved(_)),
        expect_admitted
    );
    if let SolveOutcome::Solved(solution) = committed {
        for panel in solution.panels.iter().filter(|entry| entry.active) {
            assert!(
                panel.rect.width() + 1e-9 >= minimum_width,
                "panel {:?} width {} below tier {minimum_width}",
                panel.panel,
                panel.rect.width()
            );
        }
    }
}

#[test]
fn ws32_panel_move_preview_equals_commit_admission_across_minimum_tiers() {
    let workspace = fixture();
    for (minimum, admitted) in [(100.0, true), (400.0, true), (401.0, false)] {
        let panels = catalog_tier(minimum);
        assert_preview_matches_commit(&workspace, &panels, &move_plan(), admitted, minimum);
    }
}

#[test]
fn ws32_ratio_preview_equals_commit_admission_across_minimum_tiers() {
    let workspace = fixture();
    for (minimum, admitted) in [(100.0, true), (600.0, true), (601.0, false)] {
        let panels = catalog_tier(minimum);
        assert_preview_matches_commit(&workspace, &panels, &ratio_plan(), admitted, minimum);
    }
}

#[test]
fn ws32_rejected_plan_has_same_preview_and_commit_error_without_mutation() {
    let workspace = fixture();
    let panels = catalog_tier(100.0);
    let plan = WorkspaceCommandPlan::single(WorkspaceCommand::MovePanel {
        panel: PanelId(3),
        target: PanelMoveTarget::Tabs {
            group: GroupId(99),
            index: 0,
            activate: true,
        },
    });

    assert_eq!(
        preview_command_plan(&workspace, &panels, main_rect(), &plan),
        Err(TransactionError::TargetGroupNotFound { group: GroupId(99) })
    );
    let mut transaction = workspace.begin_transaction();
    assert_eq!(
        plan.execute(&mut transaction, &panels),
        Err(TransactionError::TargetGroupNotFound { group: GroupId(99) })
    );
    assert_eq!(transaction.staged_workspace(), &workspace);
}
