use std::time::{Duration, Instant};

use rizz_workspace_model::{
    Axis, FloatingRoot, GroupId, GroupMoveTarget, LayoutNode, PanelCatalog, PanelId, PanelSpec,
    Rect, Size, SolveOutcome, SplitGroup, SplitSide, TabGroup, WindowId, Workspace,
};

const WS09_MOVE_SEED: u64 = 0x9350_0009_0009;
const MOVE_CYCLES: usize = 1_000;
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

    fn below(&mut self, upper: u64) -> u64 {
        self.next() % upper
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

fn assert_solved_geometry(workspace: &Workspace, panels: &PanelCatalog) {
    let outcome = workspace
        .solve(panels, rect(0.0, 0.0, 1_920.0, 1_080.0))
        .expect("fixture validates");
    let SolveOutcome::Solved(solution) = outcome else {
        panic!("move fixture unexpectedly insufficient: {outcome:?}")
    };
    assert_eq!(solution.panels.len(), 6);
    assert_eq!(solution.splitters.len(), 3);
    for panel in &solution.panels {
        assert!(panel.rect.width() >= 100.0);
        assert!(panel.rect.height() >= 100.0);
    }
}

#[test]
fn ws09_one_thousand_group_moves_preserve_geometry_and_return_exact_tree() {
    let (mut workspace, panels) = fixture();
    let initial_main = workspace.main().clone();
    let initial_floats = workspace.floats().to_vec();
    let mut rng = XorShift64::new(WS09_MOVE_SEED);
    let mut move_time = Duration::ZERO;
    let mut solve_time = Duration::ZERO;
    let mut max_move_time = Duration::ZERO;
    let mut max_solve_time = Duration::ZERO;

    for cycle in 0..MOVE_CYCLES {
        let moving_out = cycle % 2 == 0;
        let variable_ratio = 4_000 + u16::try_from(rng.below(2_001)).expect("bounded ratio");
        let target = if moving_out {
            GroupMoveTarget::BesideGroup {
                target_group: GroupId(10),
                new_split_group: GroupId(10_000 + cycle as u64),
                axis: Axis::Horizontal,
                ratio_bp: variable_ratio,
                side: SplitSide::Second,
            }
        } else {
            GroupMoveTarget::BesideGroup {
                target_group: GroupId(12),
                new_split_group: GroupId(11),
                axis: Axis::Horizontal,
                ratio_bp: 5_000,
                side: SplitSide::Second,
            }
        };

        let started = Instant::now();
        let mut transaction = workspace.begin_transaction();
        transaction
            .move_group(&panels, GroupId(13), target)
            .unwrap_or_else(|error| panic!("cycle {cycle}: group move failed: {error}"));
        transaction
            .commit(&mut workspace, &panels)
            .unwrap_or_else(|error| panic!("cycle {cycle}: commit failed: {error}"));
        let elapsed_move = started.elapsed();
        move_time += elapsed_move;
        max_move_time = max_move_time.max(elapsed_move);

        let started = Instant::now();
        assert_solved_geometry(&workspace, &panels);
        let elapsed_solve = started.elapsed();
        solve_time += elapsed_solve;
        max_solve_time = max_solve_time.max(elapsed_solve);

        assert_eq!(workspace.revision(), cycle as u64 + 1);
    }

    assert_eq!(workspace.main(), &initial_main);
    assert_eq!(workspace.floats(), initial_floats.as_slice());
    assert_eq!(workspace.revision(), MOVE_CYCLES as u64);
    eprintln!(
        "WS09_TIMING seed=0x{WS09_MOVE_SEED:x} moves={MOVE_CYCLES} move_total_ms={} solve_total_ms={} move_mean_us={} solve_mean_us={} move_max_us={} solve_max_us={}",
        move_time.as_secs_f64() * 1_000.0,
        solve_time.as_secs_f64() * 1_000.0,
        move_time.as_secs_f64() * 1_000_000.0 / MOVE_CYCLES as f64,
        solve_time.as_secs_f64() * 1_000_000.0 / MOVE_CYCLES as f64,
        max_move_time.as_secs_f64() * 1_000_000.0,
        max_solve_time.as_secs_f64() * 1_000_000.0,
    );
}
