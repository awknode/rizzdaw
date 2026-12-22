//! Standalone bounded recursive workspace layout model.
//!
//! The crate is deliberately independent of Rune, operating-system services,
//! persistence, project state, and audio/engine code. Hosts own panel identity,
//! panel kind strings, minimum sizes, window chrome, persistence I/O, and all
//! mutation policy. This model validates a complete topology and solves finite
//! logical rectangles for panels and splitters.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;

/// Maximum recursive group depth, counting each root group as depth one.
pub const MAX_DEPTH: usize = 8;
/// Maximum number of panel instances owned by one workspace.
pub const MAX_PANELS: usize = 64;
/// Maximum number of floating roots in addition to the main window root.
pub const MAX_FLOATING_ROOTS: usize = 8;
/// Uniform hit-test thickness used for returned splitter rectangles.
///
/// Splitter rectangles are centered on the mathematical partition and overlap
/// adjacent panel rectangles; no splitter thickness is subtracted from panel
/// space. This is chrome geometry only, not panel-specific sizing.
pub const SPLITTER_HIT_THICKNESS: f64 = 6.0;
/// Tolerance used only when comparing host-supplied extents to minima.
pub const FIT_EPSILON: f64 = 1e-9;

/// Stable host-owned panel instance identifier.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct PanelId(pub u64);

/// Stable workspace group identifier.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct GroupId(pub u64);

/// Stable window identifier. `WindowId::MAIN` is zero.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct WindowId(pub u64);

impl WindowId {
    pub const MAIN: Self = Self(0);
}

/// Host-supplied panel kind identifier.
pub type KindId = String;

/// Split direction. `Horizontal` means children are arranged left/right;
/// `Vertical` means children are arranged top/bottom.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// Fields that can fail finite geometry validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum GeometryField {
    X,
    Y,
    Width,
    Height,
    Scale,
}

impl fmt::Display for GeometryField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::X => "x",
            Self::Y => "y",
            Self::Width => "width",
            Self::Height => "height",
            Self::Scale => "scale",
        };
        f.write_str(name)
    }
}

/// Constructor-time finite geometry error.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum GeometryError {
    NonFinite { field: GeometryField },
    NegativeExtent { field: GeometryField },
    NonPositiveScale,
    Overflow { field: GeometryField },
}

impl fmt::Display for GeometryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFinite { field } => write!(f, "{field} must be finite"),
            Self::NegativeExtent { field } => write!(f, "{field} must not be negative"),
            Self::NonPositiveScale => f.write_str("scale percentage must be positive"),
            Self::Overflow { field } => write!(f, "{field} overflows finite logical geometry"),
        }
    }
}

impl Error for GeometryError {}

/// Finite nonnegative logical size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    width: f64,
    height: f64,
}

impl Size {
    pub fn new(width: f64, height: f64) -> Result<Self, GeometryError> {
        validate_extent(GeometryField::Width, width)?;
        validate_extent(GeometryField::Height, height)?;
        Ok(Self { width, height })
    }

    pub const fn zero() -> Self {
        Self {
            width: 0.0,
            height: 0.0,
        }
    }

    pub const fn width(self) -> f64 {
        self.width
    }

    pub const fn height(self) -> f64 {
        self.height
    }
}

/// Finite logical rectangle with nonnegative width and height.
///
/// Coordinates may be negative so floating windows can be partially outside a
/// monitor, but the far edge must remain finite.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Result<Self, GeometryError> {
        validate_coordinate(GeometryField::X, x)?;
        validate_coordinate(GeometryField::Y, y)?;
        validate_extent(GeometryField::Width, width)?;
        validate_extent(GeometryField::Height, height)?;
        if checked_add_finite(x, width).is_none() {
            return Err(GeometryError::Overflow {
                field: GeometryField::X,
            });
        }
        if checked_add_finite(y, height).is_none() {
            return Err(GeometryError::Overflow {
                field: GeometryField::Y,
            });
        }
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }

    pub const fn x(self) -> f64 {
        self.x
    }

    pub const fn y(self) -> f64 {
        self.y
    }

    pub const fn width(self) -> f64 {
        self.width
    }

    pub const fn height(self) -> f64 {
        self.height
    }

    pub fn right(self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    pub const fn size(self) -> Size {
        Size {
            width: self.width,
            height: self.height,
        }
    }
}

/// Convert a physical pixel extent and display scale percentage into logical
/// units. For example 1920 physical pixels at 150% is 1280 logical units.
pub fn logical_size_from_physical(
    width: f64,
    height: f64,
    scale_percent: f64,
) -> Result<Size, GeometryError> {
    validate_extent(GeometryField::Width, width)?;
    validate_extent(GeometryField::Height, height)?;
    if !scale_percent.is_finite() {
        return Err(GeometryError::NonFinite {
            field: GeometryField::Scale,
        });
    }
    if scale_percent <= 0.0 {
        return Err(GeometryError::NonPositiveScale);
    }
    let logical_width = width * 100.0 / scale_percent;
    let logical_height = height * 100.0 / scale_percent;
    if !logical_width.is_finite() {
        return Err(GeometryError::Overflow {
            field: GeometryField::Width,
        });
    }
    if !logical_height.is_finite() {
        return Err(GeometryError::Overflow {
            field: GeometryField::Height,
        });
    }
    Size::new(logical_width, logical_height)
}

fn validate_coordinate(field: GeometryField, value: f64) -> Result<(), GeometryError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(GeometryError::NonFinite { field })
    }
}

fn validate_extent(field: GeometryField, value: f64) -> Result<(), GeometryError> {
    validate_coordinate(field, value)?;
    if value < 0.0 {
        Err(GeometryError::NegativeExtent { field })
    } else {
        Ok(())
    }
}

fn checked_add_finite(left: f64, right: f64) -> Option<f64> {
    let value = left + right;
    value.is_finite().then_some(value)
}

