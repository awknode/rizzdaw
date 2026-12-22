use rizz_workspace_model::{
    Axis, FloatingRoot, GroupId, LayoutNode, PanelCatalog, PanelId, PanelSpec, Rect, Size,
    SolveOutcome, SplitGroup, TabGroup, TransactionError, WindowId, Workspace,
    logical_size_from_physical,
};

const ARRANGE: PanelId = PanelId(1);
const NOTES: PanelId = PanelId(2);
const AUTOMATION: PanelId = PanelId(3);
const FORGE: PanelId = PanelId(4);
const MIXER: PanelId = PanelId(5);
const DEVICES: PanelId = PanelId(6);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PolicyTier {
    Compact,
    Standard,
    Expanded,
}

impl PolicyTier {
    fn factor(self) -> f64 {
        match self {
            Self::Compact => 0.75,
            Self::Standard => 1.0,
            Self::Expanded => 1.5,
        }
    }
}

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("test size must be valid")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("test rect must be valid")
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-8,
        "expected {expected}, got {actual}"
    );
}

fn assert_size_close(actual: Size, expected_width: f64, expected_height: f64) {
    assert_close(actual.width(), expected_width);
    assert_close(actual.height(), expected_height);
}

fn spec(id: PanelId, kind: &str, width: f64, height: f64, tier: PolicyTier) -> PanelSpec {
    PanelSpec {
        id,
        kind: kind.to_owned(),
        min_size: size(width * tier.factor(), height * tier.factor()),
    }
}

