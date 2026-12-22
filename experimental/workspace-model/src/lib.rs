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
}

impl Workspace {
    pub fn new(main: LayoutNode, floats: Vec<FloatingRoot>) -> Self {
        Self { main, floats }
    }

    pub const fn main(&self) -> &LayoutNode {
        &self.main
    }

    pub fn floats(&self) -> &[FloatingRoot] {
        &self.floats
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
