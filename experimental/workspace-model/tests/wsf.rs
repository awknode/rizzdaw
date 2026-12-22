use rizz_workspace_model::{
    Axis, DelayedRestoreConditions, DelayedRestoreConsumeResult, DelayedRestorePlan, FloatingRoot,
    GeometryRecoveryPolicy, GroupId, GroupMoveTarget, LayoutNode, MonitorWorkArea, PanelCatalog,
    PanelId, PanelSpec, Rect, Size, SplitGroup, SplitSide, TabGroup, TransactionError, WindowId,
    Workspace, WorkspaceCommand, WorkspaceCommandPlan, recover_window_geometry,
};

const MAIN_A: PanelId = PanelId(1);
const TARGET: PanelId = PanelId(2);
const FLOAT_A: PanelId = PanelId(11);
const FLOAT_B: PanelId = PanelId(12);
const FLOAT_C: PanelId = PanelId(13);

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("valid size")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("valid rect")
}

fn spec(id: PanelId) -> PanelSpec {
    PanelSpec {
        id,
        kind: format!("panel-{}", id.0),
        min_size: size(10.0, 10.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![
        spec(MAIN_A),
        spec(TARGET),
        spec(FLOAT_A),
        spec(FLOAT_B),
        spec(FLOAT_C),
    ])
    .expect("catalog")
}

fn tab(id: u64, panel: PanelId) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: vec![panel],
        active: panel,
    })
}

fn node_has_panel(node: &LayoutNode, panel: PanelId) -> bool {
    match node {
        LayoutNode::Tabs(group) => group.members.contains(&panel),
        LayoutNode::Split(split) => {
            node_has_panel(&split.first, panel) || node_has_panel(&split.second, panel)
        }
    }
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
        split(100, Axis::Horizontal, 5_000, tab(1, MAIN_A), tab(2, TARGET)),
        vec![FloatingRoot {
            window: WindowId(1),
            rect: rect(10.0, 20.0, 500.0, 300.0),
            root: split(
                201,
                Axis::Horizontal,
                5_000,
                tab(202, FLOAT_A),
                tab(203, FLOAT_B),
            ),
        }],
    )
}

fn cross_window_move(target_group: u64, new_split_group: u64) -> WorkspaceCommand {
    WorkspaceCommand::MoveGroup {
        group: GroupId(202),
        target: GroupMoveTarget::BesideGroup {
            target_group: GroupId(target_group),
            new_split_group: GroupId(new_split_group),
            axis: Axis::Vertical,
            ratio_bp: 5_000,
            side: SplitSide::Second,
        },
    }
}

#[test]
fn wsf_closed_identical_group_id_does_not_satisfy_stale_cross_window_target() {
    let panels = catalog();
    let mut workspace = fixture();
    let mut close = workspace.begin_transaction();
    close
        .close_group(&panels, GroupId(2))
        .expect("close target");
    close.commit(&mut workspace, &panels).expect("commit close");
    assert_eq!(workspace.closed_items().len(), 1);
    let before_failed_move = workspace.clone();

    let mut transaction = workspace.begin_transaction();
    assert_eq!(
        transaction.move_group(
            &panels,
            GroupId(202),
            GroupMoveTarget::BesideGroup {
                target_group: GroupId(2),
                new_split_group: GroupId(901),
                axis: Axis::Vertical,
                ratio_bp: 5_000,
                side: SplitSide::Second,
            },
        ),
        Err(TransactionError::TargetGroupNotFound { group: GroupId(2) }),
        "the identical ID retained in closed inventory is not a visible cross-window target"
    );
    assert_eq!(transaction.staged_workspace(), &before_failed_move);
}

#[test]
fn wsf_close_then_stale_cross_window_move_in_one_plan_rolls_back_close() {
    let panels = catalog();
    let workspace = fixture();
    let before = workspace.clone();
    let plan = WorkspaceCommandPlan::new(vec![
        WorkspaceCommand::CloseGroup { group: GroupId(2) },
        cross_window_move(2, 901),
    ])
    .expect("plan");

    let mut transaction = workspace.begin_transaction();
    assert_eq!(
        plan.execute(&mut transaction, &panels),
        Err(TransactionError::TargetGroupNotFound { group: GroupId(2) })
    );
    assert_eq!(transaction.staged_workspace(), &before);
    assert!(transaction.staged_workspace().closed_items().is_empty());
}

