use std::collections::BTreeSet;

use rizz_workspace_model::{
    Axis, ClosedItem, CodecError, EqualArrangement, FloatingRoot, GroupId, GroupMoveTarget,
    LayoutNode, PanelCatalog, PanelId, PanelMoveTarget, PanelSpec, Rect, RedockPlacement, Size,
    SolveOutcome, SplitGroup, SplitSide, TabGroup, TransactionError, WindowId, Workspace,
    decode_workspace, drop_unavailable_panel_policy, encode_workspace, strict_panel_policy,
};

const MODEL_SEED: u64 = 0x9350_5eed_0001;
const CORRUPTION_SEED: u64 = 0x9350_c077_0002;
const PANELS: [PanelId; 6] = [
    PanelId(1),
    PanelId(2),
    PanelId(3),
    PanelId(4),
    PanelId(5),
    PanelId(6),
];
const ARRANGE: PanelId = PanelId(1);
const NOTES: PanelId = PanelId(2);
const AUTOMATION: PanelId = PanelId(3);
const FORGE: PanelId = PanelId(4);
const MIXER: PanelId = PanelId(5);
const DEVICES: PanelId = PanelId(6);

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
        if upper == 0 {
            0
        } else {
            (self.next() % upper as u64) as usize
        }
    }
}

fn pick<T: Clone>(rng: &mut XorShift64, values: &[T]) -> Option<T> {
    if values.is_empty() {
        None
    } else {
        Some(values[rng.below(values.len())].clone())
    }
}

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("test size must be valid")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("test rect must be valid")
}

fn spec(id: PanelId, kind: &str) -> PanelSpec {
    PanelSpec {
        id,
        kind: kind.to_owned(),
        min_size: size(100.0, 100.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![
        spec(ARRANGE, "arrange"),
        spec(NOTES, "notes"),
        spec(AUTOMATION, "automation"),
        spec(FORGE, "forge"),
        spec(MIXER, "mixer"),
        spec(DEVICES, "devices"),
    ])
    .expect("fixture catalog")
}

fn tabs(id: u64, members: &[PanelId], active: PanelId) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: members.to_vec(),
        active,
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
    let arrange = tabs(10, &[ARRANGE], ARRANGE);
    let notes_and_automation = tabs(12, &[NOTES, AUTOMATION], NOTES);
    let forge = tabs(13, &[FORGE], FORGE);
    let bottom = split(11, Axis::Horizontal, 5_000, notes_and_automation, forge);
    let main = split(9, Axis::Vertical, 3_500, arrange, bottom);
    let floating_split = split(
        20,
        Axis::Horizontal,
        4_500,
        tabs(21, &[MIXER], MIXER),
        tabs(22, &[DEVICES], DEVICES),
    );
    let floating = FloatingRoot {
        window: WindowId(1),
        rect: rect(64.0, 72.0, 900.0, 700.0),
        root: floating_split,
    };
    (Workspace::new(main, vec![floating]), catalog())
}

fn collect_node_facts(
    node: &LayoutNode,
    panels: &mut Vec<PanelId>,
    groups: &mut Vec<GroupId>,
    tab_groups: &mut Vec<(GroupId, usize)>,
    split_groups: &mut Vec<GroupId>,
) {
    groups.push(node.group_id());
    match node {
        LayoutNode::Tabs(group) => {
            panels.extend(group.members.iter().copied());
            tab_groups.push((group.id, group.members.len()));
        }
        LayoutNode::Split(group) => {
            split_groups.push(group.id);
            collect_node_facts(&group.first, panels, groups, tab_groups, split_groups);
            collect_node_facts(&group.second, panels, groups, tab_groups, split_groups);
        }
    }
}

#[derive(Default)]
struct Facts {
    panels: Vec<PanelId>,
    groups: Vec<GroupId>,
    tab_groups: Vec<(GroupId, usize)>,
    split_groups: Vec<GroupId>,
}