/// Host-supplied immutable panel metadata. `min_size` is in logical units and
/// is the only sizing input used by validation and solving.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelSpec {
    pub id: PanelId,
    pub kind: KindId,
    pub min_size: Size,
}

/// Catalog of host-known panels. The catalog may contain panels not currently
/// owned by the workspace topology; every owned panel must be present here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelCatalog {
    panels: BTreeMap<PanelId, PanelSpec>,
}

impl PanelCatalog {
    pub fn new(specs: impl IntoIterator<Item = PanelSpec>) -> Result<Self, ValidationError> {
        let mut panels = BTreeMap::new();
        for spec in specs {
            if spec.kind.is_empty() {
                return Err(ValidationError::EmptyPanelKind { panel: spec.id });
            }
            if panels.insert(spec.id, spec.clone()).is_some() {
                return Err(ValidationError::DuplicatePanelSpec { panel: spec.id });
            }
        }
        Ok(Self { panels })
    }

    pub fn get(&self, panel: PanelId) -> Option<&PanelSpec> {
        self.panels.get(&panel)
    }

    pub fn len(&self) -> usize {
        self.panels.len()
    }

    pub fn is_empty(&self) -> bool {
        self.panels.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&PanelId, &PanelSpec)> {
        self.panels.iter()
    }
}

/// A tab group owns one or more panel instances. Exactly one member is active.
#[derive(Clone, Debug, PartialEq)]
pub struct TabGroup {
    pub id: GroupId,
    pub members: Vec<PanelId>,
    pub active: PanelId,
}

/// A binary split group. `ratio_bp` is the first child's logical share in
/// basis points and must be in `1..=9999`; minima take precedence over ratio.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitGroup {
    pub id: GroupId,
    pub axis: Axis,
    pub ratio_bp: u16,
    pub first: Box<LayoutNode>,
    pub second: Box<LayoutNode>,
}

/// Recursive workspace group.
#[derive(Clone, Debug, PartialEq)]
pub enum LayoutNode {
    Tabs(TabGroup),
    Split(SplitGroup),
}

impl LayoutNode {
    pub const fn group_id(&self) -> GroupId {
        match self {
            Self::Tabs(group) => group.id,
            Self::Split(group) => group.id,
        }
    }
}

/// One bounded floating workspace root and its logical window rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct FloatingRoot {
    pub window: WindowId,
    pub rect: Rect,
    pub root: LayoutNode,
}

/// Workspace topology: one main root plus bounded floating roots.
#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    main: LayoutNode,
    floats: Vec<FloatingRoot>,
    revision: u64,
}

impl Workspace {
    pub fn new(main: LayoutNode, floats: Vec<FloatingRoot>) -> Self {
        Self {
            main,
            floats,
            revision: 0,
        }
    }

    pub const fn main(&self) -> &LayoutNode {
        &self.main
    }

    pub fn floats(&self) -> &[FloatingRoot] {
        &self.floats
    }

    /// Monotonically increasing committed topology revision.
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Start an owned transaction at the current revision. The transaction is
    /// a clone, so preview and cancel never mutate this workspace.
    pub fn begin_transaction(&self) -> WorkspaceTransaction {
        WorkspaceTransaction {
            base_revision: self.revision,
            workspace: self.clone(),
        }
    }

    pub fn validate(&self, panels: &PanelCatalog) -> Result<WorkspaceMetrics, ValidationError> {
        validate_workspace(self, panels)
    }

    pub fn solve(
        &self,
        panels: &PanelCatalog,
        main_rect: Rect,
    ) -> Result<SolveOutcome, ValidationError> {
        solve_workspace(self, panels, main_rect)
    }
}

/// Validation failure. No variant contains host panel kinds or other large
/// payloads, so errors are compact and deterministic.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ValidationError {
    EmptyPanelKind { panel: PanelId },
    DuplicatePanelSpec { panel: PanelId },
    UnknownPanel { panel: PanelId },
    RepeatedPanelOwnership { panel: PanelId },
    EmptyTabGroup { group: GroupId },
    ActiveTabNotMember { group: GroupId, panel: PanelId },
    DuplicateGroup { group: GroupId },
    DuplicateWindow { window: WindowId },
    FloatingWindowUsesMainId,
    InvalidSplitRatio { group: GroupId, ratio_bp: u16 },
    MaxDepthExceeded { group: GroupId, depth: usize },
    TooManyPanels { count: usize },
    TooManyFloatingRoots { count: usize },
    MinimumSizeOverflow { group: GroupId },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPanelKind { panel } => write!(f, "panel {} has an empty kind id", panel.0),
            Self::DuplicatePanelSpec { panel } => {
                write!(f, "panel {} has a duplicate catalog entry", panel.0)
            }
            Self::UnknownPanel { panel } => {
                write!(f, "panel {} is missing from the catalog", panel.0)
            }
            Self::RepeatedPanelOwnership { panel } => {
                write!(f, "panel {} is owned more than once", panel.0)
            }
            Self::EmptyTabGroup { group } => write!(f, "tab group {} is empty", group.0),
            Self::ActiveTabNotMember { group, panel } => write!(
                f,
                "active panel {} is not a member of tab group {}",
                panel.0, group.0
            ),
            Self::DuplicateGroup { group } => write!(f, "group {} is duplicated", group.0),
            Self::DuplicateWindow { window } => write!(f, "window {} is duplicated", window.0),
            Self::FloatingWindowUsesMainId => {
                f.write_str("floating roots must not use main window id 0")
            }
            Self::InvalidSplitRatio { group, ratio_bp } => write!(
                f,
                "split group {} has invalid ratio {} basis points",
                group.0, ratio_bp
            ),
            Self::MaxDepthExceeded { group, depth } => {
                write!(
                    f,
                    "group {} exceeds maximum depth at depth {}",
                    group.0, depth
                )
            }
            Self::TooManyPanels { count } => {
                write!(f, "workspace owns {} panels, above {}", count, MAX_PANELS)
            }
            Self::TooManyFloatingRoots { count } => write!(
                f,
                "workspace has {} floating roots, above {}",
                count, MAX_FLOATING_ROOTS
            ),
            Self::MinimumSizeOverflow { group } => {
                write!(f, "minimum size computation overflows at group {}", group.0)
            }
        }
    }
}

