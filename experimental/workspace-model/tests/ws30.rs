use rizz_workspace_model::{
    Axis, DockingRefusalReason, DockingRestrictions, DropCommandIds, DropEdge, DropTarget,
    DropZoneKind, GroupId, LayoutNode, PanelCatalog, PanelId, PanelMoveTarget, PanelSpec, Rect,
    RestrictedDockingError, RestrictedPanelDockingRequest, Size, SolveOutcome, SplitGroup,
    SplitSide, TabGroup, WindowId, Workspace, WorkspaceCommand, docking_target_refusal_reasons,
    plan_next_restricted_keyboard_group_move, plan_next_restricted_keyboard_panel_move,
};

const SOURCE: PanelId = PanelId(1);
const COMPOSE: PanelId = PanelId(3);
const FORGE: PanelId = PanelId(4);
const MIXER: PanelId = PanelId(5);

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("size")
}

fn spec(id: PanelId) -> PanelSpec {
    PanelSpec {
        id,
        kind: format!("panel-{}", id.0),
        min_size: size(10.0, 10.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![spec(SOURCE), spec(COMPOSE), spec(FORGE), spec(MIXER)]).expect("catalog")
}

fn tab(id: u64, members: &[PanelId], active: PanelId) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: members.to_vec(),
        active,
    })
}

fn split(id: u64, first: LayoutNode, second: LayoutNode) -> LayoutNode {
    LayoutNode::Split(SplitGroup {
        id: GroupId(id),
        axis: Axis::Horizontal,
        ratio_bp: 5_000,
        first: Box::new(first),
        second: Box::new(second),
    })
}

fn fixture() -> (Workspace, PanelCatalog) {
    (
        Workspace::new(
            split(
                9,
                tab(10, &[SOURCE], SOURCE),
                split(
                    11,
                    tab(12, &[COMPOSE, FORGE], COMPOSE),
                    tab(13, &[MIXER], MIXER),
                ),
            ),
            Vec::new(),
        ),
        catalog(),
    )
}

fn solved(workspace: &Workspace, panels: &PanelCatalog) -> rizz_workspace_model::LayoutSolution {
    let outcome = workspace
        .solve(panels, Rect::new(0.0, 0.0, 1_200.0, 600.0).expect("rect"))
        .expect("solve");
    let SolveOutcome::Solved(solution) = outcome else {
        panic!("fixture should solve")
    };
    solution
}

fn ids() -> DropCommandIds {
    DropCommandIds {
        new_split_group: GroupId(900),
        new_tab_group: GroupId(901),
    }
}

fn request(panel: PanelId, direction: DropEdge) -> RestrictedPanelDockingRequest {
    RestrictedPanelDockingRequest {
        panel,
        direction,
        ids: ids(),
        activate: true,
    }
}

fn restrictions() -> DockingRestrictions {
    DockingRestrictions {
        pinned_target_owner_panels: vec![FORGE],
        ..DockingRestrictions::default()
    }
}

#[test]
fn ws30_compose_forge_anchor_is_refused_then_next_legal_owner_selected() {
    let (workspace, panels) = fixture();
    let solution = solved(&workspace, &panels);
    let result = plan_next_restricted_keyboard_panel_move(
        &workspace,
        &panels,
        &solution,
        request(SOURCE, DropEdge::Right),
        &restrictions(),
    )
    .expect("restricted traversal");

    assert_eq!(result.refusals.len(), 1);
    assert_eq!(result.refusals[0].target.group, GroupId(12));
    assert_eq!(
        result.refusals[0].reasons,
        vec![DockingRefusalReason::PinnedTargetOwner]
    );
    let legal = result.legal.expect("next legal target");
    assert_eq!(legal.target.group, GroupId(13));
    assert_eq!(legal.target.kind, DropZoneKind::Edge(DropEdge::Right));
    assert_eq!(legal.skipped, vec![result.refusals[0].target]);
    assert_eq!(
        legal.plan.commands(),
        &[WorkspaceCommand::MovePanel {
            panel: SOURCE,
            target: PanelMoveTarget::BesideGroup {
                target_group: GroupId(13),
                new_split_group: GroupId(900),
                new_tab_group: GroupId(901),
                axis: Axis::Horizontal,
                ratio_bp: 5_000,
                side: SplitSide::Second,
            },
        }]
    );
}