fn visible_facts(workspace: &Workspace) -> Facts {
    let mut facts = Facts::default();
    collect_node_facts(
        workspace.main(),
        &mut facts.panels,
        &mut facts.groups,
        &mut facts.tab_groups,
        &mut facts.split_groups,
    );
    for floating in workspace.floats() {
        collect_node_facts(
            &floating.root,
            &mut facts.panels,
            &mut facts.groups,
            &mut facts.tab_groups,
            &mut facts.split_groups,
        );
    }
    facts
}

fn panels_in_node(node: &LayoutNode) -> BTreeSet<PanelId> {
    let mut facts = Facts::default();
    collect_node_facts(
        node,
        &mut facts.panels,
        &mut facts.groups,
        &mut facts.tab_groups,
        &mut facts.split_groups,
    );
    facts.panels.into_iter().collect()
}

fn visible_panel_set(workspace: &Workspace) -> BTreeSet<PanelId> {
    visible_facts(workspace).panels.into_iter().collect()
}

fn closed_panels(workspace: &Workspace) -> BTreeSet<PanelId> {
    let mut panels = BTreeSet::new();
    for item in workspace.closed_items() {
        match item {
            ClosedItem::Panel(panel) => {
                panels.insert(*panel);
            }
            ClosedItem::Group(node) => panels.extend(panels_in_node(node)),
        }
    }
    panels
}

fn standalone_closed_panels(workspace: &Workspace) -> Vec<PanelId> {
    workspace
        .closed_items()
        .iter()
        .filter_map(|item| match item {
            ClosedItem::Panel(panel) => Some(*panel),
            ClosedItem::Group(_) => None,
        })
        .collect()
}

fn closed_groups(workspace: &Workspace) -> Vec<(GroupId, BTreeSet<PanelId>)> {
    workspace
        .closed_items()
        .iter()
        .filter_map(|item| match item {
            ClosedItem::Panel(_) => None,
            ClosedItem::Group(node) => Some((node.group_id(), panels_in_node(node))),
        })
        .collect()
}

fn windows(workspace: &Workspace) -> Vec<WindowId> {
    let mut windows = vec![WindowId::MAIN];
    windows.extend(workspace.floats().iter().map(|floating| floating.window));
    windows
}

fn groups_in_window(workspace: &Workspace, window: WindowId) -> Vec<GroupId> {
    let mut facts = Facts::default();
    if window == WindowId::MAIN {
        collect_node_facts(
            workspace.main(),
            &mut facts.panels,
            &mut facts.groups,
            &mut facts.tab_groups,
            &mut facts.split_groups,
        );
    } else if let Some(floating) = workspace
        .floats()
        .iter()
        .find(|floating| floating.window == window)
    {
        collect_node_facts(
            &floating.root,
            &mut facts.panels,
            &mut facts.groups,
            &mut facts.tab_groups,
            &mut facts.split_groups,
        );
    }
    facts.groups
}

fn terminal_count_in_window(workspace: &Workspace, window: WindowId) -> usize {
    let mut facts = Facts::default();
    if window == WindowId::MAIN {
        collect_node_facts(
            workspace.main(),
            &mut facts.panels,
            &mut facts.groups,
            &mut facts.tab_groups,
            &mut facts.split_groups,
        );
    } else if let Some(floating) = workspace
        .floats()
        .iter()
        .find(|floating| floating.window == window)
    {
        collect_node_facts(
            &floating.root,
            &mut facts.panels,
            &mut facts.groups,
            &mut facts.tab_groups,
            &mut facts.split_groups,
        );
    }
    facts.tab_groups.len()
}

fn unused_window(workspace: &Workspace) -> Option<WindowId> {
    let used = workspace
        .floats()
        .iter()
        .map(|floating| floating.window)
        .collect::<BTreeSet<_>>();
    (1..=8).map(WindowId).find(|window| !used.contains(window))
}

