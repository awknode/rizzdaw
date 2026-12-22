use std::collections::BTreeSet;

use rizz_workspace_model::{
    Axis, FloatingRoot, GroupId, LayoutNode, PanelCatalog, PanelId, PanelMoveTarget, PanelSpec,
    Rect, Size, SolveOutcome, SplitGroup, TabGroup, TransactionError, ValidationError, WindowId,
    Workspace,
};

const WS08_PROPERTY_SEED: u64 = 0x9350_c0c0_0008;
const ARRANGE: PanelId = PanelId(1);
const NOTES: PanelId = PanelId(2);
const AUTOMATION: PanelId = PanelId(3);
const FORGE: PanelId = PanelId(4);
const MIXER: PanelId = PanelId(5);
const DEVICES: PanelId = PanelId(6);
const PANELS: [PanelId; 6] = [ARRANGE, NOTES, AUTOMATION, FORGE, MIXER, DEVICES];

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

fn replacement_workspace(variant: usize) -> Workspace {
    let automation_active = variant != 1;
    let active_note = if automation_active { AUTOMATION } else { NOTES };
    let notes_and_automation = tabs(12, &[NOTES, AUTOMATION], active_note);
    let forge = tabs(13, &[FORGE], FORGE);
    let bottom = if variant == 1 {
        split(11, Axis::Horizontal, 4_200, forge, notes_and_automation)
    } else {
        split(
            11,
            Axis::Horizontal,
            if variant == 2 { 6_500 } else { 5_000 },
            notes_and_automation,
            forge,
        )
    };
    let main = split(
        9,
        Axis::Vertical,
        if variant == 2 { 2_500 } else { 3_500 },
        tabs(10, &[ARRANGE], ARRANGE),
        bottom,
    );
    let floating_split = split(
        20,
        Axis::Horizontal,
        if variant == 2 { 5_500 } else { 4_500 },
        tabs(21, &[MIXER], MIXER),
        tabs(22, &[DEVICES], DEVICES),
    );
    Workspace::new(
        main,
        vec![FloatingRoot {
            window: WindowId(1),
            rect: rect(64.0, 72.0, 900.0, 700.0),
            root: floating_split,
        }],
    )
}

fn collect_panels(node: &LayoutNode, panels: &mut BTreeSet<PanelId>) {
    match node {
        LayoutNode::Tabs(group) => panels.extend(group.members.iter().copied()),
        LayoutNode::Split(group) => {
            collect_panels(&group.first, panels);
            collect_panels(&group.second, panels);
        }
    }
}

fn workspace_panels(workspace: &Workspace) -> BTreeSet<PanelId> {
    let mut panels = BTreeSet::new();
    collect_panels(workspace.main(), &mut panels);
    for floating in workspace.floats() {
        collect_panels(&floating.root, &mut panels);
    }
    panels
}

fn assert_valid_fixture(workspace: &Workspace, panels: &PanelCatalog) {
    workspace.validate(panels).expect("workspace remains valid");
    let outcome = workspace
        .solve(panels, rect(0.0, 0.0, 2_000.0, 1_200.0))
        .expect("workspace solves without validation failure");
    assert!(
        matches!(outcome, SolveOutcome::Solved(_)),
        "workspace must solve at the property viewport: {outcome:?}"
    );
    assert_eq!(workspace_panels(workspace), PANELS.into_iter().collect());
}

fn stage_drag(
    transaction: &mut rizz_workspace_model::WorkspaceTransaction,
    panels: &PanelCatalog,
    rng: &mut XorShift64,
    cycle: usize,
) {
    match rng.below(4) {
        0 => transaction
            .activate_tab(panels, AUTOMATION)
            .unwrap_or_else(|error| panic!("cycle {cycle}: activate automation failed: {error}")),
        1 => transaction
            .activate_tab(panels, NOTES)
            .unwrap_or_else(|error| panic!("cycle {cycle}: activate notes failed: {error}")),
        2 => transaction
            .set_split_ratio(
                panels,
                GroupId(11),
                2_000 + u16::try_from(rng.below(6_001)).expect("bounded ratio"),
            )
            .unwrap_or_else(|error| panic!("cycle {cycle}: split resize failed: {error}")),
        _ => transaction
            .move_panel(
                panels,
                AUTOMATION,
                PanelMoveTarget::Tabs {
                    group: GroupId(12),
                    index: rng.below(2),
                    activate: rng.below(2) == 0,
                },
            )
            .unwrap_or_else(|error| panic!("cycle {cycle}: tab drag failed: {error}")),
    }
}

