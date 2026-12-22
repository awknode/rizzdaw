use std::collections::{BTreeMap, BTreeSet};

use rizz_workspace_model::{
    Axis, ClosedItem, FloatingRoot, GroupId, LayoutNode, PanelCatalog, PanelId, PanelMoveTarget,
    PanelSpec, Rect, Size, SplitGroup, TabGroup, WindowId, Workspace, WorkspaceCommand,
    WorkspaceCommandPlan, decode_workspace, encode_workspace, strict_panel_policy,
};

const REPLAY_CYCLES: usize = 256;
const RESET_INTERVAL: usize = 32;

#[derive(Clone, Copy)]
struct XorShift64 {
    state: u64,
}

impl XorShift64 {
    const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next(&mut self) -> u64 {
        let mut value = self.state;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.state = value;
        value
    }

    fn below(&mut self, upper: usize) -> usize {
        (self.next() % upper as u64) as usize
    }
}

fn pick_remove<T>(rng: &mut XorShift64, values: &mut Vec<T>) -> Option<T> {
    if values.is_empty() {
        return None;
    }
    let index = rng.below(values.len());
    Some(values.remove(index))
}

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("valid size")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("valid rect")
}

fn spec(id: u64) -> PanelSpec {
    PanelSpec {
        id: PanelId(id),
        kind: format!("kind-{id}"),
        min_size: size(80.0, 60.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new((1..=10).map(spec).collect::<Vec<_>>()).expect("catalog")
}

fn tabs(id: u64, members: &[u64], active: u64) -> LayoutNode {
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

fn fixture() -> (Workspace, PanelCatalog) {
    let lower = split(
        14,
        Axis::Vertical,
        6_000,
        tabs(13, &[5, 6], 5),
        tabs(15, &[7], 7),
    );
    let bottom = split(11, Axis::Horizontal, 4_500, tabs(12, &[3, 4], 3), lower);
    let main = split(9, Axis::Vertical, 3_500, tabs(10, &[1, 2], 1), bottom);
    let floating = FloatingRoot {
        window: WindowId(1),
        rect: rect(-120.0, 40.0, 900.0, 700.0),
        root: split(
            20,
            Axis::Horizontal,
            5_500,
            tabs(21, &[8, 9], 8),
            tabs(22, &[10], 10),
        ),
    };
    (Workspace::new(main, vec![floating]), catalog())
}

#[derive(Clone, Debug, PartialEq)]
struct StructuralSnapshot {
    main: LayoutNode,
    floats: Vec<FloatingRoot>,
    closed: Vec<ClosedItem>,
    collapsed: BTreeSet<GroupId>,
    maximized: BTreeMap<WindowId, GroupId>,
}

fn snapshot(workspace: &Workspace) -> StructuralSnapshot {
    StructuralSnapshot {
        main: workspace.main().clone(),
        floats: workspace.floats().to_vec(),
        closed: workspace.closed_items().to_vec(),
        collapsed: workspace.collapsed_groups().clone(),
        maximized: workspace.maximized_groups().clone(),
    }
}

#[derive(Clone, Debug)]
struct TabInfo {
    window: WindowId,
    group: GroupId,
    members: Vec<PanelId>,
    active: PanelId,
}

#[derive(Clone, Copy, Debug)]
struct SplitInfo {
    group: GroupId,
    ratio_bp: u16,
}

fn collect_infos(
    node: &LayoutNode,
    window: WindowId,
    tabs_out: &mut Vec<TabInfo>,
    splits_out: &mut Vec<SplitInfo>,
) {
    match node {
        LayoutNode::Tabs(group) => tabs_out.push(TabInfo {
            window,
            group: group.id,
            members: group.members.clone(),
            active: group.active,
        }),
        LayoutNode::Split(group) => {
            splits_out.push(SplitInfo {
                group: group.id,
                ratio_bp: group.ratio_bp,
            });
            collect_infos(&group.first, window, tabs_out, splits_out);
            collect_infos(&group.second, window, tabs_out, splits_out);
        }
    }
}

fn infos(workspace: &Workspace) -> (Vec<TabInfo>, Vec<SplitInfo>) {
    let mut tabs = Vec::new();
    let mut splits = Vec::new();
    collect_infos(workspace.main(), WindowId::MAIN, &mut tabs, &mut splits);
    for floating in workspace.floats() {
        collect_infos(&floating.root, floating.window, &mut tabs, &mut splits);
    }
    (tabs, splits)
}

fn assert_codec_roundtrip(workspace: &Workspace, panels: &PanelCatalog, cycle: usize, label: &str) {
    let bytes = encode_workspace(workspace, panels)
        .unwrap_or_else(|error| panic!("cycle {cycle} {label}: encode failed: {error}"));
    let decoded = decode_workspace(&bytes, panels, &strict_panel_policy)
        .unwrap_or_else(|error| panic!("cycle {cycle} {label}: decode failed: {error}"));
    assert_eq!(
        decoded.workspace, *workspace,
        "cycle {cycle} {label}: decoded workspace differs"
    );
    assert!(decoded.report.is_clean());
    let reencoded = encode_workspace(&decoded.workspace, panels)
        .unwrap_or_else(|error| panic!("cycle {cycle} {label}: reencode failed: {error}"));
    assert_eq!(
        reencoded, bytes,
        "cycle {cycle} {label}: codec bytes unstable"
    );
}

fn execute_commands(
    workspace: &mut Workspace,
    panels: &PanelCatalog,
    commands: Vec<WorkspaceCommand>,
    batched: bool,
    cycle: usize,
) -> usize {
    let mut codec_checks = 0;
    if batched {
        let plan = WorkspaceCommandPlan::new(commands).expect("bounded replay plan");
        let mut transaction = workspace.begin_transaction();
        plan.execute(&mut transaction, panels)
            .unwrap_or_else(|error| panic!("cycle {cycle}: batched plan failed: {error}"));
        transaction
            .commit(workspace, panels)
            .unwrap_or_else(|error| panic!("cycle {cycle}: batched commit failed: {error}"));
        assert_codec_roundtrip(workspace, panels, cycle, "batch");
        codec_checks += 1;
    } else {
        for (step, command) in commands.into_iter().enumerate() {
            let plan = WorkspaceCommandPlan::single(command);
            let mut transaction = workspace.begin_transaction();
            plan.execute(&mut transaction, panels)
                .unwrap_or_else(|error| {
                    panic!("cycle {cycle} step {step}: command failed: {error}")
                });
            transaction
                .commit(workspace, panels)
                .unwrap_or_else(|error| {
                    panic!("cycle {cycle} step {step}: commit failed: {error}")
                });
            assert_codec_roundtrip(workspace, panels, cycle, "step");
            codec_checks += 1;
        }
    }
    codec_checks
}

fn related_pair_family(
    workspace: &Workspace,
    rng: &mut XorShift64,
) -> (Vec<WorkspaceCommand>, Vec<WorkspaceCommand>, &'static str) {
    let (tabs, splits) = infos(workspace);
    match rng.below(5) {
        0 => {
            let mut candidates: Vec<_> = tabs
                .iter()
                .filter(|tab| tab.members.len() > 1)
                .cloned()
                .collect();
            let count = 1 + rng.below(3);
            let mut forward = Vec::new();
            let mut inverse = Vec::new();
            for _ in 0..count {
                let Some(tab) = pick_remove(rng, &mut candidates) else {
                    break;
                };
                let target = tab
                    .members
                    .iter()
                    .copied()
                    .find(|panel| *panel != tab.active)
                    .expect("multi-member tab");
                forward.push(WorkspaceCommand::ActivateTab { panel: target });
                inverse.push(WorkspaceCommand::ActivateTab { panel: tab.active });
            }
            (forward, inverse, "activate")
        }
        1 => {
            let mut candidates = splits;
            let count = 1 + rng.below(3);
            let mut forward = Vec::new();
            let mut inverse = Vec::new();
            for _ in 0..count {
                let Some(split) = pick_remove(rng, &mut candidates) else {
                    break;
                };
                let delta = 1 + u16::try_from(rng.below(97)).expect("bounded delta");
                let changed = if split.ratio_bp > 4_900 {
                    split.ratio_bp - delta
                } else {
                    split.ratio_bp + delta
                };
                forward.push(WorkspaceCommand::SetSplitRatio {
                    group: split.group,
                    ratio_bp: changed,
                });
                inverse.push(WorkspaceCommand::SetSplitRatio {
                    group: split.group,
                    ratio_bp: split.ratio_bp,
                });
            }
            (forward, inverse, "ratio")
        }
        2 => {
            let mut candidates: Vec<_> = tabs
                .iter()
                .filter(|tab| tab.members.len() > 1)
                .cloned()
                .collect();
            let count = 1 + rng.below(3);
            let mut forward = Vec::new();
            let mut inverse = Vec::new();
            for _ in 0..count {
                let Some(tab) = pick_remove(rng, &mut candidates) else {
                    break;
                };
                let member_index = rng.below(tab.members.len());
                let panel = tab.members[member_index];
                forward.push(WorkspaceCommand::ClosePanel { panel });
                inverse.push(WorkspaceCommand::ReopenPanel {
                    panel,
                    target: PanelMoveTarget::Tabs {
                        group: tab.group,
                        index: member_index,
                        activate: panel == tab.active,
                    },
                });
            }
            (forward, inverse, "close-reopen")
        }
        3 => {
            let mut candidates: Vec<_> = tabs.iter().map(|tab| tab.group).collect();
            let count = 1 + rng.below(3);
            let mut forward = Vec::new();
            let mut inverse = Vec::new();
            for _ in 0..count {
                let Some(group) = pick_remove(rng, &mut candidates) else {
                    break;
                };
                forward.push(WorkspaceCommand::CollapseGroup { group });
                inverse.push(WorkspaceCommand::ExpandGroup { group });
            }
            (forward, inverse, "collapse-expand")
        }
        _ => {
            let mut by_window = Vec::<(WindowId, GroupId)>::new();
            for window in [WindowId::MAIN, WindowId(1)] {
                if let Some(tab) = tabs.iter().find(|tab| tab.window == window) {
                    by_window.push((window, tab.group));
                }
            }
            let count = 1 + rng.below(by_window.len());
            let mut forward = Vec::new();
            let mut inverse = Vec::new();
            for _ in 0..count {
                let Some((window, group)) = pick_remove(rng, &mut by_window) else {
                    break;
                };
                forward.push(WorkspaceCommand::MaximizeGroup { window, group });
                inverse.push(WorkspaceCommand::RestoreWindow { window });
            }
            (forward, inverse, "maximize-restore")
        }
    }
}

fn run_replay(seed: u64) -> (usize, usize, usize) {
    let (mut workspace, panels) = fixture();
    let initial = workspace.clone();
    let initial_structure = snapshot(&workspace);
    let mut rng = XorShift64::new(seed);
    let mut command_count = 0usize;
    let mut codec_checks = 0usize;
    let mut reset_count = 0usize;

    for cycle in 0..REPLAY_CYCLES {
        let before = snapshot(&workspace);
        let (forward, inverse, family) = related_pair_family(&workspace, &mut rng);
        assert!(!forward.is_empty(), "cycle {cycle}: empty {family} family");
        assert_eq!(forward.len(), inverse.len());
        let mut sequence = forward;
        sequence.extend(inverse.into_iter().rev());
        command_count += sequence.len();
        let batched = cycle % 2 == 1;
        codec_checks += execute_commands(&mut workspace, &panels, sequence, batched, cycle);
        assert_eq!(
            snapshot(&workspace),
            before,
            "cycle {cycle}: inverse family {family} did not restore structure"
        );

        if (cycle + 1) % RESET_INTERVAL == 0 {
            let divergent =
                WorkspaceCommandPlan::single(WorkspaceCommand::ActivateTab { panel: PanelId(4) });
            let mut transaction = workspace.begin_transaction();
            divergent
                .execute(&mut transaction, &panels)
                .expect("divergent activation");
            transaction
                .commit(&mut workspace, &panels)
                .expect("divergent commit");
            assert_ne!(snapshot(&workspace), initial_structure);

            let reset = WorkspaceCommandPlan::single(WorkspaceCommand::ResetToWorkspace {
                workspace: Box::new(initial.clone()),
            });
            let mut transaction = workspace.begin_transaction();
            reset
                .execute(&mut transaction, &panels)
                .unwrap_or_else(|error| panic!("cycle {cycle}: snapshot reset failed: {error}"));
            transaction
                .commit(&mut workspace, &panels)
                .unwrap_or_else(|error| {
                    panic!("cycle {cycle}: snapshot reset commit failed: {error}")
                });
            assert_eq!(snapshot(&workspace), initial_structure);
            assert_codec_roundtrip(&workspace, &panels, cycle, "snapshot-reset");
            codec_checks += 1;
            reset_count += 1;
        }
    }

    assert_eq!(snapshot(&workspace), initial_structure);
    (command_count, codec_checks, reset_count)
}

#[test]
fn ws26_randomized_related_command_replay_roundtrips_and_restores_snapshots() {
    let first = run_replay(0x9350_2600_0001);
    let second = run_replay(0x9350_2600_0002);
    assert_eq!(first.2, REPLAY_CYCLES / RESET_INTERVAL);
    assert_eq!(second.2, REPLAY_CYCLES / RESET_INTERVAL);
    assert!(first.0 >= REPLAY_CYCLES * 2);
    assert!(second.0 >= REPLAY_CYCLES * 2);
    assert!(first.1 >= REPLAY_CYCLES / 2);
    assert!(second.1 >= REPLAY_CYCLES / 2);
    eprintln!(
        "WS26_REPLAY seed_a=0x935026000001 commands_a={} codec_a={} resets_a={} seed_b=0x935026000002 commands_b={} codec_b={} resets_b={}",
        first.0, first.1, first.2, second.0, second.1, second.2
    );
}