fn random_panel_target(
    rng: &mut XorShift64,
    workspace: &Workspace,
    next_group: &mut u64,
) -> PanelMoveTarget {
    let facts = visible_facts(workspace);
    match rng.below(5) {
        0 | 1 if !facts.tab_groups.is_empty() => {
            let (group, len) = facts.tab_groups[rng.below(facts.tab_groups.len())];
            PanelMoveTarget::Tabs {
                group,
                index: rng.below(len + 1),
                activate: rng.below(2) == 0,
            }
        }
        2 | 3 if !facts.groups.is_empty() => {
            let target_group = facts.groups[rng.below(facts.groups.len())];
            let new_split_group = GroupId(*next_group);
            let new_tab_group = GroupId(*next_group + 1);
            *next_group += 2;
            PanelMoveTarget::BesideGroup {
                target_group,
                new_split_group,
                new_tab_group,
                axis: if rng.below(2) == 0 {
                    Axis::Horizontal
                } else {
                    Axis::Vertical
                },
                ratio_bp: 1 + rng.below(9_998) as u16,
                side: if rng.below(2) == 0 {
                    SplitSide::First
                } else {
                    SplitSide::Second
                },
            }
        }
        _ => {
            let window =
                unused_window(workspace).unwrap_or_else(|| WindowId(1 + rng.below(8) as u64));
            let new_tab_group = GroupId(*next_group);
            *next_group += 1;
            PanelMoveTarget::NewFloatingRoot {
                window,
                rect: rect(20.0, 30.0, 900.0, 700.0),
                new_tab_group,
            }
        }
    }
}

fn random_group_target(
    rng: &mut XorShift64,
    workspace: &Workspace,
    next_group: &mut u64,
) -> GroupMoveTarget {
    let facts = visible_facts(workspace);
    if rng.below(4) == 0 || facts.groups.is_empty() {
        let window = unused_window(workspace).unwrap_or_else(|| WindowId(1 + rng.below(8) as u64));
        GroupMoveTarget::NewFloatingRoot {
            window,
            rect: rect(20.0, 30.0, 900.0, 700.0),
        }
    } else {
        let target_group = facts.groups[rng.below(facts.groups.len())];
        let new_split_group = GroupId(*next_group);
        *next_group += 1;
        GroupMoveTarget::BesideGroup {
            target_group,
            new_split_group,
            axis: if rng.below(2) == 0 {
                Axis::Horizontal
            } else {
                Axis::Vertical
            },
            ratio_bp: 1 + rng.below(9_998) as u16,
            side: if rng.below(2) == 0 {
                SplitSide::First
            } else {
                SplitSide::Second
            },
        }
    }
}

fn assert_model_invariants(
    workspace: &Workspace,
    panels: &PanelCatalog,
    expected_open: &BTreeSet<PanelId>,
    step: usize,
) {
    workspace
        .validate(panels)
        .unwrap_or_else(|error| panic!("step {step}: invalid workspace: {error:?}"));
    let visible = visible_panel_set(workspace);
    assert_eq!(
        &visible, expected_open,
        "step {step}: independent open-panel inventory mismatch"
    );
    let closed = closed_panels(workspace);
    assert!(
        visible.is_disjoint(&closed),
        "step {step}: panel is simultaneously visible and closed"
    );
    assert_eq!(
        visible.union(&closed).copied().collect::<BTreeSet<_>>(),
        PANELS.into_iter().collect::<BTreeSet<_>>(),
        "step {step}: bounded ownership inventory changed"
    );
    assert!(visible.len() + closed.len() == PANELS.len());
    let solved = workspace
        .solve(panels, rect(0.0, 0.0, 2_400.0, 1_600.0))
        .expect("step solve validation");
    if let SolveOutcome::InsufficientSpace(failure) = solved {
        panic!("step {step}: generous fixture unexpectedly compact: {failure:?}");
    }
}

