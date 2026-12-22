use rizz_workspace_model::{
    Axis, GroupId, LayoutNode, PanelCatalog, PanelId, PanelMoveTarget, PanelSpec,
    ReopenDestinationUsed, ReopenPanelWithFallbackRequest, Size, SplitGroup, TabGroup,
    TransactionError, Workspace, WorkspaceCommand, WorkspaceCommandPlan,
};

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("valid size")
}

fn spec(id: u64) -> PanelSpec {
    PanelSpec {
        id: PanelId(id),
        kind: format!("panel-{id}"),
        min_size: size(10.0, 10.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![spec(1), spec(2)]).expect("catalog")
}

fn tab(id: u64, panel: u64) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: vec![PanelId(panel)],
        active: PanelId(panel),
    })
}

fn fixture() -> Workspace {
    Workspace::new(
        LayoutNode::Split(SplitGroup {
            id: GroupId(100),
            axis: Axis::Horizontal,
            ratio_bp: 5_000,
            first: Box::new(tab(1, 1)),
            second: Box::new(tab(2, 2)),
        }),
        Vec::new(),
    )
}

fn closed_fixture() -> (Workspace, PanelCatalog) {
    let panels = catalog();
    let mut workspace = fixture();
    let mut transaction = workspace.begin_transaction();
    transaction
        .close_panel(&panels, PanelId(2))
        .expect("close panel");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit close");
    (workspace, panels)
}

fn target(group: u64, index: usize, activate: bool) -> PanelMoveTarget {
    PanelMoveTarget::Tabs {
        group: GroupId(group),
        index,
        activate,
    }
}

fn request(preferred_group: u64, fallback_group: u64) -> ReopenPanelWithFallbackRequest {
    ReopenPanelWithFallbackRequest {
        panel: PanelId(2),
        preferred: target(preferred_group, 1, true),
        fallback: target(fallback_group, 1, true),
    }
}

fn main_tab(workspace: &Workspace) -> &TabGroup {
    let LayoutNode::Tabs(group) = workspace.main() else {
        panic!("main should be target tab")
    };
    group
}

#[test]
fn ws23_invalid_prior_destination_uses_host_fallback_and_reports_it() {
    let (mut workspace, panels) = closed_fixture();
    let mut transaction = workspace.begin_transaction();
    let report = transaction
        .reopen_panel_with_fallback(&panels, request(99, 1))
        .expect("fallback reopen");
    assert_eq!(report.used, ReopenDestinationUsed::Fallback);
    transaction.commit(&mut workspace, &panels).expect("commit");

    assert!(workspace.closed_items().is_empty());
    assert_eq!(main_tab(&workspace).members, vec![PanelId(1), PanelId(2)]);
    assert_eq!(main_tab(&workspace).active, PanelId(2));
}

#[test]
fn ws23_valid_prior_destination_wins_and_invalid_fallback_is_irrelevant() {
    let (mut workspace, panels) = closed_fixture();
    let mut request = request(1, 99);
    request.preferred = target(1, 0, false);
    let mut transaction = workspace.begin_transaction();
    let report = transaction
        .reopen_panel_with_fallback(&panels, request)
        .expect("preferred reopen");
    assert_eq!(report.used, ReopenDestinationUsed::Preferred);
    transaction.commit(&mut workspace, &panels).expect("commit");

    assert_eq!(main_tab(&workspace).members, vec![PanelId(2), PanelId(1)]);
    assert_eq!(main_tab(&workspace).active, PanelId(1));
}

#[test]
fn ws23_both_invalid_is_atomic_and_reports_both_errors() {
    let (workspace, panels) = closed_fixture();
    let before = workspace.clone();
    let mut transaction = workspace.begin_transaction();
    let error = transaction
        .reopen_panel_with_fallback(&panels, request(98, 99))
        .expect_err("both destinations invalid");
    let TransactionError::ReopenFallbackFailed {
        preferred,
        fallback,
    } = error
    else {
        panic!("expected fallback failure pair")
    };
    assert!(matches!(
        preferred.as_ref(),
        TransactionError::TargetGroupNotFound { group: GroupId(98) }
    ));
    assert!(matches!(
        fallback.as_ref(),
        TransactionError::TargetGroupNotFound { group: GroupId(99) }
    ));
    assert_eq!(transaction.staged_workspace(), &before);
    assert_eq!(transaction.staged_workspace().closed_items().len(), 1);
}

#[test]
fn ws23_unified_command_uses_same_fallback_path() {
    let (mut workspace, panels) = closed_fixture();
    let plan = WorkspaceCommandPlan::single(WorkspaceCommand::ReopenPanelWithFallback {
        request: request(99, 1),
    });
    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, &panels).expect("execute");
    transaction.commit(&mut workspace, &panels).expect("commit");
    assert_eq!(main_tab(&workspace).members, vec![PanelId(1), PanelId(2)]);
}

#[test]
fn ws23_panel_must_be_closed_before_fallback_reopen() {
    let workspace = fixture();
    let panels = catalog();
    let before = workspace.clone();
    let mut transaction = workspace.begin_transaction();
    assert_eq!(
        transaction.reopen_panel_with_fallback(&panels, request(99, 1)),
        Err(TransactionError::PanelNotClosed { panel: PanelId(2) })
    );
    assert_eq!(transaction.staged_workspace(), &before);
}