impl Error for ValidationError {}

/// Measured topology facts and aggregate minima produced by validation.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceMetrics {
    pub panel_count: usize,
    pub max_depth: usize,
    pub main_minimum: Size,
    pub floating_minimums: BTreeMap<WindowId, Size>,
}

/// Pure validation entry point.
pub fn validate_workspace(
    workspace: &Workspace,
    panels: &PanelCatalog,
) -> Result<WorkspaceMetrics, ValidationError> {
    let structure = validate_structure(workspace, panels)?;
    let main_minimum = minimum_size(workspace.main(), panels)?;
    let mut floating_minimums = BTreeMap::new();
    for floating in workspace.floats() {
        floating_minimums.insert(floating.window, minimum_size(&floating.root, panels)?);
    }
    Ok(WorkspaceMetrics {
        panel_count: structure.panel_count,
        max_depth: structure.max_depth,
        main_minimum,
        floating_minimums,
    })
}

struct StructuralSummary {
    panel_count: usize,
    max_depth: usize,
}

fn validate_structure(
    workspace: &Workspace,
    panels: &PanelCatalog,
) -> Result<StructuralSummary, ValidationError> {
    if workspace.floats().len() > MAX_FLOATING_ROOTS {
        return Err(ValidationError::TooManyFloatingRoots {
            count: workspace.floats().len(),
        });
    }

    let mut windows = BTreeSet::new();
    windows.insert(WindowId::MAIN);
    for floating in workspace.floats() {
        if floating.window == WindowId::MAIN {
            return Err(ValidationError::FloatingWindowUsesMainId);
        }
        if !windows.insert(floating.window) {
            return Err(ValidationError::DuplicateWindow {
                window: floating.window,
            });
        }
    }

    let mut groups = BTreeSet::new();
    let mut owned_panels = BTreeSet::new();
    let mut panel_count = 0usize;
    let mut max_depth = 0usize;
    let mut stack = Vec::new();
    stack.push((workspace.main(), 1usize));
    for floating in workspace.floats().iter().rev() {
        stack.push((&floating.root, 1usize));
    }

    while let Some((node, depth)) = stack.pop() {
        if depth > MAX_DEPTH {
            return Err(ValidationError::MaxDepthExceeded {
                group: node.group_id(),
                depth,
            });
        }
        max_depth = max_depth.max(depth);
        match node {
            LayoutNode::Tabs(group) => {
                if !groups.insert(group.id) {
                    return Err(ValidationError::DuplicateGroup { group: group.id });
                }
                if group.members.is_empty() {
                    return Err(ValidationError::EmptyTabGroup { group: group.id });
                }
                if !group.members.contains(&group.active) {
                    return Err(ValidationError::ActiveTabNotMember {
                        group: group.id,
                        panel: group.active,
                    });
                }
                for member in &group.members {
                    if panels.get(*member).is_none() {
                        return Err(ValidationError::UnknownPanel { panel: *member });
                    }
                    if !owned_panels.insert(*member) {
                        return Err(ValidationError::RepeatedPanelOwnership { panel: *member });
                    }
                    panel_count += 1;
                    if panel_count > MAX_PANELS {
                        return Err(ValidationError::TooManyPanels { count: panel_count });
                    }
                }
            }
            LayoutNode::Split(group) => {
                if !groups.insert(group.id) {
                    return Err(ValidationError::DuplicateGroup { group: group.id });
                }
                if group.ratio_bp == 0 || group.ratio_bp >= 10_000 {
                    return Err(ValidationError::InvalidSplitRatio {
                        group: group.id,
                        ratio_bp: group.ratio_bp,
                    });
                }
                stack.push((&group.second, depth + 1));
                stack.push((&group.first, depth + 1));
            }
        }
    }

    Ok(StructuralSummary {
        panel_count,
        max_depth,
    })
}

fn minimum_size(node: &LayoutNode, panels: &PanelCatalog) -> Result<Size, ValidationError> {
    match node {
        LayoutNode::Tabs(group) => {
            let mut width = 0.0f64;
            let mut height = 0.0f64;
            for member in &group.members {
                let Some(spec) = panels.get(*member) else {
                    return Err(ValidationError::UnknownPanel { panel: *member });
                };
                width = width.max(spec.min_size.width());
                height = height.max(spec.min_size.height());
            }
            Ok(Size { width, height })
        }
        LayoutNode::Split(group) => {
            let first = minimum_size(&group.first, panels)?;
            let second = minimum_size(&group.second, panels)?;
            match group.axis {
                Axis::Horizontal => {
                    let Some(width) = checked_add_finite(first.width(), second.width()) else {
                        return Err(ValidationError::MinimumSizeOverflow { group: group.id });
                    };
                    Ok(Size {
                        width,
                        height: first.height().max(second.height()),
                    })
                }
                Axis::Vertical => {
                    let Some(height) = checked_add_finite(first.height(), second.height()) else {
                        return Err(ValidationError::MinimumSizeOverflow { group: group.id });
                    };
                    Ok(Size {
                        width: first.width().max(second.width()),
                        height,
                    })
                }
            }
        }
    }
}

/// Explicit compact-layout failure. The host can preserve the prior workspace
/// or offer a compact fallback; the model never panics or emits partial output.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InsufficientSpace {
    pub window: WindowId,
    pub required: Size,
    pub available: Size,
}

