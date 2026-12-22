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

/// Content removed from the visible workspace by a close operation. Closed
/// content remains counted as workspace-owned until a host discards it through
/// a future lifecycle operation; reopening moves it back into the visible tree.
#[derive(Clone, Debug, PartialEq)]
pub enum ClosedItem {
    Panel(PanelId),
    Group(LayoutNode),
}

impl ClosedItem {
    pub fn panel_count(&self) -> usize {
        match self {
            Self::Panel(_) => 1,
            Self::Group(node) => count_panels_in_node(node),
        }
    }
}

/// Equal placement/tiling policy used by gather and window arrangement
/// commands. `Grid2x2` uses two columns and as many rows as needed for the
/// bounded item count; exactly four items form a literal 2×2 grid.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum EqualArrangement {
    Horizontal,
    Vertical,
    Grid2x2,
}

/// Workspace topology: one main root plus bounded floating roots. Collapsed
/// and maximized projections never destroy the underlying tree. Closed items
/// are retained for reopen and remain bounded by the same panel budget.
#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    main: LayoutNode,
    floats: Vec<FloatingRoot>,
    closed: Vec<ClosedItem>,
    collapsed: BTreeSet<GroupId>,
    maximized: BTreeMap<WindowId, GroupId>,
    revision: u64,
}

impl Workspace {
    pub fn new(main: LayoutNode, floats: Vec<FloatingRoot>) -> Self {
        Self {
            main,
            floats,
            closed: Vec::new(),
            collapsed: BTreeSet::new(),
            maximized: BTreeMap::new(),
            revision: 0,
        }
    }

    pub const fn main(&self) -> &LayoutNode {
        &self.main
    }

    pub fn floats(&self) -> &[FloatingRoot] {
        &self.floats
    }

    pub fn closed_items(&self) -> &[ClosedItem] {
        &self.closed
    }

    pub fn collapsed_groups(&self) -> &BTreeSet<GroupId> {
        &self.collapsed
    }

    pub fn maximized_groups(&self) -> &BTreeMap<WindowId, GroupId> {
        &self.maximized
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
    UnknownCollapsedGroup { group: GroupId },
    UnknownMaximizedGroup { window: WindowId, group: GroupId },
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
            Self::UnknownCollapsedGroup { group } => {
                write!(
                    f,
                    "collapsed group {} is not visible in the workspace",
                    group.0
                )
            }
            Self::UnknownMaximizedGroup { window, group } => write!(
                f,
                "maximized group {} is not visible in window {}",
                group.0, window.0
            ),
        }
    }
}

impl Error for ValidationError {}

fn count_panels_in_node(node: &LayoutNode) -> usize {
    let mut count = 0usize;
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        match node {
            LayoutNode::Tabs(group) => {
                count = count.saturating_add(group.members.len());
            }
            LayoutNode::Split(group) => {
                stack.push(&group.first);
                stack.push(&group.second);
            }
        }
    }
    count
}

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
    let main_minimum = minimum_size_with_state(workspace.main(), panels, &workspace.collapsed)?;
    let mut floating_minimums = BTreeMap::new();
    for floating in workspace.floats() {
        floating_minimums.insert(
            floating.window,
            minimum_size_with_state(&floating.root, panels, &workspace.collapsed)?,
        );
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

struct StructureValidator<'a> {
    panels: &'a PanelCatalog,
    groups: BTreeSet<GroupId>,
    group_windows: BTreeMap<GroupId, WindowId>,
    owned_panels: BTreeSet<PanelId>,
    panel_count: usize,
    max_depth: usize,
}

impl<'a> StructureValidator<'a> {
    fn new(panels: &'a PanelCatalog) -> Self {
        Self {
            panels,
            groups: BTreeSet::new(),
            group_windows: BTreeMap::new(),
            owned_panels: BTreeSet::new(),
            panel_count: 0,
            max_depth: 0,
        }
    }

