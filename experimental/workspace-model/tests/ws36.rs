use rizz_workspace_model::{
    Axis, DockingRefusalReason, DockingRestrictions, DropCommandIds, DropEdge, DropZoneKind,
    FloatingRoot, GroupId, LayoutNode, PanelAvailability, PanelCatalog, PanelDecodeFact, PanelId,
    PanelMoveTarget, PanelSpec, ProviderRestorationDestination, ProviderRestorationRequest, Rect,
    ReopenDestinationUsed, ReopenPanelWithFallbackRequest, RestrictedPanelDockingRequest, Size,
    SolveOutcome, SplitGroup, TabGroup, WindowId, Workspace, WorkspaceCommand,
    plan_directional_focus, plan_next_restricted_keyboard_panel_move, plan_panel_move_to_drop,
};

fn vector() -> serde_json::Value {
    serde_json::from_str(include_str!("../vectors/canonical-replay-v1.json")).expect("vector json")
}

fn rect_json(value: &serde_json::Value) -> Rect {
    Rect::new(
        value["x"].as_f64().expect("x"),
        value["y"].as_f64().expect("y"),
        value["width"].as_f64().expect("width"),
        value["height"].as_f64().expect("height"),
    )
    .expect("rect")
}

fn edge(value: &str) -> DropEdge {
    match value {
        "left" => DropEdge::Left,
        "right" => DropEdge::Right,
        "top" => DropEdge::Top,
        "bottom" => DropEdge::Bottom,
        other => panic!("unknown edge {other}"),
    }
}

fn panel_ids(value: &serde_json::Value) -> Vec<PanelId> {
    value
        .as_array()
        .expect("panel array")
        .iter()
        .map(|panel| PanelId(panel.as_u64().expect("panel id")))
        .collect()
}

fn catalog(vector: &serde_json::Value) -> PanelCatalog {
    PanelCatalog::new(
        vector["panels"]
            .as_array()
            .expect("panels")
            .iter()
            .map(|panel| PanelSpec {
                id: PanelId(panel["id"].as_u64().expect("id")),
                kind: panel["kind"].as_str().expect("kind").to_owned(),
                min_size: Size::new(
                    panel["min_width"].as_f64().expect("min width"),
                    panel["min_height"].as_f64().expect("min height"),
                )
                .expect("min size"),
            })
            .collect::<Vec<_>>(),
    )
    .expect("catalog")
}

fn tabs(id: u64, members: Vec<PanelId>, active: PanelId) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members,
        active,
    })
}

fn initial_workspace(vector: &serde_json::Value) -> Workspace {
    let initial = &vector["initial"];
    let floating = &initial["floating"];
    Workspace::new(
        LayoutNode::Split(SplitGroup {
            id: GroupId(initial["root_split_group"].as_u64().expect("root split")),
            axis: Axis::Vertical,
            ratio_bp: initial["root_ratio_bp"].as_u64().expect("ratio") as u16,
            first: Box::new(tabs(
                initial["upper_group"].as_u64().expect("upper group"),
                vec![PanelId(initial["forge_panel"].as_u64().expect("forge"))],
                PanelId(initial["forge_panel"].as_u64().expect("forge")),
            )),
            second: Box::new(tabs(
                initial["lower_group"].as_u64().expect("lower group"),
                panel_ids(&initial["lower_members"]),
                PanelId(initial["lower_active"].as_u64().expect("lower active")),
            )),
        }),
        vec![FloatingRoot {
            window: WindowId(floating["window"].as_u64().expect("float window")),
            rect: rect_json(&floating["rect"]),
            root: tabs(
                floating["group"].as_u64().expect("float group"),
                panel_ids(&floating["members"]),
                PanelId(floating["active"].as_u64().expect("float active")),
            ),
        }],
    )
}

fn solved(
    workspace: &Workspace,
    panels: &PanelCatalog,
    rect: Rect,
) -> rizz_workspace_model::LayoutSolution {
    let SolveOutcome::Solved(solution) = workspace.solve(panels, rect).expect("solve") else {
        panic!("canonical workspace must solve")
    };
    solution
}

fn group_ref(node: &LayoutNode, id: GroupId) -> Option<&TabGroup> {
    match node {
        LayoutNode::Tabs(group) if group.id == id => Some(group),
        LayoutNode::Tabs(_) => None,
        LayoutNode::Split(split) => {
            group_ref(&split.first, id).or_else(|| group_ref(&split.second, id))
        }
    }
}