/// Solved rectangle for one panel. Inactive tab members share their group's
/// rectangle and have `active == false`; hosts can use that stable geometry for
/// drag/drop and transition planning without painting them as visible panels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelRect {
    pub panel: PanelId,
    pub group: GroupId,
    pub window: WindowId,
    pub rect: Rect,
    pub active: bool,
}

/// Solved rectangle for one split group's splitter hit target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitterRect {
    pub group: GroupId,
    pub window: WindowId,
    pub axis: Axis,
    pub ratio_bp: u16,
    pub rect: Rect,
}

/// Complete deterministic geometry output.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutSolution {
    pub panels: Vec<PanelRect>,
    pub splitters: Vec<SplitterRect>,
}

impl LayoutSolution {
    pub fn panel_rect(&self, panel: PanelId) -> Option<PanelRect> {
        self.panels
            .iter()
            .copied()
            .find(|entry| entry.panel == panel)
    }

    pub fn splitter_rect(&self, group: GroupId) -> Option<SplitterRect> {
        self.splitters
            .iter()
            .copied()
            .find(|entry| entry.group == group)
    }
}

/// Result of solving a valid workspace.
#[derive(Clone, Debug, PartialEq)]
pub enum SolveOutcome {
    Solved(LayoutSolution),
    InsufficientSpace(InsufficientSpace),
}

/// Pure solving entry point. `main_rect` is already in logical units; use
/// [`logical_size_from_physical`] at the host boundary if needed.
pub fn solve_workspace(
    workspace: &Workspace,
    panels: &PanelCatalog,
    main_rect: Rect,
) -> Result<SolveOutcome, ValidationError> {
    let metrics = validate_workspace(workspace, panels)?;
    if !fits(main_rect.size(), metrics.main_minimum) {
        return Ok(SolveOutcome::InsufficientSpace(InsufficientSpace {
            window: WindowId::MAIN,
            required: metrics.main_minimum,
            available: main_rect.size(),
        }));
    }

    for floating in workspace.floats() {
        let required = minimum_size(&floating.root, panels)?;
        if !fits(floating.rect.size(), required) {
            return Ok(SolveOutcome::InsufficientSpace(InsufficientSpace {
                window: floating.window,
                required,
                available: floating.rect.size(),
            }));
        }
    }

    let mut solution = LayoutSolution::default();
    solve_node(
        workspace.main(),
        panels,
        main_rect,
        WindowId::MAIN,
        &mut solution,
    )?;

    for floating in workspace.floats() {
        solve_node(
            &floating.root,
            panels,
            floating.rect,
            floating.window,
            &mut solution,
        )?;
    }

    Ok(SolveOutcome::Solved(solution))
}

fn fits(available: Size, required: Size) -> bool {
    available.width() + FIT_EPSILON >= required.width()
        && available.height() + FIT_EPSILON >= required.height()
}

fn solve_node(
    node: &LayoutNode,
    panels: &PanelCatalog,
    rect: Rect,
    window: WindowId,
    solution: &mut LayoutSolution,
) -> Result<(), ValidationError> {
    match node {
        LayoutNode::Tabs(group) => {
            for member in &group.members {
                solution.panels.push(PanelRect {
                    panel: *member,
                    group: group.id,
                    window,
                    rect,
                    active: *member == group.active,
                });
            }
        }
        LayoutNode::Split(group) => {
            let first_minimum = minimum_size(&group.first, panels)?;
            let second_minimum = minimum_size(&group.second, panels)?;
            match group.axis {
                Axis::Horizontal => {
                    let first_width = partition_length(
                        rect.width(),
                        group.ratio_bp,
                        first_minimum.width(),
                        second_minimum.width(),
                    );
                    let second_width = (rect.width() - first_width).max(0.0);
                    let boundary_x = rect.x() + first_width;
                    let first_rect = Rect {
                        x: rect.x(),
                        y: rect.y(),
                        width: first_width,
                        height: rect.height(),
                    };
                    let second_rect = Rect {
                        x: boundary_x,
                        y: rect.y(),
                        width: second_width,
                        height: rect.height(),
                    };
                    solution.splitters.push(SplitterRect {
                        group: group.id,
                        window,
                        axis: group.axis,
                        ratio_bp: group.ratio_bp,
                        rect: Rect {
                            x: boundary_x - SPLITTER_HIT_THICKNESS * 0.5,
                            y: rect.y(),
                            width: SPLITTER_HIT_THICKNESS,
                            height: rect.height(),
                        },
                    });
                    solve_node(&group.first, panels, first_rect, window, solution)?;
                    solve_node(&group.second, panels, second_rect, window, solution)?;
                }
                Axis::Vertical => {
                    let first_height = partition_length(
                        rect.height(),
                        group.ratio_bp,
                        first_minimum.height(),
                        second_minimum.height(),
                    );
                    let second_height = (rect.height() - first_height).max(0.0);
                    let boundary_y = rect.y() + first_height;
                    let first_rect = Rect {
                        x: rect.x(),
                        y: rect.y(),
                        width: rect.width(),
                        height: first_height,
                    };
                    let second_rect = Rect {
                        x: rect.x(),
                        y: boundary_y,
                        width: rect.width(),
                        height: second_height,
                    };
                    solution.splitters.push(SplitterRect {
                        group: group.id,
                        window,
                        axis: group.axis,
                        ratio_bp: group.ratio_bp,
                        rect: Rect {
                            x: rect.x(),
                            y: boundary_y - SPLITTER_HIT_THICKNESS * 0.5,
                            width: rect.width(),
                            height: SPLITTER_HIT_THICKNESS,
                        },
                    });
                    solve_node(&group.first, panels, first_rect, window, solution)?;
                    solve_node(&group.second, panels, second_rect, window, solution)?;
                }
            }
        }
    }
    Ok(())
}

