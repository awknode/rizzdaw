use rizz_workspace_model::CommandPlanError;
use rizz_workspace_model::{
    Axis, DropEdge, FloatingRoot, GroupId, LayoutNode, PanelCatalog, PanelId, PanelSpec, Rect,
    Size, SolveOutcome, SplitGroup, TabGroup, WindowId, Workspace, WorkspaceCommand,
    plan_directional_focus,
};

const P1: PanelId = PanelId(1);
const P2: PanelId = PanelId(2);
const INACTIVE: PanelId = PanelId(3);
const FLOAT_PANEL: PanelId = PanelId(11);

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
    PanelCatalog::new(vec![spec(P1), spec(P2), spec(INACTIVE), spec(FLOAT_PANEL)]).expect("catalog")
}

fn tabs(id: u64, members: &[PanelId], active: PanelId) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: members.to_vec(),
        active,
    })
}

fn one_tab(id: u64, panel: PanelId) -> LayoutNode {
    tabs(id, &[panel], panel)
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
            tabs(1, &[P1, INACTIVE], P1),
            one_tab(2, P2),
        ),
        vec![FloatingRoot {
            window: WindowId(1),
            rect: rect(500.0, 0.0, 500.0, 600.0),
            root: one_tab(3, FLOAT_PANEL),
        }],
    )
}

fn solved(workspace: &Workspace, panels: &PanelCatalog) -> rizz_workspace_model::LayoutSolution {
    let SolveOutcome::Solved(solution) = workspace
        .solve(panels, rect(0.0, 0.0, 1_000.0, 600.0))
        .expect("solve")
    else {
        panic!("workspace should solve")
    };
    solution
}

fn focused_panel(plan: &rizz_workspace_model::WorkspaceCommandPlan) -> PanelId {
    let [WorkspaceCommand::ActivateTab { panel }] = plan.commands() else {
        panic!("expected one activation command")
    };
    *panel
}

#[test]
fn ws20_exact_cross_window_ties_use_host_back_to_front_window_order() {
    let panels = catalog();
    let workspace = fixture();
    let solution = solved(&workspace, &panels);

    let float_front = plan_directional_focus(
        &solution,
        P1,
        DropEdge::Right,
        &[WindowId::MAIN, WindowId(1)],
    )
    .expect("float-front focus")
    .expect("target");
    assert_eq!(focused_panel(&float_front), FLOAT_PANEL);

    let main_front = plan_directional_focus(
        &solution,
        P1,
        DropEdge::Right,
        &[WindowId(1), WindowId::MAIN],
    )
    .expect("main-front focus")
    .expect("target");
    assert_eq!(focused_panel(&main_front), P2);
}

#[test]
fn ws20_activation_plan_uses_shared_command_without_movement() {
    let panels = catalog();
    let mut workspace = fixture();
    let solution = solved(&workspace, &panels);
    let before_topology = workspace.clone();
    let plan = plan_directional_focus(
        &solution,
        P1,
        DropEdge::Right,
        &[WindowId::MAIN, WindowId(1)],
    )
    .expect("focus plan")
    .expect("target");
    assert_eq!(
        plan.commands(),
        &[WorkspaceCommand::ActivateTab { panel: FLOAT_PANEL }]
    );

    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, &panels).expect("execute");
    transaction.commit(&mut workspace, &panels).expect("commit");
    assert_eq!(workspace.floats()[0].root, before_topology.floats()[0].root);
}

#[test]
fn ws20_hidden_and_inactive_content_is_excluded_and_no_target_is_explicit() {
    let panels = catalog();
    let mut workspace = fixture();
    let mut collapse = workspace.begin_transaction();
    collapse
        .collapse_group(&panels, GroupId(3))
        .expect("collapse float");
    collapse
        .commit(&mut workspace, &panels)
        .expect("commit collapse");
    let solution = solved(&workspace, &panels);
    let plan = plan_directional_focus(
        &solution,
        P1,
        DropEdge::Right,
        &[WindowId::MAIN, WindowId(1)],
    )
    .expect("focus with hidden float")
    .expect("main target remains");
    assert_eq!(focused_panel(&plan), P2);

    let mut collapse_main = workspace.begin_transaction();
    collapse_main
        .collapse_group(&panels, GroupId(2))
        .expect("collapse main target");
    collapse_main
        .commit(&mut workspace, &panels)
        .expect("commit collapse");
    let empty_solution = solved(&workspace, &panels);
    assert_eq!(
        plan_directional_focus(
            &empty_solution,
            P1,
            DropEdge::Right,
            &[WindowId::MAIN, WindowId(1)],
        )
        .expect("valid empty focus search"),
        None,
        "collapsed targets produce no focus target"
    );

    let inactive_solution = solved(&workspace, &panels);
    assert_eq!(
        plan_directional_focus(
            &inactive_solution,
            INACTIVE,
            DropEdge::Right,
            &[WindowId::MAIN, WindowId(1)],
        ),
        Err(CommandPlanError::InvalidCommand {
            reason: "focus source is not the active tab"
        })
    );
}

#[test]
fn ws20_window_order_validation_is_explicit() {
    let panels = catalog();
    let workspace = fixture();
    let solution = solved(&workspace, &panels);
    assert_eq!(
        plan_directional_focus(&solution, P1, DropEdge::Right, &[]),
        Err(CommandPlanError::InvalidCommand {
            reason: "window order is empty"
        })
    );
    assert_eq!(
        plan_directional_focus(
            &solution,
            P1,
            DropEdge::Right,
            &[WindowId::MAIN, WindowId::MAIN],
        ),
        Err(CommandPlanError::InvalidCommand {
            reason: "duplicate window in focus order"
        })
    );
    assert_eq!(
        plan_directional_focus(&solution, P1, DropEdge::Right, &[WindowId::MAIN]),
        Err(CommandPlanError::InvalidCommand {
            reason: "solution window missing from focus order"
        })
    );
    assert_eq!(
        plan_directional_focus(
            &solution,
            PanelId(99),
            DropEdge::Right,
            &[WindowId::MAIN, WindowId(1)],
        ),
        Err(CommandPlanError::UnknownPanel { panel: PanelId(99) })
    );
}
