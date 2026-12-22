use rizz_workspace_model::{
    FloatingRoot, GroupId, LayoutNode, PanelAvailability, PanelCatalog, PanelDecodeFact, PanelId,
    PanelMoveTarget, PanelSpec, ProviderRestorationDestination, ProviderRestorationRequest,
    ProviderRetirementPlanError, Rect, Size, TabGroup, WindowId, Workspace, WorkspaceCommand,
    plan_bulk_provider_retirement,
};

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("size")
}

fn rect() -> Rect {
    Rect::new(0.0, 0.0, 500.0, 400.0).expect("rect")
}

fn spec(id: u64) -> PanelSpec {
    PanelSpec {
        id: PanelId(id),
        kind: format!("panel-{id}"),
        min_size: size(10.0, 10.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![spec(1), spec(2), spec(3), spec(4)]).expect("catalog")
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
        tab(1, &[1, 2], 1),
        vec![FloatingRoot {
            window: WindowId(1),
            rect: rect(),
            root: tab(3, &[3, 4], 4),
        }],
    )
}

fn missing(panel: u64) -> PanelDecodeFact {
    PanelDecodeFact {
        panel: PanelId(panel),
        serialized_kind: format!("panel-{panel}"),
        catalog_kind: None,
        availability: PanelAvailability::MissingSpec,
    }
}

fn group(workspace: &Workspace, id: u64) -> &TabGroup {
    fn find(node: &LayoutNode, id: GroupId) -> Option<&TabGroup> {
        match node {
            LayoutNode::Tabs(group) if group.id == id => Some(group),
            LayoutNode::Tabs(_) => None,
            LayoutNode::Split(split) => find(&split.first, id).or_else(|| find(&split.second, id)),
        }
    }
    find(workspace.main(), GroupId(id))
        .or_else(|| {
            workspace
                .floats()
                .iter()
                .find_map(|floating| find(&floating.root, GroupId(id)))
        })
        .expect("group")
}

fn destination(panel: u64, group: u64, index: usize) -> ProviderRestorationDestination {
    ProviderRestorationDestination {
        panel: PanelId(panel),
        target: PanelMoveTarget::Tabs {
            group: GroupId(group),
            index,
            activate: true,
        },
    }
}

#[test]
fn ws34_bulk_retire_and_readd_preserves_active_valid_tabs_in_other_roots() {
    let panels = catalog();
    let mut workspace = fixture();
    let diagnostics = vec![missing(3), missing(2)];
    let retirement = plan_bulk_provider_retirement(&workspace, &diagnostics).expect("plan retire");
    assert_eq!(retirement.original_diagnostics, diagnostics);
    assert_eq!(retirement.retired_panels, vec![PanelId(2), PanelId(3)]);
    assert!(retirement.already_retired_panels.is_empty());
    let plan = retirement.plan.expect("visible retirements");
    assert_eq!(
        plan.commands(),
        &[
            WorkspaceCommand::ClosePanel { panel: PanelId(2) },
            WorkspaceCommand::ClosePanel { panel: PanelId(3) },
        ]
    );

    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, &panels)
        .expect("execute retire");
    transaction
        .commit(&mut workspace, &panels)
        .expect("commit retire");
    assert_eq!(workspace.closed_items().len(), 2);
    assert_eq!(group(&workspace, 1).members, vec![PanelId(1)]);
    assert_eq!(group(&workspace, 1).active, PanelId(1));
    assert_eq!(group(&workspace, 3).members, vec![PanelId(4)]);
    assert_eq!(group(&workspace, 3).active, PanelId(4));

    let restore_request = ProviderRestorationRequest {
        diagnostics,
        destinations: vec![destination(2, 1, 1), destination(3, 3, 0)],
    };
    let mut restore = workspace.begin_transaction();
    let report = restore
        .restore_provider_additions(&panels, &restore_request)
        .expect("restore re-added providers");
    assert_eq!(report.restored_panels, vec![PanelId(2), PanelId(3)]);
    restore
        .commit(&mut workspace, &panels)
        .expect("commit restore");

    assert!(workspace.closed_items().is_empty());
    assert_eq!(group(&workspace, 1).members, vec![PanelId(1), PanelId(2)]);
    assert_eq!(group(&workspace, 1).active, PanelId(1));
    assert_eq!(group(&workspace, 3).members, vec![PanelId(3), PanelId(4)]);
    assert_eq!(group(&workspace, 3).active, PanelId(4));
}

#[test]
fn ws34_already_closed_panel_is_idempotent_and_produces_no_empty_plan() {
    let panels = catalog();
    let mut workspace = fixture();
    let mut close = workspace.begin_transaction();
    close.close_panel(&panels, PanelId(2)).expect("close");
    close.commit(&mut workspace, &panels).expect("commit close");

    let retirement = plan_bulk_provider_retirement(&workspace, &[missing(2)]).expect("plan");
    assert!(retirement.plan.is_none());
    assert!(retirement.retired_panels.is_empty());
    assert_eq!(retirement.already_retired_panels, vec![PanelId(2)]);
}

#[test]
fn ws34_invalid_retirement_inputs_are_explicit() {
    let workspace = fixture();
    assert_eq!(
        plan_bulk_provider_retirement(&workspace, &[]),
        Err(ProviderRetirementPlanError::EmptyDiagnostics)
    );
    assert_eq!(
        plan_bulk_provider_retirement(&workspace, &[missing(2), missing(2)]),
        Err(ProviderRetirementPlanError::DuplicateDiagnostic { panel: PanelId(2) })
    );
    let mut available = missing(2);
    available.availability = PanelAvailability::Available;
    available.catalog_kind = Some("panel-2".to_owned());
    assert_eq!(
        plan_bulk_provider_retirement(&workspace, &[available]),
        Err(ProviderRetirementPlanError::AvailablePanel { panel: PanelId(2) })
    );
    assert_eq!(
        plan_bulk_provider_retirement(&workspace, &[missing(99)]),
        Err(ProviderRetirementPlanError::UnknownPanel { panel: PanelId(99) })
    );
}