fn partition_length(total: f64, ratio_bp: u16, first_minimum: f64, second_minimum: f64) -> f64 {
    let fraction = f64::from(ratio_bp) / 10_000.0;
    let ideal = total * fraction;
    let first_floor = first_minimum.min(total);
    let mut first_ceiling = total - second_minimum;
    if first_ceiling < first_floor {
        first_ceiling = first_floor;
    }
    if ideal < first_floor {
        first_floor
    } else if ideal > first_ceiling {
        first_ceiling
    } else {
        ideal
    }
}

/// Which side of a newly created split is occupied by moved content.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum SplitSide {
    First,
    Second,
}

/// Destination for moving one panel in a transaction.
///
/// `BesideGroup` preserves the target subtree and creates a new split. The
/// panel is wrapped in a host-identified tab group. `NewFloatingRoot` creates
/// a bounded floating root using host-supplied window geometry. Targets may be
/// in any window, so both forms support cross-window moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelMoveTarget {
    /// Insert into an existing tab group. `index` is interpreted after the
    /// moving panel has been removed, which makes same-group reordering
    /// deterministic; `index == len` appends.
    Tabs {
        group: GroupId,
        index: usize,
        activate: bool,
    },
    BesideGroup {
        target_group: GroupId,
        new_split_group: GroupId,
        new_tab_group: GroupId,
        axis: Axis,
        ratio_bp: u16,
        side: SplitSide,
    },
    NewFloatingRoot {
        window: WindowId,
        rect: Rect,
        new_tab_group: GroupId,
    },
}

/// Destination for moving a whole group subtree in a transaction. The moved
/// subtree keeps its internal tabs, splits, panel ordering and active state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GroupMoveTarget {
    BesideGroup {
        target_group: GroupId,
        new_split_group: GroupId,
        axis: Axis,
        ratio_bp: u16,
        side: SplitSide,
    },
    NewFloatingRoot {
        window: WindowId,
        rect: Rect,
    },
}

/// Transaction or move failure. Transaction operations transform and validate
/// a candidate clone first; when any error is returned the staged workspace is
/// left unchanged.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TransactionError {
    Validation(ValidationError),
    StaleRevision {
        expected: u64,
        actual: u64,
    },
    RevisionOverflow,
    UnknownPanel {
        panel: PanelId,
    },
    UnknownGroup {
        group: GroupId,
    },
    TargetGroupNotFound {
        group: GroupId,
    },
    TargetNotTabGroup {
        group: GroupId,
    },
    InvalidTabIndex {
        group: GroupId,
        index: usize,
        len: usize,
    },
    EmptyMainWorkspace,
}

impl fmt::Display for TransactionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(error) => write!(f, "transaction validation failed: {error}"),
            Self::StaleRevision { expected, actual } => write!(
                f,
                "transaction expected workspace revision {expected}, found {actual}"
            ),
            Self::RevisionOverflow => f.write_str("workspace revision overflow"),
            Self::UnknownPanel { panel } => {
                write!(f, "panel {} is not owned by the workspace", panel.0)
            }
            Self::UnknownGroup { group } => {
                write!(f, "group {} is not owned by the workspace", group.0)
            }
            Self::TargetGroupNotFound { group } => {
                write!(f, "target group {} does not exist after removal", group.0)
            }
            Self::TargetNotTabGroup { group } => {
                write!(f, "target group {} is not a tab group", group.0)
            }
            Self::InvalidTabIndex { group, index, len } => write!(
                f,
                "tab insertion index {} is outside target group {} length {}",
                index, group.0, len
            ),
            Self::EmptyMainWorkspace => f.write_str("move would leave the main workspace empty"),
        }
    }
}

impl Error for TransactionError {}

impl From<ValidationError> for TransactionError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error)
    }
}

/// Geometry and metrics for a staged transaction. Constructing this value does
/// not mutate the committed workspace.
#[derive(Clone, Debug, PartialEq)]
pub struct TransactionPreview {
    pub base_revision: u64,
    pub metrics: WorkspaceMetrics,
    pub outcome: SolveOutcome,
}

/// Owned revision-checked workspace transaction.
///
/// A transaction clones the base workspace. `preview` solves the staged clone,
/// `cancel` drops it, and `commit` validates it before atomically replacing the
/// target workspace if its revision still equals `base_revision`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceTransaction {
    base_revision: u64,
    workspace: Workspace,
}

impl WorkspaceTransaction {
    pub const fn base_revision(&self) -> u64 {
        self.base_revision
    }

    pub const fn staged_workspace(&self) -> &Workspace {
        &self.workspace
    }

    /// Stage a panel move. The candidate is fully validated before it replaces
    /// the transaction's staged workspace.
    pub fn move_panel(
        &mut self,
        panels: &PanelCatalog,
        panel: PanelId,
        target: PanelMoveTarget,
    ) -> Result<(), TransactionError> {
        let mut detached = detach_workspace(&self.workspace);
        if !remove_panel_detached(&mut detached, panel) {
            return Err(TransactionError::UnknownPanel { panel });
        }

        match target {
            PanelMoveTarget::Tabs {
                group,
                index,
                activate,
            } => {
                ensure_tab_target(&detached, group)?;
                let len = tab_len_detached(&detached, group).unwrap_or(0);
                if index > len {
                    return Err(TransactionError::InvalidTabIndex { group, index, len });
                }
                if !insert_panel_in_tabs_detached(&mut detached, group, panel, index, activate) {
                    return Err(TransactionError::TargetGroupNotFound { group });
                }
            }
            PanelMoveTarget::BesideGroup {
                target_group,
                new_split_group,
                new_tab_group,
                axis,
                ratio_bp,
                side,
            } => {
                ensure_any_group_target(&detached, target_group)?;
                let moved = LayoutNode::Tabs(TabGroup {
                    id: new_tab_group,
                    members: vec![panel],
                    active: panel,
                });
                if !insert_beside_detached(
                    &mut detached,
                    target_group,
                    new_split_group,
                    &moved,
                    axis,
                    ratio_bp,
                    side,
                ) {
                    return Err(TransactionError::TargetGroupNotFound {
                        group: target_group,
                    });
                }
            }
            PanelMoveTarget::NewFloatingRoot {
                window,
                rect,
                new_tab_group,
            } => {
                let root = LayoutNode::Tabs(TabGroup {
                    id: new_tab_group,
                    members: vec![panel],
                    active: panel,
                });
                detached.floats.push(DetachedFloatingRoot {
                    window,
                    rect,
                    root: Some(root),
                });
            }
        }

        self.replace_staged(detached, panels)
    }