#[test]
fn ws30_disallowed_direction_and_pinned_moving_panel_are_explicit_errors() {
    let (workspace, panels) = fixture();
    let solution = solved(&workspace, &panels);
    let no_right = DockingRestrictions {
        allowed_edges: vec![DropEdge::Left, DropEdge::Top, DropEdge::Bottom],
        ..DockingRestrictions::default()
    };
    assert_eq!(
        plan_next_restricted_keyboard_panel_move(
            &workspace,
            &panels,
            &solution,
            request(SOURCE, DropEdge::Right),
            &no_right,
        ),
        Err(RestrictedDockingError::DirectionNotAllowed {
            direction: DropEdge::Right
        })
    );

    let pinned_forge = DockingRestrictions {
        pinned_moving_panels: vec![FORGE],
        ..DockingRestrictions::default()
    };
    assert_eq!(
        plan_next_restricted_keyboard_panel_move(
            &workspace,
            &panels,
            &solution,
            request(FORGE, DropEdge::Right),
            &pinned_forge,
        ),
        Err(RestrictedDockingError::MovingPanelPinned { panel: FORGE })
    );
}

#[test]
fn ws30_target_refusal_reasons_are_complete_for_center_and_edges() {
    let (workspace, _) = fixture();
    let restricted = DockingRestrictions {
        pinned_target_owner_panels: vec![FORGE],
        allowed_edges: vec![DropEdge::Right],
        allow_center: false,
        ..DockingRestrictions::default()
    };
    let center = DropTarget {
        window: WindowId::MAIN,
        group: GroupId(12),
        kind: DropZoneKind::Center,
    };
    assert_eq!(
        docking_target_refusal_reasons(&workspace, center, &restricted),
        vec![
            DockingRefusalReason::PinnedTargetOwner,
            DockingRefusalReason::CenterNotAllowed,
        ]
    );
    let left = DropTarget {
        kind: DropZoneKind::Edge(DropEdge::Left),
        ..center
    };
    assert_eq!(
        docking_target_refusal_reasons(&workspace, left, &restricted),
        vec![
            DockingRefusalReason::PinnedTargetOwner,
            DockingRefusalReason::TargetEdgeNotAllowed,
        ]
    );
}

#[test]
fn ws30_all_restricted_candidates_return_none_with_ordered_refusals() {
    let (workspace, panels) = fixture();
    let solution = solved(&workspace, &panels);
    let restricted = DockingRestrictions {
        pinned_target_owner_panels: vec![FORGE, MIXER],
        ..DockingRestrictions::default()
    };
    let result = plan_next_restricted_keyboard_panel_move(
        &workspace,
        &panels,
        &solution,
        request(SOURCE, DropEdge::Right),
        &restricted,
    )
    .expect("traversal");
    assert!(result.legal.is_none());
    assert_eq!(
        result
            .refusals
            .iter()
            .map(|refusal| (refusal.target.group, refusal.reasons.clone()))
            .collect::<Vec<_>>(),
        vec![
            (GroupId(12), vec![DockingRefusalReason::PinnedTargetOwner]),
            (GroupId(13), vec![DockingRefusalReason::PinnedTargetOwner]),
        ]
    );
}

#[test]
fn ws30_group_traversal_uses_same_restrictions_and_pinned_group_error() {
    let (workspace, panels) = fixture();
    let solution = solved(&workspace, &panels);
    let result = plan_next_restricted_keyboard_group_move(
        &workspace,
        &panels,
        &solution,
        GroupId(10),
        DropEdge::Right,
        GroupId(902),
        &restrictions(),
    )
    .expect("group traversal");
    assert_eq!(result.refusals.len(), 1);
    assert_eq!(result.legal.expect("legal").target.group, GroupId(13));

    let pinned = DockingRestrictions {
        pinned_moving_groups: vec![GroupId(10)],
        ..DockingRestrictions::default()
    };
    assert_eq!(
        plan_next_restricted_keyboard_group_move(
            &workspace,
            &panels,
            &solution,
            GroupId(10),
            DropEdge::Right,
            GroupId(902),
            &pinned,
        ),
        Err(RestrictedDockingError::MovingGroupPinned { group: GroupId(10) })
    );
}