    fn validate_root(
        &mut self,
        root: &LayoutNode,
        window: WindowId,
        visible: bool,
    ) -> Result<(), ValidationError> {
        let mut stack = Vec::new();
        stack.push((root, 1usize));
        while let Some((node, depth)) = stack.pop() {
            if depth > MAX_DEPTH {
                return Err(ValidationError::MaxDepthExceeded {
                    group: node.group_id(),
                    depth,
                });
            }
            self.max_depth = self.max_depth.max(depth);
            match node {
                LayoutNode::Tabs(group) => {
                    self.validate_group_id(group.id, window, visible)?;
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
                        self.validate_panel(*member)?;
                    }
                }
                LayoutNode::Split(group) => {
                    self.validate_group_id(group.id, window, visible)?;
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
        Ok(())
    }

    fn validate_group_id(
        &mut self,
        group: GroupId,
        window: WindowId,
        visible: bool,
    ) -> Result<(), ValidationError> {
        if !self.groups.insert(group) {
            return Err(ValidationError::DuplicateGroup { group });
        }
        if visible {
            self.group_windows.insert(group, window);
        }
        Ok(())
    }

    fn validate_panel(&mut self, panel: PanelId) -> Result<(), ValidationError> {
        if self.panels.get(panel).is_none() {
            return Err(ValidationError::UnknownPanel { panel });
        }
        if !self.owned_panels.insert(panel) {
            return Err(ValidationError::RepeatedPanelOwnership { panel });
        }
        self.panel_count += 1;
        if self.panel_count > MAX_PANELS {
            return Err(ValidationError::TooManyPanels {
                count: self.panel_count,
            });
        }
        Ok(())
    }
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

    let mut validator = StructureValidator::new(panels);
    validator.validate_root(workspace.main(), WindowId::MAIN, true)?;
    for floating in workspace.floats() {
        validator.validate_root(&floating.root, floating.window, true)?;
    }

    let visible_groups = validator.groups.clone();
    let visible_group_windows = validator.group_windows.clone();

    for closed in workspace.closed_items() {
        match closed {
            ClosedItem::Panel(panel) => validator.validate_panel(*panel)?,
            ClosedItem::Group(node) => validator.validate_root(node, WindowId::MAIN, false)?,
        }
    }

    for group in workspace.collapsed_groups() {
        if !visible_groups.contains(group) {
            return Err(ValidationError::UnknownCollapsedGroup { group: *group });
        }
    }
    for (window, group) in workspace.maximized_groups() {
        let hidden_by_collapse = workspace
            .collapsed_groups()
            .iter()
            .any(|collapsed| workspace_group_contains(workspace, *collapsed, *group));
        if visible_group_windows.get(group) != Some(window) || hidden_by_collapse {
            return Err(ValidationError::UnknownMaximizedGroup {
                window: *window,
                group: *group,
            });
        }
    }

    Ok(StructuralSummary {
        panel_count: validator.panel_count,
        max_depth: validator.max_depth,
    })
}

fn minimum_size_with_state(
    node: &LayoutNode,
    panels: &PanelCatalog,
    collapsed: &BTreeSet<GroupId>,
) -> Result<Size, ValidationError> {
    if collapsed.contains(&node.group_id()) {
        return Ok(Size::zero());
    }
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
            let first = minimum_size_with_state(&group.first, panels, collapsed)?;
            let second = minimum_size_with_state(&group.second, panels, collapsed)?;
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

fn find_group_node(node: &LayoutNode, group_id: GroupId) -> Option<&LayoutNode> {
    if node.group_id() == group_id {
        return Some(node);
    }
    match node {
        LayoutNode::Tabs(_) => None,
        LayoutNode::Split(group) => find_group_node(&group.first, group_id)
            .or_else(|| find_group_node(&group.second, group_id)),
    }
}

fn projected_root<'a>(
    workspace: &Workspace,
    window: WindowId,
    root: &'a LayoutNode,
) -> &'a LayoutNode {
    let Some(maximized) = workspace.maximized.get(&window) else {
        return root;
    };
    find_group_node(root, *maximized).unwrap_or(root)
}

fn effective_minimum(
    workspace: &Workspace,
    window: WindowId,
    root: &LayoutNode,
    panels: &PanelCatalog,
) -> Result<Size, ValidationError> {
    minimum_size_with_state(
        projected_root(workspace, window, root),
        panels,
        &workspace.collapsed,
    )
}

/// Pure solving entry point. `main_rect` is already in logical units; use
/// [`logical_size_from_physical`] at the host boundary if needed.
pub fn solve_workspace(
    workspace: &Workspace,
    panels: &PanelCatalog,
    main_rect: Rect,
) -> Result<SolveOutcome, ValidationError> {
    validate_workspace(workspace, panels)?;
    let main_required = effective_minimum(workspace, WindowId::MAIN, workspace.main(), panels)?;
    if !fits(main_rect.size(), main_required) {
        return Ok(SolveOutcome::InsufficientSpace(InsufficientSpace {
            window: WindowId::MAIN,
            required: main_required,
            available: main_rect.size(),
        }));
    }

    for floating in workspace.floats() {
        let required = effective_minimum(workspace, floating.window, &floating.root, panels)?;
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
        projected_root(workspace, WindowId::MAIN, workspace.main()),
        panels,
        main_rect,
        WindowId::MAIN,
        &workspace.collapsed,
        &mut solution,
    )?;

    for floating in workspace.floats() {
        solve_node(
            projected_root(workspace, floating.window, &floating.root),
            panels,
            floating.rect,
            floating.window,
            &workspace.collapsed,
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
    collapsed: &BTreeSet<GroupId>,
    solution: &mut LayoutSolution,
) -> Result<(), ValidationError> {
    if collapsed.contains(&node.group_id()) {
        return Ok(());
    }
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
            let first_minimum = minimum_size_with_state(&group.first, panels, collapsed)?;
            let second_minimum = minimum_size_with_state(&group.second, panels, collapsed)?;
            let first_collapsed = collapsed.contains(&group.first.group_id());
            let second_collapsed = collapsed.contains(&group.second.group_id());
            if first_collapsed && second_collapsed {
                return Ok(());
            }
            match group.axis {
                Axis::Horizontal => {
                    let (first_width, show_splitter) = if first_collapsed {
                        (0.0, false)
                    } else if second_collapsed {
                        (rect.width(), false)
                    } else {
                        (
                            partition_length(
                                rect.width(),
                                group.ratio_bp,
                                first_minimum.width(),
                                second_minimum.width(),
                            ),
                            true,
                        )
                    };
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
                    if show_splitter {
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
                    }
                    solve_node(
                        &group.first,
                        panels,
                        first_rect,
                        window,
                        collapsed,
                        solution,
                    )?;
                    solve_node(
                        &group.second,
                        panels,
                        second_rect,
                        window,
                        collapsed,
                        solution,
                    )?;
                }
                Axis::Vertical => {
                    let (first_height, show_splitter) = if first_collapsed {
                        (0.0, false)
                    } else if second_collapsed {
                        (rect.height(), false)
                    } else {
                        (
                            partition_length(
                                rect.height(),
                                group.ratio_bp,
                                first_minimum.height(),
                                second_minimum.height(),
                            ),
                            true,
                        )
                    };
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
                    if show_splitter {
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
                    }
                    solve_node(
                        &group.first,
                        panels,
                        first_rect,
                        window,
                        collapsed,
                        solution,
                    )?;
                    solve_node(
                        &group.second,
                        panels,
                        second_rect,
                        window,
                        collapsed,
                        solution,
                    )?;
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

/// Main-window placement used when redocking a complete floating root.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RedockPlacement {
    pub target_group: GroupId,
    pub new_split_group: GroupId,
    pub axis: Axis,
    pub ratio_bp: u16,
    pub side: SplitSide,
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
    PanelAlreadyClosed {
        panel: PanelId,
    },
    GroupAlreadyClosed {
        group: GroupId,
    },
    PanelNotClosed {
        panel: PanelId,
    },
    GroupNotClosed {
        group: GroupId,
    },
    UnknownWindow {
        window: WindowId,
    },
    GroupNotInWindow {
        group: GroupId,
        window: WindowId,
    },
    GroupCollapsed {
        group: GroupId,
    },
    GroupNotCollapsed {
        group: GroupId,
    },
    WindowNotMaximized {
        window: WindowId,
    },
    NoFloatingRoots,
    ArrangementGroupCount {
        needed: usize,
        provided: usize,
    },
    InvalidArrangement {
        reason: &'static str,
    },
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
            Self::PanelAlreadyClosed { panel } => write!(f, "panel {} is already closed", panel.0),
            Self::GroupAlreadyClosed { group } => write!(f, "group {} is already closed", group.0),
            Self::PanelNotClosed { panel } => write!(f, "panel {} is not closed", panel.0),
            Self::GroupNotClosed { group } => write!(f, "group {} is not closed", group.0),
            Self::UnknownWindow { window } => write!(f, "window {} does not exist", window.0),
            Self::GroupNotInWindow { group, window } => {
                write!(f, "group {} is not visible in window {}", group.0, window.0)
            }
            Self::GroupCollapsed { group } => write!(f, "group {} is collapsed", group.0),
            Self::GroupNotCollapsed { group } => write!(f, "group {} is not collapsed", group.0),
            Self::WindowNotMaximized { window } => {
                write!(f, "window {} has no maximized group", window.0)
            }
            Self::NoFloatingRoots => f.write_str("workspace has no floating roots"),
            Self::ArrangementGroupCount { needed, provided } => write!(
                f,
                "arrangement needs {} new split group ids, got {}",
                needed, provided
            ),
            Self::InvalidArrangement { reason } => write!(f, "invalid equal arrangement: {reason}"),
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

        insert_panel_target_detached(&mut detached, panel, target)?;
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

        insert_group_target_detached(&mut detached, moved, target)?;
        self.replace_staged(detached, panels)
    }

    /// Close one visible panel while retaining it for reopen. Empty groups,
    /// unary splits and empty floating roots are pruned by the same structural
    /// rules used for moves. Closing the last visible main content is rejected.
    pub fn close_panel(
        &mut self,
        panels: &PanelCatalog,
        panel: PanelId,
    ) -> Result<(), TransactionError> {
        if closed_contains_panel(&self.workspace.closed, panel) {
            return Err(TransactionError::PanelAlreadyClosed { panel });
        }
        let mut detached = detach_workspace(&self.workspace);
        if !remove_panel_detached(&mut detached, panel) {
            return Err(TransactionError::UnknownPanel { panel });
        }
        detached.closed.push(ClosedItem::Panel(panel));
        self.replace_staged(detached, panels)
    }

    /// Close one visible group subtree while retaining the exact subtree for
    /// reopen. Projection state belonging only to that closed subtree is
    /// discarded; surviving visible groups keep their collapse/maximize state.
    pub fn close_group(
        &mut self,
        panels: &PanelCatalog,
        group: GroupId,
    ) -> Result<(), TransactionError> {
        if closed_contains_group(&self.workspace.closed, group) {
            return Err(TransactionError::GroupAlreadyClosed { group });
        }
        let mut detached = detach_workspace(&self.workspace);
        let Some(moved) = remove_group_detached(&mut detached, group) else {
            return Err(TransactionError::UnknownGroup { group });
        };
        prune_projection_state_for_closed(&mut detached, &moved);
        detached.closed.push(ClosedItem::Group(moved));
        self.replace_staged(detached, panels)
    }

    /// Reopen a closed panel at a host-selected target. The insertion uses the
    /// same validated center-tab/split/float semantics as a panel move.
    pub fn reopen_panel(
        &mut self,
        panels: &PanelCatalog,
        panel: PanelId,
        target: PanelMoveTarget,
    ) -> Result<(), TransactionError> {
        let Some(closed_index) = closed_panel_index(&self.workspace.closed, panel) else {
            return Err(TransactionError::PanelNotClosed { panel });
        };
        let mut detached = detach_workspace(&self.workspace);
        insert_panel_target_detached(&mut detached, panel, target)?;
        if closed_index < detached.closed.len() {
            detached.closed.remove(closed_index);
        }
        self.replace_staged(detached, panels)
    }

    /// Reopen a closed group subtree at a host-selected target, preserving its
    /// internal order, ratios and active tabs exactly.
    pub fn reopen_group(
        &mut self,
        panels: &PanelCatalog,
        group: GroupId,
        target: GroupMoveTarget,
    ) -> Result<(), TransactionError> {
        let Some((closed_index, moved)) = closed_group_entry(&self.workspace.closed, group) else {
            return Err(TransactionError::GroupNotClosed { group });
        };
        let mut detached = detach_workspace(&self.workspace);
        insert_group_target_detached(&mut detached, moved, target)?;
        if closed_index < detached.closed.len() {
            detached.closed.remove(closed_index);
        }
        self.replace_staged(detached, panels)
    }

    /// Collapse a visible group out of the solved content projection without
    /// destroying its subtree. Collapse is idempotent.
    pub fn collapse_group(
        &mut self,
        panels: &PanelCatalog,
        group: GroupId,
    ) -> Result<(), TransactionError> {
        if !group_exists_in_workspace(&self.workspace, group) {
            return Err(TransactionError::UnknownGroup { group });
        }
        if !self.workspace.collapsed.contains(&group)
            && group_is_projection_collapsed(&self.workspace, group)
        {
            return Err(TransactionError::GroupCollapsed { group });
        }
        let mut detached = detach_workspace(&self.workspace);
        detached.collapsed.insert(group);
        let mut maximized = detached.maximized.clone();
        maximized.retain(|_, maximized_group| {
            !workspace_group_contains(&self.workspace, group, *maximized_group)
        });
        detached.maximized = maximized;
        self.replace_staged(detached, panels)
    }

    /// Expand a previously collapsed group. The original split ratios, tabs
    /// and child structure return unchanged because collapse never removed them.
    pub fn expand_group(
        &mut self,
        panels: &PanelCatalog,
        group: GroupId,
    ) -> Result<(), TransactionError> {
        let mut detached = detach_workspace(&self.workspace);
        if !detached.collapsed.remove(&group) {
            return Err(TransactionError::GroupNotCollapsed { group });
        }
        self.replace_staged(detached, panels)
    }

    /// Maximize one visible, uncollapsed group as a reversible window-local
    /// projection. Hidden siblings remain in the tree but emit no geometry.
    pub fn maximize_group(
        &mut self,
        panels: &PanelCatalog,
        window: WindowId,
        group: GroupId,
    ) -> Result<(), TransactionError> {
        if group_window_in_workspace(&self.workspace, group) != Some(window) {
            return Err(TransactionError::GroupNotInWindow { group, window });
        }
        if group_is_projection_collapsed(&self.workspace, group) {
            return Err(TransactionError::GroupCollapsed { group });
        }
        let mut detached = detach_workspace(&self.workspace);
        detached.maximized.insert(window, group);
        self.replace_staged(detached, panels)
    }

    /// Restore a window-local maximized projection. The underlying topology is
    /// untouched, so split axes, ratios, tab order and active tabs return exactly.
    pub fn restore_window(
        &mut self,
        panels: &PanelCatalog,
        window: WindowId,
    ) -> Result<(), TransactionError> {
        let mut detached = detach_workspace(&self.workspace);
        if detached.maximized.remove(&window).is_none() {
            return Err(TransactionError::WindowNotMaximized { window });
        }
        self.replace_staged(detached, panels)
    }

    /// Redock a complete floating root beside a visible main-window group. The
    /// root subtree is preserved and the floating host is retired atomically.
    pub fn redock_window(
        &mut self,
        panels: &PanelCatalog,
        window: WindowId,
        placement: RedockPlacement,
    ) -> Result<(), TransactionError> {
        let mut detached = detach_workspace(&self.workspace);
        let Some(index) = detached
            .floats
            .iter()
            .position(|floating| floating.window == window)
        else {
            return Err(TransactionError::UnknownWindow { window });
        };
        let floating = detached.floats.remove(index);
        let Some(moved) = floating.root else {
            return Err(TransactionError::UnknownWindow { window });
        };
        let target_in_main = detached
            .main
            .as_ref()
            .and_then(|root| find_group_kind_node(root, placement.target_group))
            .is_some();
        if !target_in_main {
            return Err(TransactionError::TargetGroupNotFound {
                group: placement.target_group,
            });
        }
        if !insert_beside_detached(
            &mut detached,
            placement.target_group,
            placement.new_split_group,
            &moved,
            placement.axis,
            placement.ratio_bp,
            placement.side,
        ) {
            return Err(TransactionError::TargetGroupNotFound {
                group: placement.target_group,
            });
        }
        detached.maximized.remove(&window);
        self.replace_staged(detached, panels)
    }

    /// Gather all floating roots into equal host-supplied logical placements
    /// without changing their topology. This is a placement recovery operation,
    /// not a dock operation.
    pub fn gather_floats(
        &mut self,
        panels: &PanelCatalog,
        area: Rect,
        arrangement: EqualArrangement,
    ) -> Result<(), TransactionError> {
        if self.workspace.floats.is_empty() {
            return Err(TransactionError::NoFloatingRoots);
        }
        let rects = equal_rectangles(area, self.workspace.floats.len(), arrangement);
        let mut candidate = self.workspace.clone();
        for (floating, rect) in candidate.floats.iter_mut().zip(rects) {
            floating.rect = rect;
        }
        candidate.validate(panels)?;
        self.workspace = candidate;
        Ok(())
    }

    /// Replace one window root with an equal arrangement of its terminal tab
    /// groups, preserving each tab group's members/order/active panel. Horizontal
    /// and vertical accept two or more groups; `Grid2x2` requires exactly four.
    /// The caller supplies exactly `terminal_group_count - 1` new split IDs.
    pub fn arrange_window(
        &mut self,
        panels: &PanelCatalog,
        window: WindowId,
        arrangement: EqualArrangement,
        new_split_groups: &[GroupId],
    ) -> Result<(), TransactionError> {
        let mut detached = detach_workspace(&self.workspace);
        let root = if window == WindowId::MAIN {
            detached.main.clone()
        } else {
            detached
                .floats
                .iter()
                .find(|floating| floating.window == window)
                .and_then(|floating| floating.root.clone())
        };
        let Some(root) = root else {
            return Err(TransactionError::UnknownWindow { window });
        };
        let tiles = terminal_tab_nodes(&root);
        if tiles.len() < 2 {
            return Err(TransactionError::InvalidArrangement {
                reason: "at least two terminal tab groups are required",
            });
        }
        if arrangement == EqualArrangement::Grid2x2 && tiles.len() != 4 {
            return Err(TransactionError::InvalidArrangement {
                reason: "2x2 requires exactly four terminal tab groups",
            });
        }
        let needed = tiles.len().saturating_sub(1);
        if new_split_groups.len() != needed {
            return Err(TransactionError::ArrangementGroupCount {
                needed,
                provided: new_split_groups.len(),
            });
        }
        let arranged = build_equal_arrangement(&tiles, arrangement, new_split_groups)?;
        if window == WindowId::MAIN {
            detached.main = Some(arranged);
        } else {
            let mut replaced = false;
            for floating in &mut detached.floats {
                if floating.window == window {
                    floating.root = Some(arranged);
                    replaced = true;
                    break;
                }
            }
            if !replaced {
                return Err(TransactionError::UnknownWindow { window });
            }
        }
        prune_projection_state_to_visible(&mut detached);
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
    closed: Vec<ClosedItem>,
    collapsed: BTreeSet<GroupId>,
    maximized: BTreeMap<WindowId, GroupId>,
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
        closed: workspace.closed.clone(),
        collapsed: workspace.collapsed.clone(),
        maximized: workspace.maximized.clone(),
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
        closed: detached.closed,
        collapsed: detached.collapsed,
        maximized: detached.maximized,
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

fn insert_panel_target_detached(
    detached: &mut DetachedWorkspace,
    panel: PanelId,
    target: PanelMoveTarget,
) -> Result<(), TransactionError> {
    match target {
        PanelMoveTarget::Tabs {
            group,
            index,
            activate,
        } => {
            ensure_tab_target(detached, group)?;
            let len = tab_len_detached(detached, group).unwrap_or(0);
            if index > len {
                return Err(TransactionError::InvalidTabIndex { group, index, len });
            }
            if !insert_panel_in_tabs_detached(detached, group, panel, index, activate) {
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
            ensure_any_group_target(detached, target_group)?;
            let moved = LayoutNode::Tabs(TabGroup {
                id: new_tab_group,
                members: vec![panel],
                active: panel,
            });
            if !insert_beside_detached(
                detached,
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
    Ok(())
}

fn insert_group_target_detached(
    detached: &mut DetachedWorkspace,
    moved: LayoutNode,
    target: GroupMoveTarget,
) -> Result<(), TransactionError> {
    match target {
        GroupMoveTarget::BesideGroup {
            target_group,
            new_split_group,
            axis,
            ratio_bp,
            side,
        } => {
            ensure_any_group_target(detached, target_group)?;
            if !insert_beside_detached(
                detached,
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
    Ok(())
}

fn node_contains_panel(node: &LayoutNode, panel: PanelId) -> bool {
    match node {
        LayoutNode::Tabs(group) => group.members.contains(&panel),
        LayoutNode::Split(group) => {
            node_contains_panel(&group.first, panel) || node_contains_panel(&group.second, panel)
        }
    }
}

fn node_contains_group(node: &LayoutNode, group: GroupId) -> bool {
    if node.group_id() == group {
        return true;
    }
    match node {
        LayoutNode::Tabs(_) => false,
        LayoutNode::Split(split) => {
            node_contains_group(&split.first, group) || node_contains_group(&split.second, group)
        }
    }
}

fn closed_contains_panel(closed: &[ClosedItem], panel: PanelId) -> bool {
    closed.iter().any(|item| match item {
        ClosedItem::Panel(closed_panel) => *closed_panel == panel,
        ClosedItem::Group(node) => node_contains_panel(node, panel),
    })
}

fn closed_panel_index(closed: &[ClosedItem], panel: PanelId) -> Option<usize> {
    closed.iter().position(|item| match item {
        ClosedItem::Panel(closed_panel) => *closed_panel == panel,
        ClosedItem::Group(_) => false,
    })
}

fn closed_contains_group(closed: &[ClosedItem], group: GroupId) -> bool {
    closed.iter().any(|item| match item {
        ClosedItem::Panel(_) => false,
        ClosedItem::Group(node) => node.group_id() == group,
    })
}

fn closed_group_entry(closed: &[ClosedItem], group: GroupId) -> Option<(usize, LayoutNode)> {
    closed
        .iter()
        .enumerate()
        .find_map(|(index, item)| match item {
            ClosedItem::Panel(_) => None,
            ClosedItem::Group(node) if node.group_id() == group => Some((index, node.clone())),
            ClosedItem::Group(_) => None,
        })
}

fn group_ids_in_node(node: &LayoutNode, output: &mut BTreeSet<GroupId>) {
    output.insert(node.group_id());
    if let LayoutNode::Split(group) = node {
        group_ids_in_node(&group.first, output);
        group_ids_in_node(&group.second, output);
    }
}

fn prune_projection_state_for_closed(detached: &mut DetachedWorkspace, closed: &LayoutNode) {
    let mut closed_groups = BTreeSet::new();
    group_ids_in_node(closed, &mut closed_groups);
    detached
        .collapsed
        .retain(|group| !closed_groups.contains(group));
    detached
        .maximized
        .retain(|_, group| !closed_groups.contains(group));
}

fn group_exists_in_workspace(workspace: &Workspace, group: GroupId) -> bool {
    node_contains_group(workspace.main(), group)
        || workspace
            .floats()
            .iter()
            .any(|floating| node_contains_group(&floating.root, group))
}

fn group_window_in_workspace(workspace: &Workspace, group: GroupId) -> Option<WindowId> {
    if node_contains_group(workspace.main(), group) {
        return Some(WindowId::MAIN);
    }
    workspace
        .floats()
        .iter()
        .find_map(|floating| node_contains_group(&floating.root, group).then_some(floating.window))
}

fn workspace_group_contains(workspace: &Workspace, outer: GroupId, inner: GroupId) -> bool {
    if outer == inner {
        return true;
    }
    let outer_node = find_group_node(workspace.main(), outer).or_else(|| {
        workspace
            .floats()
            .iter()
            .find_map(|floating| find_group_node(&floating.root, outer))
    });
    outer_node.is_some_and(|node| node_contains_group(node, inner))
}

fn group_is_projection_collapsed(workspace: &Workspace, group: GroupId) -> bool {
    workspace
        .collapsed
        .iter()
        .any(|collapsed| workspace_group_contains(workspace, *collapsed, group))
}

fn visible_group_ids(detached: &DetachedWorkspace) -> BTreeSet<GroupId> {
    let mut groups = BTreeSet::new();
    if let Some(root) = detached.main.as_ref() {
        group_ids_in_node(root, &mut groups);
    }
    for floating in &detached.floats {
        if let Some(root) = floating.root.as_ref() {
            group_ids_in_node(root, &mut groups);
        }
    }
    groups
}

fn prune_projection_state_to_visible(detached: &mut DetachedWorkspace) {
    let visible = visible_group_ids(detached);
    detached.collapsed.retain(|group| visible.contains(group));
    detached
        .maximized
        .retain(|_, group| visible.contains(group));
}

fn equal_rectangles(area: Rect, count: usize, arrangement: EqualArrangement) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let (columns, rows) = match arrangement {
        EqualArrangement::Horizontal => (count, 1),
        EqualArrangement::Vertical => (1, count),
        EqualArrangement::Grid2x2 => {
            let columns = count.min(2);
            (columns, count.div_ceil(columns))
        }
    };
    (0..count)
        .map(|index| {
            let (column, row) = match arrangement {
                EqualArrangement::Horizontal => (index, 0),
                EqualArrangement::Vertical => (0, index),
                EqualArrangement::Grid2x2 => (index % columns, index / columns),
            };
            let left_fraction = column as f64 / columns as f64;
            let right_fraction = (column + 1) as f64 / columns as f64;
            let top_fraction = row as f64 / rows as f64;
            let bottom_fraction = (row + 1) as f64 / rows as f64;
            let x0 = area.x() + area.width() * left_fraction;
            let x1 = area.x() + area.width() * right_fraction;
            let y0 = area.y() + area.height() * top_fraction;
            let y1 = area.y() + area.height() * bottom_fraction;
            Rect {
                x: x0,
                y: y0,
                width: (x1 - x0).max(0.0),
                height: (y1 - y0).max(0.0),
            }
        })
        .collect()
}

fn terminal_tab_nodes(node: &LayoutNode) -> Vec<LayoutNode> {
    let mut output = Vec::new();
    collect_terminal_tab_nodes(node, &mut output);
    output
}

fn collect_terminal_tab_nodes(node: &LayoutNode, output: &mut Vec<LayoutNode>) {
    match node {
        LayoutNode::Tabs(_) => output.push(node.clone()),
        LayoutNode::Split(group) => {
            collect_terminal_tab_nodes(&group.first, output);
            collect_terminal_tab_nodes(&group.second, output);
        }
    }
}

fn build_equal_arrangement(
    tiles: &[LayoutNode],
    arrangement: EqualArrangement,
    new_split_groups: &[GroupId],
) -> Result<LayoutNode, TransactionError> {
    let mut cursor = 0usize;
    match arrangement {
        EqualArrangement::Horizontal => {
            build_balanced_arrangement(tiles, Axis::Horizontal, new_split_groups, &mut cursor)
        }
        EqualArrangement::Vertical => {
            build_balanced_arrangement(tiles, Axis::Vertical, new_split_groups, &mut cursor)
        }
        EqualArrangement::Grid2x2 => build_grid_arrangement(tiles, new_split_groups, &mut cursor),
    }
}

fn next_arrangement_group_id(
    ids: &[GroupId],
    cursor: &mut usize,
) -> Result<GroupId, TransactionError> {
    let Some(id) = ids.get(*cursor).copied() else {
        return Err(TransactionError::ArrangementGroupCount {
            needed: ids.len(),
            provided: *cursor,
        });
    };
    *cursor += 1;
    Ok(id)
}

fn arrangement_ratio(first_len: usize, total_len: usize) -> u16 {
    if total_len == 0 {
        return 5_000;
    }
    let numerator = first_len
        .saturating_mul(10_000)
        .saturating_add(total_len / 2);
    let ratio = numerator / total_len;
    ratio.clamp(1, 9_999) as u16
}

fn build_balanced_arrangement(
    tiles: &[LayoutNode],
    axis: Axis,
    ids: &[GroupId],
    cursor: &mut usize,
) -> Result<LayoutNode, TransactionError> {
    if tiles.len() == 1 {
        let Some(tile) = tiles.first() else {
            return Err(TransactionError::InvalidArrangement {
                reason: "missing arrangement tile",
            });
        };
        return Ok(tile.clone());
    }
    if tiles.is_empty() {
        return Err(TransactionError::InvalidArrangement {
            reason: "empty arrangement tile list",
        });
    }
    let split_id = next_arrangement_group_id(ids, cursor)?;
    let middle = tiles.len() / 2;
    let (first_tiles, second_tiles) = tiles.split_at(middle);
    let first = build_balanced_arrangement(first_tiles, axis, ids, cursor)?;
    let second = build_balanced_arrangement(second_tiles, axis, ids, cursor)?;
    Ok(LayoutNode::Split(SplitGroup {
        id: split_id,
        axis,
        ratio_bp: arrangement_ratio(first_tiles.len(), tiles.len()),
        first: Box::new(first),
        second: Box::new(second),
    }))
}

fn build_grid_arrangement(
    tiles: &[LayoutNode],
    ids: &[GroupId],
    cursor: &mut usize,
) -> Result<LayoutNode, TransactionError> {
    if tiles.len() != 4 {
        return Err(TransactionError::InvalidArrangement {
            reason: "2x2 requires exactly four terminal tab groups",
        });
    }
    let root_id = next_arrangement_group_id(ids, cursor)?;
    let top_id = next_arrangement_group_id(ids, cursor)?;
    let bottom_id = next_arrangement_group_id(ids, cursor)?;
    let Some(first) = tiles.first().cloned() else {
        return Err(TransactionError::InvalidArrangement {
            reason: "missing first grid tile",
        });
    };
    let Some(second) = tiles.get(1).cloned() else {
        return Err(TransactionError::InvalidArrangement {
            reason: "missing second grid tile",
        });
    };
    let Some(third) = tiles.get(2).cloned() else {
        return Err(TransactionError::InvalidArrangement {
            reason: "missing third grid tile",
        });
    };
    let Some(fourth) = tiles.get(3).cloned() else {
        return Err(TransactionError::InvalidArrangement {
            reason: "missing fourth grid tile",
        });
    };
    let top = LayoutNode::Split(SplitGroup {
        id: top_id,
        axis: Axis::Horizontal,
        ratio_bp: 5_000,
        first: Box::new(first),
        second: Box::new(second),
    });
    let bottom = LayoutNode::Split(SplitGroup {
        id: bottom_id,
        axis: Axis::Horizontal,
        ratio_bp: 5_000,
        first: Box::new(third),
        second: Box::new(fourth),
    });
    Ok(LayoutNode::Split(SplitGroup {
        id: root_id,
        axis: Axis::Vertical,
        ratio_bp: 5_000,
        first: Box::new(top),
        second: Box::new(bottom),
    }))
}