    /// Stage a whole-group move. The detached subtree is reinserted unchanged,
    /// including for cross-window moves.
    pub fn move_group(
        &mut self,
        panels: &PanelCatalog,
        group: GroupId,
        target: GroupMoveTarget,
    ) -> Result<(), TransactionError> {
        let mut detached = detach_workspace(&self.workspace);
        let Some(moved) = remove_group_detached(&mut detached, group) else {
            return Err(TransactionError::UnknownGroup { group });
        };

        match target {
            GroupMoveTarget::BesideGroup {
                target_group,
                new_split_group,
                axis,
                ratio_bp,
                side,
            } => {
                ensure_any_group_target(&detached, target_group)?;
                if !insert_beside_detached(
                    &mut detached,
                    target_group,
                    new_split_group,
                    &moved,
                    axis,
                    ratio_bp,
                    side,
                ) {
                    return Err(TransactionError::TargetGroupNotFound {
                        group: target_group,
                    });
                }
            }
            GroupMoveTarget::NewFloatingRoot { window, rect } => {
                detached.floats.push(DetachedFloatingRoot {
                    window,
                    rect,
                    root: Some(moved),
                });
            }
        }

        self.replace_staged(detached, panels)
    }

    /// Validate and solve the staged workspace without touching the committed
    /// workspace. `main_rect` is logical main-window content geometry.
    pub fn preview(
        &self,
        panels: &PanelCatalog,
        main_rect: Rect,
    ) -> Result<TransactionPreview, TransactionError> {
        let metrics = self.workspace.validate(panels)?;
        let outcome = self.workspace.solve(panels, main_rect)?;
        Ok(TransactionPreview {
            base_revision: self.base_revision,
            metrics,
            outcome,
        })
    }

    /// Cancel the transaction. Cancellation is a no-op by ownership and returns
    /// the base revision for explicit host bookkeeping.
    pub fn cancel(self) -> u64 {
        self.base_revision
    }

    /// Validate and atomically commit the staged workspace if `target` is still
    /// at the base revision. On success the target revision increments by one.
    pub fn commit(
        self,
        target: &mut Workspace,
        panels: &PanelCatalog,
    ) -> Result<u64, TransactionError> {
        let actual = target.revision();
        if actual != self.base_revision {
            return Err(TransactionError::StaleRevision {
                expected: self.base_revision,
                actual,
            });
        }
        self.workspace.validate(panels)?;
        let Some(next_revision) = actual.checked_add(1) else {
            return Err(TransactionError::RevisionOverflow);
        };
        let mut committed = self.workspace;
        committed.revision = next_revision;
        *target = committed;
        Ok(next_revision)
    }

    fn replace_staged(
        &mut self,
        detached: DetachedWorkspace,
        panels: &PanelCatalog,
    ) -> Result<(), TransactionError> {
        let candidate = reassemble_workspace(detached)?;
        candidate.validate(panels)?;
        self.workspace = candidate;
        Ok(())
    }
}

#[derive(Clone, Debug)]
struct DetachedFloatingRoot {
    window: WindowId,
    rect: Rect,
    root: Option<LayoutNode>,
}

#[derive(Clone, Debug)]
struct DetachedWorkspace {
    main: Option<LayoutNode>,
    floats: Vec<DetachedFloatingRoot>,
    revision: u64,
}

fn detach_workspace(workspace: &Workspace) -> DetachedWorkspace {
    DetachedWorkspace {
        main: Some(workspace.main.clone()),
        floats: workspace
            .floats
            .iter()
            .map(|floating| DetachedFloatingRoot {
                window: floating.window,
                rect: floating.rect,
                root: Some(floating.root.clone()),
            })
            .collect(),
        revision: workspace.revision,
    }
}

fn reassemble_workspace(detached: DetachedWorkspace) -> Result<Workspace, TransactionError> {
    let Some(main) = detached.main else {
        return Err(TransactionError::EmptyMainWorkspace);
    };
    let floats = detached
        .floats
        .into_iter()
        .filter_map(|floating| {
            floating.root.map(|root| FloatingRoot {
                window: floating.window,
                rect: floating.rect,
                root,
            })
        })
        .collect();
    Ok(Workspace {
        main,
        floats,
        revision: detached.revision,
    })
}

struct PanelRemoval {
    node: Option<LayoutNode>,
    removed: bool,
}

fn unchanged_panel_removal(node: &LayoutNode) -> PanelRemoval {
    PanelRemoval {
        node: Some(node.clone()),
        removed: false,
    }
}