#[test]
fn ws05_seeded_random_operation_model_preserves_inventory_and_invariants() {
    let (mut workspace, panels) = fixture();
    let mut rng = XorShift64::new(MODEL_SEED);
    let mut expected_open = visible_panel_set(&workspace);
    assert_eq!(expected_open, PANELS.into_iter().collect());
    let mut next_group = 1_000u64;
    let mut successes = [0usize; 15];

    for step in 0..512 {
        let op = rng.below(15);
        let mut inventory_delta: Option<(BTreeSet<PanelId>, bool)> = None;
        let mut transaction = workspace.begin_transaction();
        let result = match op {
            0 => {
                let facts = visible_facts(&workspace);
                let Some(panel) = pick(&mut rng, &facts.panels) else {
                    continue;
                };
                let target = random_panel_target(&mut rng, &workspace, &mut next_group);
                transaction.move_panel(&panels, panel, target)
            }
            1 => {
                let facts = visible_facts(&workspace);
                let Some(group) = pick(&mut rng, &facts.groups) else {
                    continue;
                };
                let target = random_group_target(&mut rng, &workspace, &mut next_group);
                transaction.move_group(&panels, group, target)
            }
            2 => {
                let facts = visible_facts(&workspace);
                let Some(panel) = pick(&mut rng, &facts.panels) else {
                    continue;
                };
                inventory_delta = Some((BTreeSet::from([panel]), false));
                transaction.close_panel(&panels, panel)
            }
            3 => {
                let closed = standalone_closed_panels(&workspace);
                let Some(panel) = pick(&mut rng, &closed) else {
                    continue;
                };
                let target = random_panel_target(&mut rng, &workspace, &mut next_group);
                inventory_delta = Some((BTreeSet::from([panel]), true));
                transaction.reopen_panel(&panels, panel, target)
            }
            4 => {
                let facts = visible_facts(&workspace);
                let Some(group) = pick(&mut rng, &facts.groups) else {
                    continue;
                };
                let group_panels = find_group_node_for_test(&workspace, group)
                    .map(panels_in_node)
                    .unwrap_or_default();
                inventory_delta = Some((group_panels, false));
                transaction.close_group(&panels, group)
            }
            5 => {
                let closed = closed_groups(&workspace);
                let Some((group, group_panels)) = pick(&mut rng, &closed) else {
                    continue;
                };
                let target = random_group_target(&mut rng, &workspace, &mut next_group);
                inventory_delta = Some((group_panels, true));
                transaction.reopen_group(&panels, group, target)
            }
            6 => {
                let facts = visible_facts(&workspace);
                if workspace.collapsed_groups().is_empty() || rng.below(2) == 0 {
                    let Some(group) = pick(&mut rng, &facts.groups) else {
                        continue;
                    };
                    transaction.collapse_group(&panels, group)
                } else {
                    let collapsed = workspace
                        .collapsed_groups()
                        .iter()
                        .copied()
                        .collect::<Vec<_>>();
                    let Some(group) = pick(&mut rng, &collapsed) else {
                        continue;
                    };
                    transaction.expand_group(&panels, group)
                }
            }
            7 => {
                let window = pick(&mut rng, &windows(&workspace)).expect("main window");
                if workspace.maximized_groups().contains_key(&window) {
                    transaction.restore_window(&panels, window)
                } else {
                    let groups = groups_in_window(&workspace, window);
                    let Some(group) = pick(&mut rng, &groups) else {
                        continue;
                    };
                    transaction.maximize_group(&panels, window, group)
                }
            }
            8 => {
                if workspace.floats().is_empty() {
                    continue;
                }
                if rng.below(2) == 0 {
                    let floating = workspace.floats()[rng.below(workspace.floats().len())].window;
                    let groups = groups_in_window(&workspace, WindowId::MAIN);
                    let Some(target_group) = pick(&mut rng, &groups) else {
                        continue;
                    };
                    let placement = RedockPlacement {
                        target_group,
                        new_split_group: GroupId(next_group),
                        axis: if rng.below(2) == 0 {
                            Axis::Horizontal
                        } else {
                            Axis::Vertical
                        },
                        ratio_bp: 1 + rng.below(9_998) as u16,
                        side: if rng.below(2) == 0 {
                            SplitSide::First
                        } else {
                            SplitSide::Second
                        },
                    };
                    next_group += 1;
                    transaction.redock_window(&panels, floating, placement)
                } else {
                    transaction.gather_floats(
                        &panels,
                        rect(50.0, 60.0, 1_600.0, 900.0),
                        match rng.below(3) {
                            0 => EqualArrangement::Horizontal,
                            1 => EqualArrangement::Vertical,
                            _ => EqualArrangement::Grid2x2,
                        },
                    )
                }
            }
            9 => {
                let window = pick(&mut rng, &windows(&workspace)).expect("main window");
                let terminals = terminal_count_in_window(&workspace, window);
                if terminals < 2 {
                    continue;
                }
                let arrangement = if terminals == 4 && rng.below(3) == 0 {
                    EqualArrangement::Grid2x2
                } else if rng.below(2) == 0 {
                    EqualArrangement::Horizontal
                } else {
                    EqualArrangement::Vertical
                };
                let ids = (0..terminals - 1)
                    .map(|index| GroupId(next_group + index as u64))
                    .collect::<Vec<_>>();
                next_group += (terminals - 1) as u64;
                transaction.arrange_window(&panels, window, arrangement, &ids)
            }
            10 => {
                let facts = visible_facts(&workspace);
                let Some(panel) = pick(&mut rng, &facts.panels) else {
                    continue;
                };
                transaction.activate_tab(&panels, panel)
            }
            11 => {
                let facts = visible_facts(&workspace);
                let Some(group) = pick(&mut rng, &facts.split_groups) else {
                    continue;
                };
                transaction.set_split_ratio(&panels, group, 1 + rng.below(9_998) as u16)
            }
            12 => {
                let bytes = encode_workspace(&workspace, &panels).expect("model encode");
                let decoded = decode_workspace(&bytes, &panels, &strict_panel_policy)
                    .expect("model strict decode");
                assert_eq!(
                    decoded.workspace, workspace,
                    "step {step}: codec roundtrip changed state"
                );
                Ok(())
            }
            13 => {
                // Deliberately invalid stale/duplicate/self targets are useful model inputs:
                // they must fail without altering the staged or committed inventory.
                let facts = visible_facts(&workspace);
                let Some(group) = pick(&mut rng, &facts.groups) else {
                    continue;
                };
                let target = GroupMoveTarget::BesideGroup {
                    target_group: group,
                    new_split_group: GroupId(next_group),
                    axis: Axis::Horizontal,
                    ratio_bp: 5_000,
                    side: SplitSide::First,
                };
                next_group += 1;
                transaction.move_group(&panels, group, target)
            }
            _ => {
                let stale = PanelId(9_999);
                transaction.close_panel(&panels, stale)
            }
        };

        if result.is_ok() {
            transaction
                .commit(&mut workspace, &panels)
                .unwrap_or_else(|error| panic!("step {step} op {op}: commit failed: {error:?}"));
            successes[op] += 1;
            if let Some((changed, open)) = inventory_delta {
                if open {
                    expected_open.extend(changed);
                } else {
                    for panel in changed {
                        expected_open.remove(&panel);
                    }
                }
            }
        }
        assert_model_invariants(&workspace, &panels, &expected_open, step);
    }

    assert!(
        successes[0] > 10,
        "seed {MODEL_SEED:x}: too few panel moves: {successes:?}"
    );
    assert!(
        successes[2] > 0,
        "seed {MODEL_SEED:x}: no successful close: {successes:?}"
    );
    assert!(
        successes[6] > 0,
        "seed {MODEL_SEED:x}: no collapse/expand: {successes:?}"
    );
    assert!(
        successes[7] > 0,
        "seed {MODEL_SEED:x}: no maximize/restore: {successes:?}"
    );
    assert!(
        successes[10] > 10,
        "seed {MODEL_SEED:x}: no tab activation: {successes:?}"
    );
    assert!(
        successes[11] > 5,
        "seed {MODEL_SEED:x}: no split resize: {successes:?}"
    );
    eprintln!("WS05_MODEL_SEED={MODEL_SEED:#x} successes={successes:?}");
}