fn workspace_group(workspace: &Workspace, id: u64) -> &TabGroup {
    group_ref(workspace.main(), GroupId(id))
        .or_else(|| {
            workspace
                .floats()
                .iter()
                .find_map(|floating| group_ref(&floating.root, GroupId(id)))
        })
        .expect("group")
}

fn panel_window(node: &LayoutNode, panel: PanelId, window: WindowId) -> Option<WindowId> {
    match node {
        LayoutNode::Tabs(group) if group.members.contains(&panel) => Some(window),
        LayoutNode::Tabs(_) => None,
        LayoutNode::Split(split) => panel_window(&split.first, panel, window)
            .or_else(|| panel_window(&split.second, panel, window)),
    }
}

fn workspace_panel_window(workspace: &Workspace, panel: PanelId) -> Option<WindowId> {
    panel_window(workspace.main(), panel, WindowId::MAIN).or_else(|| {
        workspace
            .floats()
            .iter()
            .find_map(|floating| panel_window(&floating.root, panel, floating.window))
    })
}

fn visible_count(node: &LayoutNode) -> usize {
    match node {
        LayoutNode::Tabs(group) => group.members.len(),
        LayoutNode::Split(split) => visible_count(&split.first) + visible_count(&split.second),
    }
}

fn commit_plan(
    workspace: &mut Workspace,
    panels: &PanelCatalog,
    plan: &rizz_workspace_model::WorkspaceCommandPlan,
) -> u64 {
    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, panels)
        .expect("execute plan");
    transaction.commit(workspace, panels).expect("commit plan")
}

fn move_target(group: u64, index: usize, activate: bool) -> PanelMoveTarget {
    PanelMoveTarget::Tabs {
        group: GroupId(group),
        index,
        activate,
    }
}