fn remove_panel_node(node: &LayoutNode, panel: PanelId) -> PanelRemoval {
    match node {
        LayoutNode::Tabs(group) => {
            if !group.members.contains(&panel) {
                return unchanged_panel_removal(node);
            }
            let members = group
                .members
                .iter()
                .copied()
                .filter(|member| *member != panel)
                .collect::<Vec<_>>();
            if members.is_empty() {
                return PanelRemoval {
                    node: None,
                    removed: true,
                };
            }
            let active = if group.active == panel {
                let Some(first_active) = members.first().copied() else {
                    return PanelRemoval {
                        node: None,
                        removed: true,
                    };
                };
                first_active
            } else {
                group.active
            };
            PanelRemoval {
                node: Some(LayoutNode::Tabs(TabGroup {
                    id: group.id,
                    members,
                    active,
                })),
                removed: true,
            }
        }
        LayoutNode::Split(group) => {
            let first = remove_panel_node(&group.first, panel);
            if first.removed {
                let node = match first.node {
                    Some(new_first) => Some(rebuild_split(
                        group,
                        new_first,
                        group.second.as_ref().clone(),
                    )),
                    None => Some(group.second.as_ref().clone()),
                };
                return PanelRemoval {
                    node,
                    removed: true,
                };
            }
            let second = remove_panel_node(&group.second, panel);
            if second.removed {
                let node = match second.node {
                    Some(new_second) => Some(rebuild_split(
                        group,
                        group.first.as_ref().clone(),
                        new_second,
                    )),
                    None => Some(group.first.as_ref().clone()),
                };
                return PanelRemoval {
                    node,
                    removed: true,
                };
            }
            unchanged_panel_removal(node)
        }
    }
}

fn remove_panel_detached(detached: &mut DetachedWorkspace, panel: PanelId) -> bool {
    if let Some(main) = detached.main.as_ref() {
        let removal = remove_panel_node(main, panel);
        if removal.removed {
            detached.main = removal.node;
            return true;
        }
    }
    for floating in &mut detached.floats {
        if let Some(root) = floating.root.as_ref() {
            let removal = remove_panel_node(root, panel);
            if removal.removed {
                floating.root = removal.node;
                return true;
            }
        }
    }
    false
}

struct GroupRemoval {
    node: Option<LayoutNode>,
    removed: Option<LayoutNode>,
}

fn unchanged_group_removal(node: &LayoutNode) -> GroupRemoval {
    GroupRemoval {
        node: Some(node.clone()),
        removed: None,
    }
}

fn remove_group_node(node: &LayoutNode, group_id: GroupId) -> GroupRemoval {
    if node.group_id() == group_id {
        return GroupRemoval {
            node: None,
            removed: Some(node.clone()),
        };
    }
    match node {
        LayoutNode::Tabs(_) => unchanged_group_removal(node),
        LayoutNode::Split(group) => {
            let first = remove_group_node(&group.first, group_id);
            if let Some(removed) = first.removed {
                let node = match first.node {
                    Some(new_first) => Some(rebuild_split(
                        group,
                        new_first,
                        group.second.as_ref().clone(),
                    )),
                    None => Some(group.second.as_ref().clone()),
                };
                return GroupRemoval {
                    node,
                    removed: Some(removed),
                };
            }
            let second = remove_group_node(&group.second, group_id);
            if let Some(removed) = second.removed {
                let node = match second.node {
                    Some(new_second) => Some(rebuild_split(
                        group,
                        group.first.as_ref().clone(),
                        new_second,
                    )),
                    None => Some(group.first.as_ref().clone()),
                };
                return GroupRemoval {
                    node,
                    removed: Some(removed),
                };
            }
            unchanged_group_removal(node)
        }
    }
}

fn remove_group_detached(detached: &mut DetachedWorkspace, group: GroupId) -> Option<LayoutNode> {
    if let Some(main) = detached.main.as_ref() {
        let removal = remove_group_node(main, group);
        if let Some(removed) = removal.removed {
            detached.main = removal.node;
            return Some(removed);
        }
    }
    for floating in &mut detached.floats {
        if let Some(root) = floating.root.as_ref() {
            let removal = remove_group_node(root, group);
            if let Some(removed) = removal.removed {
                floating.root = removal.node;
                return Some(removed);
            }
        }
    }
    None
}