fn catalog(tier: PolicyTier) -> PanelCatalog {
    PanelCatalog::new(vec![
        spec(ARRANGE, "arrange", 960.0, 300.0, tier),
        spec(NOTES, "notes", 720.0, 420.0, tier),
        spec(AUTOMATION, "automation", 680.0, 360.0, tier),
        spec(FORGE, "forge", 640.0, 480.0, tier),
        spec(MIXER, "mixer", 360.0, 240.0, tier),
        spec(DEVICES, "devices", 400.0, 260.0, tier),
    ])
    .expect("tier catalog")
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

fn workspace() -> Workspace {
    let arrange = tabs(10, &[ARRANGE], ARRANGE);
    let notes_and_automation = tabs(12, &[NOTES, AUTOMATION], NOTES);
    let forge = tabs(13, &[FORGE], FORGE);
    let bottom = split(11, Axis::Horizontal, 5_000, notes_and_automation, forge);
    let main = split(9, Axis::Vertical, 3_500, arrange, bottom);

    let mixer = tabs(21, &[MIXER], MIXER);
    let devices = tabs(22, &[DEVICES], DEVICES);
    let floating_split = split(20, Axis::Horizontal, 4_500, mixer, devices);
    Workspace::new(
        main,
        vec![FloatingRoot {
            window: WindowId(1),
            rect: rect(64.0, 72.0, 900.0, 400.0),
            root: floating_split,
        }],
    )
}

fn assert_rect(actual: Rect, x: f64, y: f64, width: f64, height: f64) {
    assert_close(actual.x(), x);
    assert_close(actual.y(), y);
    assert_close(actual.width(), width);
    assert_close(actual.height(), height);
}

#[test]
fn ws07_three_tier_minima_corpus_has_exact_aggregate_requirements() {
    let workspace = workspace();
    let expected = [
        (PolicyTier::Compact, 1020.0, 585.0, 570.0, 195.0),
        (PolicyTier::Standard, 1360.0, 780.0, 760.0, 260.0),
        (PolicyTier::Expanded, 2040.0, 1170.0, 1140.0, 390.0),
    ];

    for (tier, main_width, main_height, float_width, float_height) in expected {
        let metrics = workspace
            .validate(&catalog(tier))
            .expect("tier fixture validates");
        assert_size_close(metrics.main_minimum, main_width, main_height);
        assert_size_close(
            metrics
                .floating_minimums
                .get(&WindowId(1))
                .copied()
                .expect("float minimum"),
            float_width,
            float_height,
        );
        assert_eq!(metrics.panel_count, 6);
        assert_eq!(metrics.max_depth, 3);
    }
}

#[test]
fn ws07_scale_matrix_outcomes_are_explicit_for_each_policy_tier() {
    #[derive(Debug)]
    enum Expected {
        Solved,
        MainInsufficient(f64, f64, f64, f64),
        FloatInsufficient(f64, f64, f64, f64),
    }

    let workspace = workspace();
    let rows = [
        (PolicyTier::Compact, 1920.0, 100.0, Expected::Solved),
        (PolicyTier::Compact, 1920.0, 125.0, Expected::Solved),
        (PolicyTier::Compact, 1920.0, 150.0, Expected::Solved),
        (PolicyTier::Standard, 1920.0, 100.0, Expected::Solved),
        (PolicyTier::Standard, 1920.0, 125.0, Expected::Solved),
        (
            PolicyTier::Standard,
            1920.0,
            150.0,
            Expected::MainInsufficient(1360.0, 780.0, 1280.0, 720.0),
        ),
        (
            PolicyTier::Expanded,
            2560.0,
            100.0,
            Expected::FloatInsufficient(1140.0, 390.0, 900.0, 400.0),
        ),
        (
            PolicyTier::Expanded,
            2560.0,
            125.0,
            Expected::MainInsufficient(2040.0, 1170.0, 2048.0, 1152.0),
        ),
        (
            PolicyTier::Expanded,
            1920.0,
            100.0,
            Expected::MainInsufficient(2040.0, 1170.0, 1920.0, 1080.0),
        ),
    ];

    for (tier, physical_width, scale_percent, expected) in rows {
        let logical =
            logical_size_from_physical(physical_width, physical_width * 9.0 / 16.0, scale_percent)
                .expect("matrix logical size");
        let outcome = workspace
            .solve(
                &catalog(tier),
                rect(0.0, 0.0, logical.width(), logical.height()),
            )
            .expect("tier fixture validates");
        match (expected, outcome) {
            (Expected::Solved, SolveOutcome::Solved(_)) => {}
            (
                Expected::MainInsufficient(required_w, required_h, available_w, available_h),
                SolveOutcome::InsufficientSpace(failure),
            ) => {
                assert_eq!(failure.window, WindowId::MAIN);
                assert_size_close(failure.required, required_w, required_h);
                assert_size_close(failure.available, available_w, available_h);
            }
            (
                Expected::FloatInsufficient(required_w, required_h, available_w, available_h),
                SolveOutcome::InsufficientSpace(failure),
            ) => {
                assert_eq!(failure.window, WindowId(1));
                assert_size_close(failure.required, required_w, required_h);
                assert_size_close(failure.available, available_w, available_h);
            }
            (expected, outcome) => panic!(
                "unexpected outcome for {tier:?} at {physical_width} physical width {scale_percent}%: expected {expected:?}, got {outcome:?}"
            ),
        }
    }
}

#[test]
fn ws07_compact_exact_boundary_uses_nested_minima_not_ratios() {
    let workspace = workspace();
    let panels = catalog(PolicyTier::Compact);
    let outcome = workspace
        .solve(&panels, rect(0.0, 0.0, 1020.0, 585.0))
        .expect("compact fixture validates");
    let SolveOutcome::Solved(solution) = outcome else {
        panic!("compact exact boundary must solve: {outcome:?}")
    };

    assert_rect(
        solution.panel_rect(ARRANGE).expect("arrange").rect,
        0.0,
        0.0,
        1020.0,
        225.0,
    );
    assert_rect(
        solution.panel_rect(NOTES).expect("notes").rect,
        0.0,
        225.0,
        540.0,
        360.0,
    );
    assert_rect(
        solution.panel_rect(AUTOMATION).expect("automation").rect,
        0.0,
        225.0,
        540.0,
        360.0,
    );
    assert_rect(
        solution.panel_rect(FORGE).expect("forge").rect,
        540.0,
        225.0,
        480.0,
        360.0,
    );
}

#[test]
fn ws07_ratio_activation_preview_cancel_and_stale_commit_keep_revision_contract() {
    let mut workspace = workspace();
    let panels = catalog(PolicyTier::Standard);
    assert_eq!(workspace.revision(), 0);

    let mut transaction = workspace.begin_transaction();
    transaction
        .activate_tab(&panels, AUTOMATION)
        .expect("activate automation");
    transaction
        .set_split_ratio(&panels, GroupId(11), 6_000)
        .expect("resize bottom split");
    let preview_revision = transaction
        .preview(&panels, rect(0.0, 0.0, 1920.0, 1080.0))
        .expect("preview")
        .base_revision;
    assert_eq!(preview_revision, 0);
    assert_eq!(workspace.revision(), 0);
    assert_eq!(transaction.cancel(), 0);
    assert_eq!(workspace.revision(), 0);
    assert_eq!(
        workspace
            .solve(&panels, rect(0.0, 0.0, 1920.0, 1080.0))
            .expect("valid after cancel"),
        workspace
            .solve(&panels, rect(0.0, 0.0, 1920.0, 1080.0))
            .expect("repeat solve")
    );

    let mut first = workspace.begin_transaction();
    first
        .activate_tab(&panels, AUTOMATION)
        .expect("activate automation");
    let stale = workspace.begin_transaction();
    assert_eq!(first.commit(&mut workspace, &panels).expect("commit"), 1);
    assert_eq!(workspace.revision(), 1);
    assert_eq!(
        stale.commit(&mut workspace, &panels).unwrap_err(),
        TransactionError::StaleRevision {
            expected: 0,
            actual: 1
        }
    );
}

#[test]
fn ws07_equal_revision_wrong_document_commit_is_rejected_without_mutation() {
    let source = workspace();
    let panels = catalog(PolicyTier::Standard);
    let mut wrong_target = Workspace::new(tabs(30, &[ARRANGE], ARRANGE), Vec::new());
    assert_eq!(source.revision(), wrong_target.revision());
    let before = wrong_target.clone();

    let mut transaction = source.begin_transaction();
    transaction
        .activate_tab(&panels, AUTOMATION)
        .expect("stage source activation");
    assert_eq!(
        transaction.commit(&mut wrong_target, &panels).unwrap_err(),
        TransactionError::WorkspaceBaseMismatch
    );
    assert_eq!(wrong_target, before);
}