#[test]
fn ws36_canonical_studio_replay_executes_exact_apis_and_commits() {
    let vector = vector();
    assert_eq!(
        vector["format"].as_str(),
        Some("rizz-workspace-canonical-replay")
    );
    assert_eq!(vector["version"].as_u64(), Some(1));
    let panels = catalog(&vector);
    let mut workspace = initial_workspace(&vector);
    workspace.validate(&panels).expect("initial validates");
    let main_rect = rect_json(&vector["initial"]["main_rect"]);
    let replay = &vector["replay"];
    let window_order = replay["window_order"]
        .as_array()
        .expect("window order")
        .iter()
        .map(|window| WindowId(window.as_u64().expect("window")))
        .collect::<Vec<_>>();

    let focus = &replay["focus"];
    assert_eq!(focus["api"].as_str(), Some("plan_directional_focus"));
    let solution = solved(&workspace, &panels, main_rect);
    let focus_plan = plan_directional_focus(
        &solution,
        PanelId(focus["source_panel"].as_u64().expect("focus source")),
        edge(focus["direction"].as_str().expect("focus direction")),
        &window_order,
    )
    .expect("focus search")
    .expect("focus target");
    assert_eq!(
        focus_plan.commands(),
        &[WorkspaceCommand::ActivateTab {
            panel: PanelId(
                focus["expected_target_panel"]
                    .as_u64()
                    .expect("focus target")
            )
        }]
    );
    assert_eq!(
        commit_plan(&mut workspace, &panels, &focus_plan),
        focus["expected_revision"].as_u64().expect("focus revision")
    );

    let restrictions = &vector["restrictions"];
    let restrictions = DockingRestrictions {
        pinned_moving_panels: panel_ids(&restrictions["pinned_moving_panels"]),
        pinned_moving_groups: Vec::new(),
        pinned_target_groups: Vec::new(),
        pinned_target_owner_panels: panel_ids(&restrictions["pinned_target_owner_panels"]),
        allowed_edges: restrictions["allowed_edges"]
            .as_array()
            .expect("allowed edges")
            .iter()
            .map(|value| edge(value.as_str().expect("edge")))
            .collect(),
        allow_center: restrictions["allow_center"]
            .as_bool()
            .expect("allow center"),
    };
    let movement = &replay["move"];
    let solution = solved(&workspace, &panels, main_rect);
    let ids = DropCommandIds {
        new_split_group: GroupId(movement["new_split_group"].as_u64().expect("split id")),
        new_tab_group: GroupId(movement["new_tab_group"].as_u64().expect("tab id")),
    };
    let move_panel = PanelId(movement["panel"].as_u64().expect("move panel"));
    let direction = edge(movement["direction"].as_str().expect("move direction"));
    let restricted = plan_next_restricted_keyboard_panel_move(
        &workspace,
        &panels,
        &solution,
        RestrictedPanelDockingRequest {
            panel: move_panel,
            direction,
            ids,
            activate: movement["activate"].as_bool().expect("activate"),
        },
        &restrictions,
    )
    .expect("restricted traversal");
    assert_eq!(restricted.refusals.len(), 1);
    assert_eq!(
        restricted.refusals[0].target.group,
        GroupId(
            movement["expected_refusal"]["group"]
                .as_u64()
                .expect("refusal group")
        )
    );
    assert_eq!(
        restricted.refusals[0].reasons,
        vec![DockingRefusalReason::PinnedTargetOwner]
    );
    let legal = restricted.legal.expect("legal traversal target");
    let expected_target = &movement["expected_target"];
    assert_eq!(
        legal.target.window,
        WindowId(expected_target["window"].as_u64().expect("target window"))
    );
    assert_eq!(
        legal.target.group,
        GroupId(expected_target["group"].as_u64().expect("target group"))
    );
    assert_eq!(
        legal.target.kind,
        DropZoneKind::Edge(edge(expected_target["edge"].as_str().expect("target edge")))
    );
    assert_eq!(legal.skipped, vec![restricted.refusals[0].target]);
    let pointer_plan = plan_panel_move_to_drop(&workspace, move_panel, legal.target, ids, false)
        .expect("equivalent pointer plan");
    assert_eq!(
        legal.plan, pointer_plan,
        "WS21 keyboard/pointer equivalence"
    );
    assert_eq!(
        commit_plan(&mut workspace, &panels, &legal.plan),
        movement["expected_revision"]
            .as_u64()
            .expect("move revision")
    );

    let mixer_group = vector["initial"]["floating"]["group"]
        .as_u64()
        .expect("mixer group");
    assert_eq!(
        workspace_group(&workspace, mixer_group).members,
        panel_ids(&vector["initial"]["floating"]["members"]),
        "Mixer+Devices remain joined"
    );
    assert_eq!(
        workspace_panel_window(&workspace, move_panel),
        Some(WindowId(
            vector["initial"]["floating"]["window"]
                .as_u64()
                .expect("float window")
        ))
    );

    let provider = &replay["provider"];
    let provider_panel = PanelId(provider["panel"].as_u64().expect("provider panel"));
    let mut close_provider = workspace.begin_transaction();
    close_provider
        .close_panel(&panels, provider_panel)
        .expect("close provider");
    assert_eq!(
        close_provider
            .commit(&mut workspace, &panels)
            .expect("commit provider close"),
        provider["close_revision"]
            .as_u64()
            .expect("provider close revision")
    );
    let provider_kind = vector["panels"]
        .as_array()
        .expect("panels")
        .iter()
        .find(|panel| panel["id"].as_u64() == Some(provider_panel.0))
        .and_then(|panel| panel["kind"].as_str())
        .expect("provider kind");
    let restore_request = ProviderRestorationRequest {
        diagnostics: vec![PanelDecodeFact {
            panel: provider_panel,
            serialized_kind: provider_kind.to_owned(),
            catalog_kind: Some(provider_kind.to_owned()),
            availability: PanelAvailability::MissingSpec,
        }],
        destinations: vec![ProviderRestorationDestination {
            panel: provider_panel,
            target: move_target(
                provider["destination"]["group"]
                    .as_u64()
                    .expect("restore group"),
                provider["destination"]["index"]
                    .as_u64()
                    .expect("restore index") as usize,
                provider["destination"]["activate"]
                    .as_bool()
                    .expect("restore activate"),
            ),
        }],
    };
    let mut restore = workspace.begin_transaction();
    let restore_report = restore
        .restore_provider_additions(&panels, &restore_request)
        .expect("restore provider");
    assert_eq!(
        restore_report.restored_panels,
        provider["expected_restored"]
            .as_array()
            .expect("restored")
            .iter()
            .map(|panel| PanelId(panel.as_u64().expect("restored panel")))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        restore
            .commit(&mut workspace, &panels)
            .expect("commit provider restore"),
        provider["restore_revision"]
            .as_u64()
            .expect("provider restore revision")
    );

    let fallback = &replay["fallback"];
    let fallback_panel = PanelId(fallback["panel"].as_u64().expect("fallback panel"));
    let mut close_fallback = workspace.begin_transaction();
    close_fallback
        .close_panel(&panels, fallback_panel)
        .expect("close fallback panel");
    assert_eq!(
        close_fallback
            .commit(&mut workspace, &panels)
            .expect("commit fallback close"),
        fallback["close_revision"]
            .as_u64()
            .expect("fallback close revision")
    );
    let mut reopen = workspace.begin_transaction();
    let reopen_report = reopen
        .reopen_panel_with_fallback(
            &panels,
            ReopenPanelWithFallbackRequest {
                panel: fallback_panel,
                preferred: move_target(
                    fallback["preferred_group"]
                        .as_u64()
                        .expect("preferred group"),
                    0,
                    true,
                ),
                fallback: move_target(
                    fallback["fallback"]["group"]
                        .as_u64()
                        .expect("fallback group"),
                    fallback["fallback"]["index"]
                        .as_u64()
                        .expect("fallback index") as usize,
                    fallback["fallback"]["activate"]
                        .as_bool()
                        .expect("fallback activate"),
                ),
            },
        )
        .expect("fallback reopen");
    assert_eq!(reopen_report.used, ReopenDestinationUsed::Fallback);
    assert_eq!(
        reopen
            .commit(&mut workspace, &panels)
            .expect("commit fallback reopen"),
        fallback["reopen_revision"]
            .as_u64()
            .expect("fallback reopen revision")
    );

    let expected = &vector["expected_final"];
    assert_eq!(
        workspace.revision(),
        expected["revision"].as_u64().expect("final revision")
    );
    let lower_group = vector["initial"]["lower_group"]
        .as_u64()
        .expect("lower group");
    let lower = workspace_group(&workspace, lower_group);
    assert_eq!(lower.members, panel_ids(&expected["lower_members"]));
    assert_eq!(
        lower.active,
        PanelId(expected["lower_active"].as_u64().expect("lower active"))
    );
    let mixer = workspace_group(&workspace, mixer_group);
    assert_eq!(mixer.members, panel_ids(&expected["mixer_devices_members"]));
    assert_eq!(
        mixer.active,
        PanelId(
            expected["mixer_devices_active"]
                .as_u64()
                .expect("mixer active")
        )
    );
    assert_eq!(
        workspace.closed_items().len(),
        expected["closed_count"].as_u64().expect("closed") as usize
    );
    let visible = visible_count(workspace.main())
        + workspace
            .floats()
            .iter()
            .map(|floating| visible_count(&floating.root))
            .sum::<usize>();
    assert_eq!(
        visible,
        expected["visible_panel_count"]
            .as_u64()
            .expect("visible count") as usize
    );
    assert!(
        workspace.floats().len() == 1,
        "Mixer+Devices remain in one separate float"
    );
}

