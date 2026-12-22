use rizz_workspace_model::{
    DelayedRestoreCancelResult, DelayedRestoreConditions, DelayedRestoreConsumeResult,
    DelayedRestoreError, DelayedRestorePlan, DelayedRestoreStatus, GroupId, LayoutNode, PanelId,
    TabGroup, Workspace,
};

fn workspace() -> Workspace {
    Workspace::new(
        LayoutNode::Tabs(TabGroup {
            id: GroupId(1),
            members: vec![PanelId(1), PanelId(2)],
            active: PanelId(1),
        }),
        Vec::new(),
    )
}

#[test]
fn ws28_matching_generation_consumes_once_and_repeated_consume_is_noop() {
    let snapshot = workspace();
    let mut plan = DelayedRestorePlan::new(
        snapshot.clone(),
        42,
        DelayedRestoreConditions::welcome_active(),
    )
    .expect("plan");
    assert_eq!(plan.status(), DelayedRestoreStatus::Pending);
    assert_eq!(
        plan.conditions(),
        DelayedRestoreConditions::welcome_active()
    );
    assert_eq!(plan.workspace(), &snapshot);

    let consumed = plan.consume(42);
    let DelayedRestoreConsumeResult::Consumed {
        workspace: restored,
    } = consumed
    else {
        panic!("first consume should yield payload")
    };
    assert_eq!(restored, snapshot);
    assert_eq!(plan.status(), DelayedRestoreStatus::Consumed);
    assert_eq!(
        plan.consume(42),
        DelayedRestoreConsumeResult::AlreadyConsumed
    );
    assert_eq!(plan.cancel(42), DelayedRestoreCancelResult::AlreadyConsumed);
}

#[test]
fn ws28_cancel_is_idempotent_and_prevents_later_consumption() {
    let mut plan = DelayedRestorePlan::new(
        workspace(),
        7,
        DelayedRestoreConditions::display_topology_unavailable(),
    )
    .expect("plan");
    assert_eq!(plan.cancel(7), DelayedRestoreCancelResult::Cancelled);
    assert_eq!(plan.status(), DelayedRestoreStatus::Cancelled);
    assert_eq!(plan.cancel(7), DelayedRestoreCancelResult::AlreadyCancelled);
    assert_eq!(plan.consume(7), DelayedRestoreConsumeResult::Cancelled);
}

#[test]
fn ws28_stale_generation_changes_nothing_then_current_generation_can_continue() {
    let mut plan =
        DelayedRestorePlan::new(workspace(), 9, DelayedRestoreConditions::both()).expect("plan");
    assert_eq!(
        plan.consume(8),
        DelayedRestoreConsumeResult::StaleGeneration {
            expected: 9,
            actual: 8
        }
    );
    assert_eq!(
        plan.cancel(10),
        DelayedRestoreCancelResult::StaleGeneration {
            expected: 9,
            actual: 10
        }
    );
    assert_eq!(plan.status(), DelayedRestoreStatus::Pending);
    assert!(matches!(
        plan.consume(9),
        DelayedRestoreConsumeResult::Consumed { .. }
    ));
}

#[test]
fn ws28_plan_requires_an_explicit_delay_condition() {
    assert_eq!(
        DelayedRestorePlan::new(
            workspace(),
            1,
            DelayedRestoreConditions {
                display_topology_unavailable: false,
                welcome_active: false,
            },
        ),
        Err(DelayedRestoreError::NoDelayCondition)
    );
}

#[test]
fn ws28_consumed_payload_is_a_snapshot_independent_of_retained_plan() {
    let snapshot = workspace();
    let mut plan = DelayedRestorePlan::new(
        snapshot.clone(),
        3,
        DelayedRestoreConditions::welcome_active(),
    )
    .expect("plan");
    let DelayedRestoreConsumeResult::Consumed {
        workspace: mut restored,
    } = plan.consume(3)
    else {
        panic!("consume")
    };
    let mut transaction = restored.begin_transaction();
    let panels = rizz_workspace_model::PanelCatalog::new(vec![
        rizz_workspace_model::PanelSpec {
            id: PanelId(1),
            kind: "one".to_owned(),
            min_size: rizz_workspace_model::Size::new(1.0, 1.0).expect("size"),
        },
        rizz_workspace_model::PanelSpec {
            id: PanelId(2),
            kind: "two".to_owned(),
            min_size: rizz_workspace_model::Size::new(1.0, 1.0).expect("size"),
        },
    ])
    .expect("catalog");
    transaction
        .activate_tab(&panels, PanelId(2))
        .expect("activate");
    transaction.commit(&mut restored, &panels).expect("commit");
    assert_ne!(restored, snapshot);
    assert_eq!(plan.workspace(), &snapshot);
}
