use rizz_workspace_model::{
    Axis, FloatingRoot, GatherToMainRequest, GroupId, LayoutNode, PanelCatalog, PanelId, PanelSpec,
    Rect, Size, SolveOutcome, SplitGroup, TabGroup, WindowId, Workspace,
};

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("size")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("rect")
}

fn spec(id: u64, minimum_width: f64) -> PanelSpec {
    PanelSpec {
        id: PanelId(id),
        kind: format!("panel-{id}"),
        min_size: size(minimum_width, 10.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![
        spec(1, 40.0),
        spec(2, 60.0),
        spec(3, 60.0),
        spec(4, 30.0),
    ])
    .expect("catalog")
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
        tab(1, 1),
        vec![
            FloatingRoot {
                window: WindowId(1),
                rect: rect(10.0, 10.0, 200.0, 100.0),
                root: LayoutNode::Split(SplitGroup {
                    id: GroupId(201),
                    axis: Axis::Horizontal,
                    ratio_bp: 5_000,
                    first: Box::new(tab(202, 2)),
                    second: Box::new(tab(203, 3)),
                }),
            },
            FloatingRoot {
                window: WindowId(2),
                rect: rect(20.0, 20.0, 100.0, 100.0),
                root: tab(301, 4),
            },
        ],
    )
}

fn gather(workspace: &mut Workspace, panels: &PanelCatalog) {
    let mut transaction = workspace.begin_transaction();
    transaction
        .gather_to_main(
            panels,
            &GatherToMainRequest {
                windows: vec![WindowId(1), WindowId(2)],
                target_group: GroupId(1),
                axis: Axis::Horizontal,
                new_split_groups: vec![GroupId(901), GroupId(902)],
            },
        )
        .expect("stage gather");
    transaction
        .commit(workspace, panels)
        .expect("commit gather");
}

fn visible_panels(node: &LayoutNode, output: &mut Vec<PanelId>) {
    match node {
        LayoutNode::Tabs(group) => output.extend(group.members.iter().copied()),
        LayoutNode::Split(split) => {
            visible_panels(&split.first, output);
            visible_panels(&split.second, output);
        }
    }
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "actual {actual} expected {expected}"
    );
}

#[test]
fn ws35_gather_rebalances_overflow_using_existing_minima_without_drops() {
    let panels = catalog();
    let mut workspace = fixture();
    gather(&mut workspace, &panels);

    let outcome = workspace
        .solve(&panels, rect(0.0, 0.0, 300.0, 100.0))
        .expect("solve");
    let SolveOutcome::Solved(solution) = outcome else {
        panic!("300 logical width must admit gathered minimum width 190");
    };

    for panel in [1, 2, 3, 4].map(PanelId) {
        assert!(
            solution.panel_rect(panel).is_some(),
            "visible panel {panel:?} was dropped"
        );
    }
    assert_close(
        solution
            .panel_rect(PanelId(1))
            .expect("panel1")
            .rect
            .width(),
        99.99,
    );
    assert_close(
        solution
            .panel_rect(PanelId(2))
            .expect("panel2")
            .rect
            .width(),
        60.0,
    );
    assert_close(
        solution
            .panel_rect(PanelId(3))
            .expect("panel3")
            .rect
            .width(),
        60.0,
    );
    assert_close(
        solution
            .panel_rect(PanelId(4))
            .expect("panel4")
            .rect
            .width(),
        80.01,
    );

    let inner = solution
        .split_group_geometry(WindowId::MAIN, GroupId(902))
        .expect("inner arrangement geometry");
    assert_close(inner.actual_center, 219.99);
}

#[test]
fn ws35_physically_insufficient_gather_reports_space_and_drops_no_topology() {
    let panels = catalog();
    let mut workspace = fixture();
    gather(&mut workspace, &panels);

    let outcome = workspace
        .solve(&panels, rect(0.0, 0.0, 179.999, 100.0))
        .expect("solve result");
    let SolveOutcome::InsufficientSpace(insufficient) = outcome else {
        panic!("179.999 logical width must be insufficient for required width 190");
    };
    assert_eq!(insufficient.window, WindowId::MAIN);
    assert_close(insufficient.required.width(), 190.0);
    assert_close(insufficient.available.width(), 179.999);

    let mut panels_after = Vec::new();
    visible_panels(workspace.main(), &mut panels_after);
    panels_after.sort();
    assert_eq!(
        panels_after,
        vec![PanelId(1), PanelId(2), PanelId(3), PanelId(4)],
        "insufficient solve must not drop gathered panels"
    );
    assert!(
        workspace.floats().is_empty(),
        "gather remains atomic and complete"
    );
}
