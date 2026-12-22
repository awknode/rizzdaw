use rizz_workspace_model::{
    Axis, GroupId, LayoutNode, PanelAvailability, PanelCatalog, PanelDecodeFact, PanelId,
    PanelMoveTarget, PanelSpec, ProviderRestorationDestination, ProviderRestorationRequest, Size,
    SplitGroup, TabGroup, TransactionError, Workspace,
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

fn catalog_with_added() -> PanelCatalog {
    PanelCatalog::new(vec![spec(1), spec(2), spec(11)]).expect("catalog")
}

fn tab(id: u64, members: &[u64], active: u64) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: members.iter().copied().map(PanelId).collect(),
        active: PanelId(active),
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

fn fixture() -> Workspace {
    Workspace::new(
        split(
            100,
            Axis::Horizontal,
            5_000,
            tab(1, &[1], 1),
            tab(2, &[2], 2),
        ),
        Vec::new(),
    )
}

fn missing_fact(panel: u64) -> PanelDecodeFact {
    PanelDecodeFact {
        panel: PanelId(panel),
        serialized_kind: format!("panel-{panel}"),
        catalog_kind: None,
        availability: PanelAvailability::MissingSpec,
    }
}

fn destination(panel: u64, activate: bool) -> ProviderRestorationDestination {
    ProviderRestorationDestination {
        panel: PanelId(panel),
        target: PanelMoveTarget::Tabs {
            group: GroupId(1),
            index: 1,
            activate,
        },
    }
}

fn target_tab(workspace: &Workspace) -> &TabGroup {
    fn find(node: &LayoutNode) -> Option<&TabGroup> {
        match node {
            LayoutNode::Tabs(group) if group.id == GroupId(1) => Some(group),
            LayoutNode::Tabs(_) => None,
            LayoutNode::Split(split) => find(&split.first).or_else(|| find(&split.second)),
        }
    }
    find(workspace.main()).expect("target tab")
}

#[test]
fn ws22_provider_addition_restores_at_default_without_stealing_active_tab() {
    let panels = catalog_with_added();
    let mut workspace = fixture();
    let diagnostics = vec![missing_fact(12), missing_fact(11), missing_fact(1)];
    let request = ProviderRestorationRequest {
        diagnostics: diagnostics.clone(),
        destinations: vec![destination(11, true)],
    };

    let mut transaction = workspace.begin_transaction();
    let report = transaction
        .restore_provider_additions(&panels, &request)
        .expect("restore provider additions");
    assert_eq!(report.original_diagnostics, diagnostics);
    assert_eq!(report.restored_panels, vec![PanelId(11)]);
    assert_eq!(report.already_present_panels, vec![PanelId(1)]);
    assert_eq!(report.deferred_panels, vec![PanelId(12)]);
    transaction.commit(&mut workspace, &panels).expect("commit");

    let target = target_tab(&workspace);
    assert_eq!(target.members, vec![PanelId(1), PanelId(11)]);
    assert_eq!(
        target.active,
        PanelId(1),
        "destination activate=true is normalized away"
    );
}

#[test]
fn ws22_closed_panel_restoration_removes_closed_inventory_without_activation_theft() {
    let panels = catalog_with_added();
    let mut workspace = fixture();
    let mut close = workspace.begin_transaction();
    close.close_panel(&panels, PanelId(2)).expect("close");
    close.commit(&mut workspace, &panels).expect("commit close");
    assert_eq!(workspace.closed_items().len(), 1);

    let request = ProviderRestorationRequest {
        diagnostics: vec![missing_fact(2)],
        destinations: vec![destination(2, true)],
    };
    let mut transaction = workspace.begin_transaction();
    let report = transaction
        .restore_provider_additions(&panels, &request)
        .expect("restore closed panel");
    assert_eq!(report.restored_panels, vec![PanelId(2)]);
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit restore");

    assert!(workspace.closed_items().is_empty());
    let target = target_tab(&workspace);
    assert_eq!(target.members, vec![PanelId(1), PanelId(2)]);
    assert_eq!(target.active, PanelId(1));
}

#[test]
fn ws22_missing_destination_is_atomic_and_input_errors_are_explicit() {
    let panels = catalog_with_added();
    let workspace = fixture();
    let before = workspace.clone();
    let request = ProviderRestorationRequest {
        diagnostics: vec![missing_fact(11)],
        destinations: Vec::new(),
    };
    let mut transaction = workspace.begin_transaction();
    assert_eq!(
        transaction.restore_provider_additions(&panels, &request),
        Err(TransactionError::InvalidProviderRestoration {
            reason: "missing destination for available panel"
        })
    );
    assert_eq!(transaction.staged_workspace(), &before);

    assert_eq!(
        workspace.begin_transaction().restore_provider_additions(
            &panels,
            &ProviderRestorationRequest {
                diagnostics: vec![missing_fact(11), missing_fact(11)],
                destinations: vec![destination(11, false)],
            },
        ),
        Err(TransactionError::InvalidProviderRestoration {
            reason: "duplicate restoration diagnostic"
        })
    );
    assert_eq!(
        workspace.begin_transaction().restore_provider_additions(
            &panels,
            &ProviderRestorationRequest {
                diagnostics: vec![missing_fact(11)],
                destinations: vec![destination(11, false), destination(11, false)],
            },
        ),
        Err(TransactionError::InvalidProviderRestoration {
            reason: "duplicate restoration destination"
        })
    );
    assert_eq!(
        workspace.begin_transaction().restore_provider_additions(
            &panels,
            &ProviderRestorationRequest {
                diagnostics: vec![missing_fact(11)],
                destinations: vec![destination(12, false)],
            },
        ),
        Err(TransactionError::InvalidProviderRestoration {
            reason: "destination has no matching diagnostic"
        })
    );
}

#[test]
fn ws22_invalid_destination_rolls_back_all_restored_panels_atomically() {
    let workspace = fixture();
    let before = workspace.clone();
    let wide_catalog =
        PanelCatalog::new(vec![spec(1), spec(2), spec(11), spec(12)]).expect("wide catalog");
    let request = ProviderRestorationRequest {
        diagnostics: vec![missing_fact(11), missing_fact(12)],
        destinations: vec![
            destination(11, false),
            ProviderRestorationDestination {
                panel: PanelId(12),
                target: PanelMoveTarget::Tabs {
                    group: GroupId(99),
                    index: 0,
                    activate: false,
                },
            },
        ],
    };

    let mut transaction = workspace.begin_transaction();
    assert!(matches!(
        transaction.restore_provider_additions(&wide_catalog, &request),
        Err(TransactionError::TargetGroupNotFound { .. })
    ));
    assert_eq!(transaction.staged_workspace(), &before);
}
