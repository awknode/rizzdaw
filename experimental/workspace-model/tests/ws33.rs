use rizz_workspace_model::{
    Axis, GroupId, LayoutNode, PanelCatalog, PanelId, PanelMoveTarget, PanelSpec, Size, SplitGroup,
    SplitSide, TabGroup, TransactionError, Workspace, WorkspaceCommand, WorkspaceCommandPlan,
    decode_workspace, encode_workspace, strict_panel_policy,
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
            second: Box::new(tab(2, &[2], 2)),
        }),
        Vec::new(),
    )
}

fn stage_pending_move(
    workspace: &Workspace,
    panels: &PanelCatalog,
) -> rizz_workspace_model::WorkspaceTransaction {
    let mut pending = workspace.begin_transaction();
    pending
        .move_panel(
            panels,
            PanelId(2),
            PanelMoveTarget::BesideGroup {
                target_group: GroupId(1),
                new_split_group: GroupId(900),
                new_tab_group: GroupId(901),
                axis: Axis::Vertical,
                ratio_bp: 5_000,
                side: SplitSide::Second,
            },
        )
        .expect("stage pending move");
    pending
}

fn decoded_snapshot(workspace: &Workspace, panels: &PanelCatalog) -> Workspace {
    let bytes = encode_workspace(workspace, panels).expect("encode");
    let decoded = decode_workspace(&bytes, panels, &strict_panel_policy).expect("decode");
    assert_eq!(decoded.workspace.revision(), workspace.revision());
    assert_eq!(decoded.workspace, *workspace);
    decoded.workspace
}

#[test]
fn ws33_reset_restore_reusing_ids_and_revision_stales_pending_transaction() {
    let panels = catalog();
    let mut workspace = fixture();
    let pending = stage_pending_move(&workspace, &panels);
    let snapshot = decoded_snapshot(&workspace, &panels);

    let mut restore = workspace.begin_transaction();
    let plan = WorkspaceCommandPlan::single(WorkspaceCommand::ResetToWorkspace {
        workspace: Box::new(snapshot),
    });
    plan.execute(&mut restore, &panels).expect("stage reset");
    let revision = restore
        .commit(&mut workspace, &panels)
        .expect("commit reset");
    assert_eq!(revision, 1);
    assert_eq!(workspace.revision(), 1);

    assert_eq!(
        pending.commit(&mut workspace, &panels),
        Err(TransactionError::StaleRevision {
            expected: 0,
            actual: 1
        })
    );
}

#[test]
fn ws33_different_same_revision_replacement_is_base_mismatch_not_clean_commit() {
    let panels = catalog();
    let mut workspace = fixture();
    let pending = stage_pending_move(&workspace, &panels);
    let alternate = Workspace::new(
        LayoutNode::Split(SplitGroup {
            id: GroupId(100),
            axis: Axis::Horizontal,
            ratio_bp: 4_000,
            first: Box::new(tab(1, &[1], 1)),
            second: Box::new(tab(2, &[2], 2)),
        }),
        Vec::new(),
    );
    assert_eq!(alternate.revision(), workspace.revision());
    workspace = alternate;

    assert_eq!(
        pending.commit(&mut workspace, &panels),
        Err(TransactionError::WorkspaceBaseMismatch)
    );
}

#[test]
fn ws33_bit_identical_out_of_model_replacement_requires_host_generation_or_drop_transactions() {
    let panels = catalog();
    let mut workspace = fixture();
    let pending = stage_pending_move(&workspace, &panels);
    let snapshot = decoded_snapshot(&workspace, &panels);

    // Direct assignment is outside the transaction model. Because the snapshot
    // is bit-identical, revision and topology checks cannot distinguish it from
    // the original base; this test pins why hosts must use a session generation
    // or discard pending transactions when replacing state this way.
    workspace = snapshot;
    let revision = pending
        .commit(&mut workspace, &panels)
        .expect("indistinguishable bit-identical replacement");
    assert_eq!(revision, 1);
    assert!(matches!(
        workspace.main(),
        LayoutNode::Split(split) if split.id == GroupId(900)
    ));
}

#[test]
fn ws33_fresh_transaction_after_reset_restore_can_commit_normally() {
    let panels = catalog();
    let mut workspace = fixture();
    let snapshot = decoded_snapshot(&workspace, &panels);
    let mut restore = workspace.begin_transaction();
    WorkspaceCommandPlan::single(WorkspaceCommand::ResetToWorkspace {
        workspace: Box::new(snapshot),
    })
    .execute(&mut restore, &panels)
    .expect("stage reset");
    restore
        .commit(&mut workspace, &panels)
        .expect("commit reset");

    let mut fresh = workspace.begin_transaction();
    fresh
        .activate_tab(&panels, PanelId(2))
        .expect("fresh command");
    assert_eq!(fresh.commit(&mut workspace, &panels), Ok(2));
}