#[test]
fn wsf_close_and_reopen_reusing_group_id_stales_prebuilt_cross_window_commit() {
    let panels = catalog();
    let mut workspace = fixture();
    let before = workspace.clone();
    let mut stale = workspace.begin_transaction();
    stale
        .move_group(
            &panels,
            GroupId(202),
            GroupMoveTarget::BesideGroup {
                target_group: GroupId(2),
                new_split_group: GroupId(901),
                axis: Axis::Vertical,
                ratio_bp: 5_000,
                side: SplitSide::Second,
            },
        )
        .expect("prebuilt cross-window move stages while target is visible");

    let mut close = workspace.begin_transaction();
    close
        .close_group(&panels, GroupId(2))
        .expect("close target");
    close.commit(&mut workspace, &panels).expect("commit close");

    let mut reopen = workspace.begin_transaction();
    reopen
        .reopen_group(
            &panels,
            GroupId(2),
            GroupMoveTarget::BesideGroup {
                target_group: GroupId(1),
                new_split_group: GroupId(950),
                axis: Axis::Horizontal,
                ratio_bp: 5_000,
                side: SplitSide::Second,
            },
        )
        .expect("reopen same group ID");
    reopen
        .commit(&mut workspace, &panels)
        .expect("commit reopen");

    assert_eq!(
        stale.commit(&mut workspace, &panels),
        Err(TransactionError::StaleRevision {
            expected: 0,
            actual: 2
        })
    );
    assert!(node_has_panel(workspace.main(), TARGET));
    assert!(workspace.closed_items().is_empty());
    assert_ne!(workspace, before, "only close/reopen commits are visible");
}

fn json_rect(value: &serde_json::Value) -> Rect {
    rect(
        value["x"].as_f64().expect("rect x"),
        value["y"].as_f64().expect("rect y"),
        value["width"].as_f64().expect("rect width"),
        value["height"].as_f64().expect("rect height"),
    )
}

#[test]
fn wsf_monitor_identity_vectors_pin_duplicate_and_missing_display_identity() {
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("../vectors/monitor-identity-v1.json"))
            .expect("monitor identity vector JSON");
    assert_eq!(
        vectors["format"].as_str(),
        Some("rizz-workspace-monitor-identity-vectors")
    );
    assert_eq!(vectors["version"].as_u64(), Some(1));
    let policy = GeometryRecoveryPolicy {
        title_height: vectors["policy"]["title_height"]
            .as_f64()
            .expect("policy title height"),
        minimum_title_width: vectors["policy"]["minimum_title_width"]
            .as_f64()
            .expect("policy width"),
        minimum_title_height: vectors["policy"]["minimum_title_height"]
            .as_f64()
            .expect("policy height"),
    };
    let cases = vectors["cases"].as_array().expect("case array");
    assert_eq!(cases.len(), 4);

    for case in cases {
        let name = case["name"].as_str().expect("case name");
        let monitors = case["monitors"]
            .as_array()
            .expect("monitors")
            .iter()
            .map(|monitor| MonitorWorkArea {
                key: monitor["key"].as_str().map(str::to_owned),
                physical_work_area: json_rect(monitor),
                scale_percent: monitor["scale_percent"].as_f64().expect("scale"),
            })
            .collect::<Vec<_>>();
        let recovered = recover_window_geometry(
            json_rect(&case["desired"]),
            case["preferred_monitor_key"].as_str(),
            &monitors,
            policy,
        )
        .unwrap_or_else(|error| panic!("{name}: recovery failed: {error}"));
        let expect = &case["expect"];
        assert_eq!(
            recovered.monitor_index,
            expect["monitor_index"].as_u64().expect("monitor index") as usize,
            "{name} monitor index"
        );
        assert_eq!(
            recovered.monitor_key.as_deref(),
            expect["monitor_key"].as_str(),
            "{name} monitor key"
        );
        assert_eq!(recovered.rect, json_rect(&expect["rect"]), "{name} rect");

        let actual = recovered.diagnostics;
        let expected = &expect["diagnostics"];
        macro_rules! assert_count {
            ($field:ident) => {
                assert_eq!(
                    actual.$field,
                    expected[stringify!($field)]
                        .as_u64()
                        .expect("diagnostic count") as usize,
                    "{} {}",
                    name,
                    stringify!($field)
                );
            };
        }
        macro_rules! assert_flag {
            ($field:ident) => {
                assert_eq!(
                    actual.$field,
                    expected[stringify!($field)]
                        .as_bool()
                        .expect("diagnostic flag"),
                    "{} {}",
                    name,
                    stringify!($field)
                );
            };
        }
        assert_count!(monitor_count);
        assert_count!(valid_monitor_count);
        assert_count!(invalid_monitor_count);
        assert_flag!(preferred_key_present);
        assert_flag!(preferred_key_missing);
        assert_flag!(preferred_key_matched);
        assert_flag!(duplicate_preferred_key);
        assert_flag!(preferred_monitor_disconnected);
        assert_flag!(desired_was_reachable);
        assert_flag!(resized);
        assert_flag!(moved);
        assert_flag!(fallback_monitor_used);
    }
}