fn find_group_node_for_test(workspace: &Workspace, group: GroupId) -> Option<&LayoutNode> {
    fn find(node: &LayoutNode, group: GroupId) -> Option<&LayoutNode> {
        if node.group_id() == group {
            return Some(node);
        }
        match node {
            LayoutNode::Tabs(_) => None,
            LayoutNode::Split(split) => {
                find(&split.first, group).or_else(|| find(&split.second, group))
            }
        }
    }
    find(workspace.main(), group).or_else(|| {
        workspace
            .floats()
            .iter()
            .find_map(|floating| find(&floating.root, group))
    })
}

fn nested_split_json(depth: usize) -> serde_json::Value {
    let mut node = serde_json::json!({
        "node": "tabs",
        "group": 1,
        "members": [1],
        "active": 1
    });
    for index in 0..depth {
        node = serde_json::json!({
            "node": "split",
            "group": 100 + index,
            "axis": "horizontal",
            "ratio_bp": 5000,
            "first": node,
            "second": {
                "node": "tabs",
                "group": 10_000 + index,
                "members": [1],
                "active": 1
            }
        });
    }
    node
}

fn workspace_json_with_main(main: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "format": "rizz-workspace-model",
        "version": 1,
        "revision": 0,
        "panels": [{ "panel": 1, "kind": "arrange" }],
        "main": main,
        "floats": [],
        "closed": [],
        "collapsed": [],
        "maximized": []
    }))
    .expect("json")
}

