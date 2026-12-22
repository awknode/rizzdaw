use rizz_workspace_model::{
    FloatingHintReconcileError, FloatingHintSuppressionReason, FloatingRoot, GroupId, LayoutNode,
    LegacyFloatingPanelHint, MAX_LEGACY_FLOATING_HINTS, PanelId, Rect, TabGroup, WindowId,
    Workspace, reconcile_legacy_floating_hints,
};

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("valid rect")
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
        tab(1, &[1], 1),
        vec![
            FloatingRoot {
                window: WindowId(7),
                rect: rect(100.0, 100.0, 800.0, 600.0),
                root: tab(20, &[11, 12], 11),
            },
            FloatingRoot {
                window: WindowId(8),
                rect: rect(-300.0, 40.0, 500.0, 400.0),
                root: tab(30, &[13], 13),
            },
        ],
    )
}

fn hint(panel: u64) -> LegacyFloatingPanelHint {
    LegacyFloatingPanelHint {
        panel: PanelId(panel),
        legacy_window: Some(WindowId(100 + panel)),
        rect: rect(panel as f64, panel as f64, 300.0, 200.0),
        monitor_key: Some(format!("legacy-{panel}")),
    }
}

#[test]
fn ws27_joined_group_produces_one_authoritative_launch_and_suppresses_legacy_duplicates() {
    let workspace = fixture();
    let hints = vec![hint(12), hint(99), hint(11), hint(12), hint(98), hint(98)];
    let report = reconcile_legacy_floating_hints(&workspace, &hints).expect("reconcile");

    assert_eq!(report.authoritative_launches.len(), 2);
    assert_eq!(report.authoritative_launches[0].window, WindowId(7));
    assert_eq!(report.authoritative_launches[0].root_group, GroupId(20));
    assert_eq!(
        report.authoritative_launches[0].panels,
        vec![PanelId(11), PanelId(12)]
    );
    assert_eq!(report.authoritative_launches[1].window, WindowId(8));
    assert_eq!(report.authoritative_launches[1].panels, vec![PanelId(13)]);

    assert_eq!(report.joined_hinted_groups.len(), 1);
    assert_eq!(report.joined_hinted_groups[0].window, WindowId(7));
    assert_eq!(report.joined_hinted_groups[0].group, GroupId(20));
    assert_eq!(
        report.joined_hinted_groups[0].hinted_members,
        vec![PanelId(11), PanelId(12)],
        "authoritative tab order wins over input hint order"
    );

    let suppressed = report
        .suppressed_hints
        .iter()
        .map(|entry| {
            (
                entry.hint.panel,
                entry.reason,
                entry.authoritative_window,
                entry.authoritative_group,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        suppressed,
        vec![
            (
                PanelId(12),
                FloatingHintSuppressionReason::OwnedByAuthoritativeWorkspace,
                Some(WindowId(7)),
                Some(GroupId(20))
            ),
            (
                PanelId(11),
                FloatingHintSuppressionReason::OwnedByAuthoritativeWorkspace,
                Some(WindowId(7)),
                Some(GroupId(20))
            ),
            (
                PanelId(12),
                FloatingHintSuppressionReason::RepeatedLegacyHint,
                None,
                None
            ),
            (
                PanelId(98),
                FloatingHintSuppressionReason::RepeatedLegacyHint,
                None,
                None
            ),
        ]
    );
    assert_eq!(report.preserved_hints, vec![hint(99), hint(98)]);
}

#[test]
fn ws27_closed_owned_panel_is_still_suppressed_instead_of_relaunched() {
    let mut workspace = Workspace::new(
        tab(1, &[1], 1),
        vec![FloatingRoot {
            window: WindowId(7),
            rect: rect(100.0, 100.0, 800.0, 600.0),
            root: tab(20, &[11, 12], 11),
        }],
    );
    // Move the model into the closed state through the public transaction path.
    let panels = rizz_workspace_model::PanelCatalog::new(vec![
        rizz_workspace_model::PanelSpec {
            id: PanelId(1),
            kind: "one".to_owned(),
            min_size: rizz_workspace_model::Size::new(1.0, 1.0).expect("size"),
        },
        rizz_workspace_model::PanelSpec {
            id: PanelId(11),
            kind: "eleven".to_owned(),
            min_size: rizz_workspace_model::Size::new(1.0, 1.0).expect("size"),
        },
        rizz_workspace_model::PanelSpec {
            id: PanelId(12),
            kind: "twelve".to_owned(),
            min_size: rizz_workspace_model::Size::new(1.0, 1.0).expect("size"),
        },
    ])
    .expect("catalog");
    let mut transaction = workspace.begin_transaction();
    transaction
        .close_panel(&panels, PanelId(12))
        .expect("close");
    transaction.commit(&mut workspace, &panels).expect("commit");

    let report = reconcile_legacy_floating_hints(&workspace, &[hint(12)]).expect("reconcile");
    assert_eq!(report.suppressed_hints.len(), 1);
    assert_eq!(
        report.suppressed_hints[0].reason,
        FloatingHintSuppressionReason::OwnedByAuthoritativeWorkspace
    );
    assert_eq!(report.suppressed_hints[0].authoritative_window, None);
    assert_eq!(report.suppressed_hints[0].authoritative_group, None);
    assert!(report.preserved_hints.is_empty());
    assert!(report.joined_hinted_groups.is_empty());
}

#[test]
fn ws27_no_hints_still_reports_each_authoritative_float_once() {
    let report = reconcile_legacy_floating_hints(&fixture(), &[]).expect("reconcile");
    assert_eq!(report.authoritative_launches.len(), 2);
    assert!(report.joined_hinted_groups.is_empty());
    assert!(report.suppressed_hints.is_empty());
    assert!(report.preserved_hints.is_empty());
}

#[test]
fn ws27_hint_input_is_bounded_and_deterministic() {
    let hints = (0..=MAX_LEGACY_FLOATING_HINTS)
        .map(|index| hint(index as u64 + 1))
        .collect::<Vec<_>>();
    assert_eq!(
        reconcile_legacy_floating_hints(&fixture(), &hints),
        Err(FloatingHintReconcileError::TooManyHints {
            count: MAX_LEGACY_FLOATING_HINTS + 1
        })
    );

    let bounded = vec![hint(12), hint(99), hint(11), hint(12)];
    let first = reconcile_legacy_floating_hints(&fixture(), &bounded).expect("first");
    let second = reconcile_legacy_floating_hints(&fixture(), &bounded).expect("second");
    assert_eq!(first, second);
}