#[test]
fn ws08_replacement_transaction_previews_and_commits_revision_checked_snapshot() {
    let mut workspace = replacement_workspace(0);
    let panels = catalog();
    let replacement = replacement_workspace(1);
    assert_ne!(workspace.main(), replacement.main());
    assert_eq!(workspace.revision(), 0);

    let mut transaction = workspace.begin_transaction();
    transaction
        .replace_workspace(&panels, replacement.clone())
        .expect("stage replacement");
    let preview = transaction
        .preview(&panels, rect(0.0, 0.0, 2_000.0, 1_200.0))
        .expect("replacement preview");
    assert_eq!(preview.base_revision, 0);
    assert!(matches!(preview.outcome, SolveOutcome::Solved(_)));
    assert_eq!(workspace.revision(), 0);
    assert_ne!(workspace.main(), replacement.main());

    assert_eq!(
        transaction.commit(&mut workspace, &panels).expect("commit"),
        1
    );
    assert_eq!(workspace.revision(), 1);
    assert_eq!(workspace.main(), replacement.main());
    assert_eq!(workspace.floats(), replacement.floats());
}

#[test]
fn ws08_invalid_replacement_is_atomic_before_staging() {
    let workspace = replacement_workspace(0);
    let panels = catalog();
    let mut invalid = replacement_workspace(1);
    invalid = Workspace::new(
        split(
            90,
            Axis::Horizontal,
            0,
            invalid.main().clone(),
            tabs(91, &[ARRANGE], ARRANGE),
        ),
        invalid.floats().to_vec(),
    );
    let mut transaction = workspace.begin_transaction();
    let staged_before = transaction.staged_workspace().clone();
    assert_eq!(
        transaction.replace_workspace(&panels, invalid).unwrap_err(),
        TransactionError::Validation(ValidationError::InvalidSplitRatio {
            group: GroupId(90),
            ratio_bp: 0
        })
    );
    assert_eq!(transaction.staged_workspace(), &staged_before);
}

#[test]
fn ws08_seeded_concurrent_replacement_and_stale_drag_property() {
    let mut workspace = replacement_workspace(0);
    let panels = catalog();
    let mut rng = XorShift64::new(WS08_PROPERTY_SEED);
    let mut replacement_commits = 0usize;
    let mut drag_commits = 0usize;
    let mut stale_losers = 0usize;
    let mut cancelled_losers = 0usize;

    for cycle in 0..128 {
        let base_revision = workspace.revision();
        let mut drag = workspace.begin_transaction();
        stage_drag(&mut drag, &panels, &mut rng, cycle);
        let mut drag = Some(drag);

        let replacement = replacement_workspace(rng.below(3));
        let mut replacement_transaction = workspace.begin_transaction();
        replacement_transaction
            .replace_workspace(&panels, replacement)
            .unwrap_or_else(|error| panic!("cycle {cycle}: replacement failed: {error}"));
        let mut replacement_transaction = Some(replacement_transaction);

        let replacement_first = rng.below(2) == 0;
        let (first_name, first_result) = if replacement_first {
            (
                "replacement",
                replacement_transaction
                    .take()
                    .expect("replacement transaction")
                    .commit(&mut workspace, &panels),
            )
        } else {
            (
                "drag",
                drag.take()
                    .expect("drag transaction")
                    .commit(&mut workspace, &panels),
            )
        };
        let committed_revision = first_result
            .unwrap_or_else(|error| panic!("cycle {cycle}: {first_name} commit failed: {error}"));
        assert_eq!(committed_revision, base_revision + 1);
        if replacement_first {
            replacement_commits += 1;
        } else {
            drag_commits += 1;
        }
        let after_winner = workspace.clone();

        let loser_cancelled = rng.below(4) == 0;
        if replacement_first {
            let drag = drag.take().expect("losing drag transaction");
            if loser_cancelled {
                assert_eq!(drag.cancel(), base_revision);
                cancelled_losers += 1;
            } else {
                assert_eq!(
                    drag.commit(&mut workspace, &panels).unwrap_err(),
                    TransactionError::StaleRevision {
                        expected: base_revision,
                        actual: committed_revision,
                    }
                );
                stale_losers += 1;
            }
        } else {
            let replacement_transaction = replacement_transaction
                .take()
                .expect("losing replacement transaction");
            if loser_cancelled {
                assert_eq!(replacement_transaction.cancel(), base_revision);
                cancelled_losers += 1;
            } else {
                assert_eq!(
                    replacement_transaction
                        .commit(&mut workspace, &panels)
                        .unwrap_err(),
                    TransactionError::StaleRevision {
                        expected: base_revision,
                        actual: committed_revision,
                    }
                );
                stale_losers += 1;
            }
        }

        assert_eq!(workspace, after_winner);
        assert_eq!(workspace.revision(), committed_revision);
        assert_valid_fixture(&workspace, &panels);
    }

    assert_eq!(workspace.revision(), 128);
    assert_eq!(replacement_commits + drag_commits, 128);
    assert!(replacement_commits > 0);
    assert!(drag_commits > 0);
    assert_eq!(replacement_commits, 56);
    assert_eq!(drag_commits, 72);
    assert_eq!(stale_losers, 97);
    assert_eq!(cancelled_losers, 31);
}