#[test]
fn ws05_corrupted_codec_inputs_fail_explicitly_without_panics() {
    let (workspace, panels) = fixture();
    let bytes = encode_workspace(&workspace, &panels).expect("encode");
    let mut rng = XorShift64::new(CORRUPTION_SEED);

    for index in 0..256 {
        let mut corrupted = bytes.clone();
        match rng.below(3) {
            0 => {
                let keep = 1 + rng.below(corrupted.len().saturating_sub(1));
                corrupted.truncate(keep);
            }
            1 => {
                let position = rng.below(corrupted.len());
                corrupted[position] ^= 1 << rng.below(8);
            }
            _ => {
                let position = rng.below(corrupted.len());
                corrupted[position] = b'0' + (rng.below(10) as u8);
            }
        }
        let outcome = decode_workspace(&corrupted, &panels, &strict_panel_policy);
        if let Ok(decoded) = outcome {
            decoded.workspace.validate(&panels).unwrap_or_else(|error| {
                panic!("corrupt case {index}: invalid accepted workspace: {error:?}")
            });
        }
    }

    let deep = workspace_json_with_main(nested_split_json(96));
    assert!(matches!(
        decode_workspace(&deep, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::Malformed { .. } | CodecError::Validation(_)
    ));
}

#[test]
fn ws05_structured_corruption_has_precise_bounded_errors() {
    let (workspace, panels) = fixture();
    let bytes = encode_workspace(&workspace, &panels).expect("encode");
    let source: serde_json::Value = serde_json::from_slice(&bytes).expect("json");

    let mut duplicate_binding = source.clone();
    let first_binding = duplicate_binding["panels"][0].clone();
    duplicate_binding["panels"]
        .as_array_mut()
        .expect("bindings")
        .push(first_binding);
    let duplicate_binding = serde_json::to_vec(&duplicate_binding).expect("json");
    assert_eq!(
        decode_workspace(&duplicate_binding, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::DuplicatePanelBinding { panel: ARRANGE }
    );

    let mut missing_binding = source.clone();
    missing_binding["panels"]
        .as_array_mut()
        .expect("bindings")
        .remove(0);
    let missing_binding = serde_json::to_vec(&missing_binding).expect("json");
    assert_eq!(
        decode_workspace(&missing_binding, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::MissingPanelBinding { panel: ARRANGE }
    );

    let mut duplicate_collapsed = source.clone();
    duplicate_collapsed["collapsed"] = serde_json::json!([9, 9]);
    let duplicate_collapsed = serde_json::to_vec(&duplicate_collapsed).expect("json");
    assert_eq!(
        decode_workspace(&duplicate_collapsed, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::DuplicateCodecEntry { field: "collapsed" }
    );

    let mut duplicate_maximized = source.clone();
    duplicate_maximized["maximized"] = serde_json::json!([
        { "window": 0, "group": 9 },
        { "window": 0, "group": 10 }
    ]);
    let duplicate_maximized = serde_json::to_vec(&duplicate_maximized).expect("json");
    assert_eq!(
        decode_workspace(&duplicate_maximized, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::DuplicateCodecEntry { field: "maximized" }
    );

    let mut overflowing_rect = source.clone();
    overflowing_rect["floats"][0]["rect"]["x"] = serde_json::json!(1.0e308);
    overflowing_rect["floats"][0]["rect"]["width"] = serde_json::json!(1.0e308);
    let overflowing_rect = serde_json::to_vec(&overflowing_rect).expect("json");
    assert!(matches!(
        decode_workspace(&overflowing_rect, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::Geometry(_)
    ));

    let mut duplicate_groups = source.clone();
    duplicate_groups["main"]["second"]["group"] = serde_json::json!(9);
    let duplicate_groups = serde_json::to_vec(&duplicate_groups).expect("json");
    assert!(matches!(
        decode_workspace(&duplicate_groups, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::Validation(_)
    ));

    let mut excessive_depth = source.clone();
    excessive_depth["main"] = nested_split_json(9);
    let excessive_depth = serde_json::to_vec(&excessive_depth).expect("json");
    assert!(matches!(
        decode_workspace(&excessive_depth, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::Validation(_)
    ));

    let mut excessive_floats = source.clone();
    let float = excessive_floats["floats"][0].clone();
    for _ in 0..8 {
        excessive_floats["floats"]
            .as_array_mut()
            .expect("floats")
            .push(float.clone());
    }
    let excessive_floats = serde_json::to_vec(&excessive_floats).expect("json");
    assert!(matches!(
        decode_workspace(&excessive_floats, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::Validation(_)
    ));
}

#[test]
fn ws05_drop_policy_repair_is_deterministic_for_seeded_missing_providers() {
    let (workspace, _) = fixture();
    let full_catalog = catalog();
    let bytes = encode_workspace(&workspace, &full_catalog).expect("encode");
    let without_devices = PanelCatalog::new(
        full_catalog
            .iter()
            .filter(|(_, spec)| spec.id != DEVICES)
            .map(|(_, spec)| spec.clone()),
    )
    .expect("catalog");

    let first = decode_workspace(&bytes, &without_devices, &drop_unavailable_panel_policy)
        .expect("first repair");
    let second = decode_workspace(&bytes, &without_devices, &drop_unavailable_panel_policy)
        .expect("second repair");
    assert_eq!(first, second);
    assert_eq!(first.report.dropped_panels, vec![DEVICES]);
    first
        .workspace
        .validate(&without_devices)
        .expect("repaired workspace validates");
}

#[test]
fn ws05_activation_resize_stale_revision_and_invalid_targets_are_explicit() {
    let (mut workspace, panels) = fixture();
    let mut activate = workspace.begin_transaction();
    activate
        .activate_tab(&panels, AUTOMATION)
        .expect("stage activation");
    activate
        .commit(&mut workspace, &panels)
        .expect("commit activation");

    let mut resize = workspace.begin_transaction();
    resize
        .set_split_ratio(&panels, GroupId(11), 6_250)
        .expect("stage resize");
    resize
        .commit(&mut workspace, &panels)
        .expect("commit resize");
    assert_eq!(workspace.revision(), 2);

    let mut stale = workspace.begin_transaction();
    let mut competing = workspace.begin_transaction();
    competing
        .activate_tab(&panels, NOTES)
        .expect("stage competing");
    competing
        .commit(&mut workspace, &panels)
        .expect("commit competing");
    stale
        .activate_tab(&panels, AUTOMATION)
        .expect("stage stale");
    assert_eq!(
        stale.commit(&mut workspace, &panels),
        Err(TransactionError::StaleRevision {
            expected: 2,
            actual: 3
        })
    );

    let mut invalid = workspace.begin_transaction();
    assert!(matches!(
        invalid.set_split_ratio(&panels, GroupId(12), 5_000),
        Err(TransactionError::TargetNotSplitGroup { .. })
    ));
    assert!(matches!(
        invalid.close_panel(&panels, PanelId(9_999)),
        Err(TransactionError::UnknownPanel { .. })
    ));
}