fn rebuild_split(group: &SplitGroup, first: LayoutNode, second: LayoutNode) -> LayoutNode {
    LayoutNode::Split(SplitGroup {
        id: group.id,
        axis: group.axis,
        ratio_bp: group.ratio_bp,
        first: Box::new(first),
        second: Box::new(second),
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GroupKind {
    Tabs,
    Split,
}

fn find_group_kind_node(node: &LayoutNode, group_id: GroupId) -> Option<GroupKind> {
    if node.group_id() == group_id {
        return Some(match node {
            LayoutNode::Tabs(_) => GroupKind::Tabs,
            LayoutNode::Split(_) => GroupKind::Split,
        });
    }
    match node {
        LayoutNode::Tabs(_) => None,
        LayoutNode::Split(group) => find_group_kind_node(&group.first, group_id)
            .or_else(|| find_group_kind_node(&group.second, group_id)),
    }
}

fn find_group_kind_detached(detached: &DetachedWorkspace, group: GroupId) -> Option<GroupKind> {
    if let Some(kind) = detached
        .main
        .as_ref()
        .and_then(|root| find_group_kind_node(root, group))
    {
        return Some(kind);
    }
    detached.floats.iter().find_map(|floating| {
        floating
            .root
            .as_ref()
            .and_then(|root| find_group_kind_node(root, group))
    })
}

fn ensure_any_group_target(
    detached: &DetachedWorkspace,
    group: GroupId,
) -> Result<(), TransactionError> {
    if find_group_kind_detached(detached, group).is_some() {
        Ok(())
    } else {
        Err(TransactionError::TargetGroupNotFound { group })
    }
}

fn ensure_tab_target(detached: &DetachedWorkspace, group: GroupId) -> Result<(), TransactionError> {
    match find_group_kind_detached(detached, group) {
        Some(GroupKind::Tabs) => Ok(()),
        Some(GroupKind::Split) => Err(TransactionError::TargetNotTabGroup { group }),
        None => Err(TransactionError::TargetGroupNotFound { group }),
    }
}

fn tab_len_node(node: &LayoutNode, group_id: GroupId) -> Option<usize> {
    match node {
        LayoutNode::Tabs(group) if group.id == group_id => Some(group.members.len()),
        LayoutNode::Tabs(_) => None,
        LayoutNode::Split(group) => {
            tab_len_node(&group.first, group_id).or_else(|| tab_len_node(&group.second, group_id))
        }
    }
}

fn tab_len_detached(detached: &DetachedWorkspace, group_id: GroupId) -> Option<usize> {
    if let Some(len) = detached
        .main
        .as_ref()
        .and_then(|root| tab_len_node(root, group_id))
    {
        return Some(len);
    }
    detached.floats.iter().find_map(|floating| {
        floating
            .root
            .as_ref()
            .and_then(|root| tab_len_node(root, group_id))
    })
}

fn insert_panel_in_tabs_node(
    node: &LayoutNode,
    target: GroupId,
    panel: PanelId,
    index: usize,
    activate: bool,
) -> (LayoutNode, bool) {
    match node {
        LayoutNode::Tabs(group) => {
            if group.id != target || index > group.members.len() {
                return (node.clone(), false);
            }
            let mut members = group.members.clone();
            members.insert(index, panel);
            (
                LayoutNode::Tabs(TabGroup {
                    id: group.id,
                    members,
                    active: if activate { panel } else { group.active },
                }),
                true,
            )
        }
        LayoutNode::Split(group) => {
            let (new_first, inserted_first) =
                insert_panel_in_tabs_node(&group.first, target, panel, index, activate);
            if inserted_first {
                return (
                    rebuild_split(group, new_first, group.second.as_ref().clone()),
                    true,
                );
            }
            let (new_second, inserted_second) =
                insert_panel_in_tabs_node(&group.second, target, panel, index, activate);
            if inserted_second {
                return (
                    rebuild_split(group, group.first.as_ref().clone(), new_second),
                    true,
                );
            }
            (node.clone(), false)
        }
    }
}

fn insert_panel_in_slot(
    slot: &mut Option<LayoutNode>,
    target: GroupId,
    panel: PanelId,
    index: usize,
    activate: bool,
) -> bool {
    let Some(root) = slot.as_ref() else {
        return false;
    };
    let (new_root, inserted) = insert_panel_in_tabs_node(root, target, panel, index, activate);
    if inserted {
        *slot = Some(new_root);
    }
    inserted
}

fn insert_panel_in_tabs_detached(
    detached: &mut DetachedWorkspace,
    target: GroupId,
    panel: PanelId,
    index: usize,
    activate: bool,
) -> bool {
    if insert_panel_in_slot(&mut detached.main, target, panel, index, activate) {
        return true;
    }
    for floating in &mut detached.floats {
        if insert_panel_in_slot(&mut floating.root, target, panel, index, activate) {
            return true;
        }
    }
    false
}

fn make_beside_split(
    new_split_group: GroupId,
    target_node: &LayoutNode,
    moved: &LayoutNode,
    axis: Axis,
    ratio_bp: u16,
    side: SplitSide,
) -> LayoutNode {
    let (first, second) = match side {
        SplitSide::First => (moved.clone(), target_node.clone()),
        SplitSide::Second => (target_node.clone(), moved.clone()),
    };
    LayoutNode::Split(SplitGroup {
        id: new_split_group,
        axis,
        ratio_bp,
        first: Box::new(first),
        second: Box::new(second),
    })
}

fn insert_beside_node(
    node: &LayoutNode,
    target: GroupId,
    new_split_group: GroupId,
    moved: &LayoutNode,
    axis: Axis,
    ratio_bp: u16,
    side: SplitSide,
) -> (LayoutNode, bool) {
    if node.group_id() == target {
        return (
            make_beside_split(new_split_group, node, moved, axis, ratio_bp, side),
            true,
        );
    }
    match node {
        LayoutNode::Tabs(_) => (node.clone(), false),
        LayoutNode::Split(group) => {
            let (new_first, inserted_first) = insert_beside_node(
                &group.first,
                target,
                new_split_group,
                moved,
                axis,
                ratio_bp,
                side,
            );
            if inserted_first {
                return (
                    rebuild_split(group, new_first, group.second.as_ref().clone()),
                    true,
                );
            }
            let (new_second, inserted_second) = insert_beside_node(
                &group.second,
                target,
                new_split_group,
                moved,
                axis,
                ratio_bp,
                side,
            );
            if inserted_second {
                return (
                    rebuild_split(group, group.first.as_ref().clone(), new_second),
                    true,
                );
            }
            (node.clone(), false)
        }
    }
}

fn insert_beside_slot(
    slot: &mut Option<LayoutNode>,
    target: GroupId,
    new_split_group: GroupId,
    moved: &LayoutNode,
    axis: Axis,
    ratio_bp: u16,
    side: SplitSide,
) -> bool {
    let Some(root) = slot.as_ref() else {
        return false;
    };
    let (new_root, inserted) =
        insert_beside_node(root, target, new_split_group, moved, axis, ratio_bp, side);
    if inserted {
        *slot = Some(new_root);
    }
    inserted
}

fn insert_beside_detached(
    detached: &mut DetachedWorkspace,
    target: GroupId,
    new_split_group: GroupId,
    moved: &LayoutNode,
    axis: Axis,
    ratio_bp: u16,
    side: SplitSide,
) -> bool {
    if insert_beside_slot(
        &mut detached.main,
        target,
        new_split_group,
        moved,
        axis,
        ratio_bp,
        side,
    ) {
        return true;
    }
    for floating in &mut detached.floats {
        if insert_beside_slot(
            &mut floating.root,
            target,
            new_split_group,
            moved,
            axis,
            ratio_bp,
            side,
        ) {
            return true;
        }
    }
    false
}