#[test]
fn ws36_vector_declares_studio_api_and_expected_commit_sequence() {
    let vector = vector();
    let apis = vector["studio_integration"]["exact_apis"]
        .as_array()
        .expect("apis")
        .iter()
        .map(|api| api.as_str().expect("api"))
        .collect::<Vec<_>>();
    assert_eq!(
        apis,
        vec![
            "solve_workspace",
            "plan_directional_focus",
            "WorkspaceCommandPlan::execute",
            "WorkspaceTransaction::commit",
            "plan_next_restricted_keyboard_panel_move",
            "plan_panel_move_to_drop",
            "WorkspaceTransaction::close_panel",
            "WorkspaceTransaction::restore_provider_additions",
            "WorkspaceTransaction::reopen_panel_with_fallback",
        ]
    );
    let commits = vector["studio_integration"]["expected_commits"]
        .as_array()
        .expect("commits")
        .iter()
        .map(|commit| {
            (
                commit["step"].as_str().expect("step").to_owned(),
                commit["revision"].as_u64().expect("revision"),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        commits,
        vec![
            ("focus".to_owned(), 1),
            ("move".to_owned(), 2),
            ("provider-close".to_owned(), 3),
            ("provider-restore".to_owned(), 4),
            ("fallback-close".to_owned(), 5),
            ("fallback-reopen".to_owned(), 6),
        ]
    );
}