#[test]
fn wsf_nested_collapsed_branch_retains_last_float_until_branch_moves_out() {
    let panels = catalog();
    let mut workspace = Workspace::new(
        split(100, Axis::Horizontal, 5_000, tab(1, MAIN_A), tab(2, TARGET)),
        vec![FloatingRoot {
            window: WindowId(1),
            rect: rect(10.0, 20.0, 500.0, 300.0),
            root: split(
                201,
                Axis::Horizontal,
                5_000,
                tab(202, FLOAT_A),
                split(
                    210,
                    Axis::Vertical,
                    6_000,
                    tab(211, FLOAT_B),
                    tab(212, FLOAT_C),
                ),
            ),
        }],
    );

    let mut collapse = workspace.begin_transaction();
    collapse
        .collapse_group(&panels, GroupId(210))
        .expect("collapse nested floating branch");
    collapse
        .commit(&mut workspace, &panels)
        .expect("commit collapse");

    let mut move_visible = workspace.begin_transaction();
    move_visible
        .move_group(
            &panels,
            GroupId(202),
            GroupMoveTarget::BesideGroup {
                target_group: GroupId(2),
                new_split_group: GroupId(901),
                axis: Axis::Vertical,
                ratio_bp: 5_000,
                side: SplitSide::Second,
            },
        )
        .expect("move last visible floating leaf to main");
    move_visible
        .commit(&mut workspace, &panels)
        .expect("commit visible move");

    assert_eq!(
        workspace.floats().len(),
        1,
        "collapsed branch retains floating host"
    );
    assert_eq!(workspace.floats()[0].window, WindowId(1));
    assert_eq!(workspace.floats()[0].root.group_id(), GroupId(210));
    assert!(workspace.collapsed_groups().contains(&GroupId(210)));
    assert!(!node_has_panel(workspace.main(), FLOAT_B));
    assert!(!node_has_panel(workspace.main(), FLOAT_C));

    let mut expand = workspace.begin_transaction();
    expand
        .expand_group(&panels, GroupId(210))
        .expect("expand retained branch");
    expand
        .commit(&mut workspace, &panels)
        .expect("commit expand");

    let mut move_branch = workspace.begin_transaction();
    move_branch
        .move_group(
            &panels,
            GroupId(210),
            GroupMoveTarget::BesideGroup {
                target_group: GroupId(1),
                new_split_group: GroupId(902),
                axis: Axis::Horizontal,
                ratio_bp: 5_000,
                side: SplitSide::Second,
            },
        )
        .expect("move retained nested branch to main");
    move_branch
        .commit(&mut workspace, &panels)
        .expect("commit branch move");

    assert!(
        workspace.floats().is_empty(),
        "last float retires only when the hidden branch also leaves"
    );
    assert!(node_has_panel(workspace.main(), FLOAT_A));
    assert!(node_has_panel(workspace.main(), FLOAT_B));
    assert!(node_has_panel(workspace.main(), FLOAT_C));
}

#[test]
fn wsf_delayed_restore_interrupted_by_maximize_is_one_shot_and_snapshot_authoritative() {
    let panels = catalog();
    let snapshot = fixture();
    let mut delayed = DelayedRestorePlan::new(
        snapshot.clone(),
        77,
        DelayedRestoreConditions::welcome_active(),
    )
    .expect("delayed restore plan");
    let mut live = fixture();

    let mut maximize = live.begin_transaction();
    maximize
        .maximize_group(&panels, WindowId::MAIN, GroupId(2))
        .expect("maximize interruption");
    assert_eq!(maximize.commit(&mut live, &panels), Ok(1));
    assert_eq!(
        live.maximized_groups().get(&WindowId::MAIN),
        Some(&GroupId(2)),
        "interruption is visible before restore consumption"
    );

    let DelayedRestoreConsumeResult::Consumed {
        workspace: restored,
    } = delayed.consume(77)
    else {
        panic!("first restore consumption must yield the snapshot")
    };
    assert_eq!(restored, snapshot);
    let restore = WorkspaceCommandPlan::single(WorkspaceCommand::ResetToWorkspace {
        workspace: Box::new(restored),
    });
    let mut transaction = live.begin_transaction();
    restore
        .execute(&mut transaction, &panels)
        .expect("stage snapshot restore");
    assert_eq!(transaction.commit(&mut live, &panels), Ok(2));

    assert!(live.maximized_groups().is_empty());
    assert_eq!(live.main(), snapshot.main());
    assert_eq!(live.floats(), snapshot.floats());
    assert_eq!(live.closed_items(), snapshot.closed_items());
    assert_eq!(live.floats().len(), 1, "restore did not duplicate floats");
    assert_eq!(
        delayed.consume(77),
        DelayedRestoreConsumeResult::AlreadyConsumed,
        "retry after interruption cannot launch a second restore"
    );
}
