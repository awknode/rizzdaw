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

use serde::{Deserialize, Serialize};

/// Maximum recursive group depth, counting each root group as depth one.
pub const MAX_DEPTH: usize = 8;
/// Maximum number of panel instances owned by one workspace.
pub const MAX_PANELS: usize = 64;
/// Maximum number of floating roots in addition to the main window root.
pub const MAX_FLOATING_ROOTS: usize = 8;
/// Maximum number of legacy per-panel floating hints accepted by the pure
/// reconciliation helper. Duplicate hints are suppressed, not allowed to be
/// unbounded input.
pub const MAX_LEGACY_FLOATING_HINTS: usize = 2 * MAX_PANELS;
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

/// Host-supplied monitor work area in physical pixels. `key` is an optional
/// stable display identity owned by the host; missing or duplicate identities
/// are reported rather than guessed. The pure recovery helper converts the
/// work area to logical units using `scale_percent` and never queries the OS.
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorWorkArea {
    pub key: Option<String>,
    pub physical_work_area: Rect,
    pub scale_percent: f64,
}

/// Host policy for deciding whether enough of a window title strip is visible
/// to be reached. Values are logical units. The defaults are generic chrome
/// recovery values, not panel-specific sizing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeometryRecoveryPolicy {
    pub title_height: f64,
    pub minimum_title_width: f64,
    pub minimum_title_height: f64,
}

impl Default for GeometryRecoveryPolicy {
    fn default() -> Self {
        Self {
            title_height: 24.0,
            minimum_title_width: 48.0,
            minimum_title_height: 8.0,
        }
    }
}

/// Recovery outcome explanation. Flags are deterministic and compact so hosts
/// can surface or log exactly why geometry was changed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GeometryRecoveryDiagnostics {
    pub monitor_count: usize,
    pub valid_monitor_count: usize,
    pub invalid_monitor_count: usize,
    pub preferred_key_present: bool,
    pub preferred_key_missing: bool,
    pub preferred_key_matched: bool,
    pub duplicate_preferred_key: bool,
    pub preferred_monitor_disconnected: bool,
    pub desired_was_reachable: bool,
    pub resized: bool,
    pub moved: bool,
    pub fallback_monitor_used: bool,
}

/// Bounded logical recovery result and the monitor selected for reachability.
#[derive(Clone, Debug, PartialEq)]
pub struct RecoveredWindowGeometry {
    pub rect: Rect,
    pub monitor_index: usize,
    pub monitor_key: Option<String>,
    pub diagnostics: GeometryRecoveryDiagnostics,
}

/// Geometry recovery failure. Invalid individual monitors are skipped first;
/// an error is returned only when no usable monitor or policy remains.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GeometryRecoveryError {
    InvalidPolicy { reason: &'static str },
    NoUsableMonitor,
    Geometry(GeometryError),
}

impl fmt::Display for GeometryRecoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPolicy { reason } => {
                write!(f, "invalid geometry recovery policy: {reason}")
            }
            Self::NoUsableMonitor => f.write_str("no usable monitor work area"),
            Self::Geometry(error) => write!(f, "recovered geometry is invalid: {error}"),
        }
    }
}

impl Error for GeometryRecoveryError {}

#[derive(Clone, Debug)]
struct NormalizedMonitor {
    index: usize,
    key: Option<String>,
    logical_work_area: Rect,
}

fn logical_monitor_work_area(monitor: &MonitorWorkArea) -> Option<Rect> {
    if !monitor.scale_percent.is_finite() || monitor.scale_percent <= 0.0 {
        return None;
    }
    let factor = 100.0 / monitor.scale_percent;
    Rect::new(
        monitor.physical_work_area.x() * factor,
        monitor.physical_work_area.y() * factor,
        monitor.physical_work_area.width() * factor,
        monitor.physical_work_area.height() * factor,
    )
    .ok()
    .filter(|rect| rect.width() > 0.0 && rect.height() > 0.0)
}

fn intersection_size(first: Rect, second: Rect) -> Size {
    let x0 = first.x().max(second.x());
    let y0 = first.y().max(second.y());
    let x1 = first.right().min(second.right());
    let y1 = first.bottom().min(second.bottom());
    Size {
        width: (x1 - x0).max(0.0),
        height: (y1 - y0).max(0.0),
    }
}

fn title_visibility(rect: Rect, work_area: Rect, policy: GeometryRecoveryPolicy) -> Size {
    let title_height = rect.height().min(policy.title_height);
    if rect.width() <= 0.0 || title_height <= 0.0 {
        return Size::zero();
    }
    let title = Rect {
        x: rect.x(),
        y: rect.y(),
        width: rect.width(),
        height: title_height,
    };
    intersection_size(title, work_area)
}

fn title_is_reachable(rect: Rect, work_area: Rect, policy: GeometryRecoveryPolicy) -> bool {
    let title_height = rect.height().min(policy.title_height);
    let required_width = policy.minimum_title_width.min(rect.width());
    let required_height = policy.minimum_title_height.min(title_height);
    if required_width <= 0.0 || required_height <= 0.0 {
        return false;
    }
    let visible = title_visibility(rect, work_area, policy);
    visible.width() + FIT_EPSILON >= required_width
        && visible.height() + FIT_EPSILON >= required_height
}

fn clamp_position(value: f64, minimum: f64, maximum: f64) -> f64 {
    if value < minimum {
        minimum
    } else if value > maximum {
        maximum
    } else {
        value
    }
}

/// Recover a floating-window rectangle using only host-supplied monitor work
/// areas. `desired_rect` is already logical. Monitor rectangles are physical
/// and are normalized by their own DPI scale, including negative origins. If
/// the saved title strip is already reachable, the exact rectangle is retained.
/// Otherwise the rectangle is resized no more than needed and clamped inside a
/// preferred-key match or deterministic overlap/first-monitor fallback so its
/// complete title strip is reachable.
pub fn recover_window_geometry(
    desired_rect: Rect,
    preferred_monitor_key: Option<&str>,
    monitors: &[MonitorWorkArea],
    policy: GeometryRecoveryPolicy,
) -> Result<RecoveredWindowGeometry, GeometryRecoveryError> {
    if !policy.title_height.is_finite() || policy.title_height <= 0.0 {
        return Err(GeometryRecoveryError::InvalidPolicy {
            reason: "title height must be finite and positive",
        });
    }
    if !policy.minimum_title_width.is_finite() || policy.minimum_title_width <= 0.0 {
        return Err(GeometryRecoveryError::InvalidPolicy {
            reason: "minimum title width must be finite and positive",
        });
    }
    if !policy.minimum_title_height.is_finite() || policy.minimum_title_height <= 0.0 {
        return Err(GeometryRecoveryError::InvalidPolicy {
            reason: "minimum title height must be finite and positive",
        });
    }

    let mut normalized = Vec::new();
    let mut invalid_monitor_count = 0usize;
    for (index, monitor) in monitors.iter().enumerate() {
        if let Some(logical_work_area) = logical_monitor_work_area(monitor) {
            normalized.push(NormalizedMonitor {
                index,
                key: monitor.key.clone(),
                logical_work_area,
            });
        } else {
            invalid_monitor_count += 1;
        }
    }
    if normalized.is_empty() {
        return Err(GeometryRecoveryError::NoUsableMonitor);
    }

    let matching_positions = preferred_monitor_key
        .map(|key| {
            normalized
                .iter()
                .enumerate()
                .filter_map(|(position, monitor)| {
                    (monitor.key.as_deref() == Some(key)).then_some(position)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let preferred_key_present = preferred_monitor_key.is_some();
    let preferred_key_matched = !matching_positions.is_empty();
    let duplicate_preferred_key = matching_positions.len() > 1;
    let preferred_monitor_disconnected = preferred_key_present && !preferred_key_matched;

    let diagnostics_base = |desired_was_reachable, resized, moved, fallback_monitor_used| {
        GeometryRecoveryDiagnostics {
            monitor_count: monitors.len(),
            valid_monitor_count: normalized.len(),
            invalid_monitor_count,
            preferred_key_present,
            preferred_key_missing: !preferred_key_present,
            preferred_key_matched,
            duplicate_preferred_key,
            preferred_monitor_disconnected,
            desired_was_reachable,
            resized,
            moved,
            fallback_monitor_used,
        }
    };

    let mut best_reachable = None;
    for (position, monitor) in normalized.iter().enumerate() {
        if title_is_reachable(desired_rect, monitor.logical_work_area, policy) {
            let visible = title_visibility(desired_rect, monitor.logical_work_area, policy);
            let visible_area = visible.width() * visible.height();
            let replace = best_reachable
                .as_ref()
                .is_none_or(|(_, best_area): &(usize, f64)| visible_area > *best_area);
            if replace {
                best_reachable = Some((position, visible_area));
            }
        }
    }
    if let Some((position, _)) = best_reachable {
        let monitor = &normalized[position];
        return Ok(RecoveredWindowGeometry {
            rect: desired_rect,
            monitor_index: monitor.index,
            monitor_key: monitor.key.clone(),
            diagnostics: diagnostics_base(true, false, false, false),
        });
    }

    let target_position = if let Some(position) = matching_positions.first().copied() {
        position
    } else {
        let mut best = 0usize;
        let mut best_overlap = -1.0f64;
        for (position, monitor) in normalized.iter().enumerate() {
            let overlap = intersection_size(desired_rect, monitor.logical_work_area);
            let overlap_area = overlap.width() * overlap.height();
            if overlap_area > best_overlap {
                best = position;
                best_overlap = overlap_area;
            }
        }
        best
    };
    let target = &normalized[target_position];
    let area = target.logical_work_area;

    let mut width = desired_rect.width();
    if width <= 0.0 {
        width = policy.minimum_title_width;
    }
    width = width.min(area.width());
    let mut height = desired_rect.height();
    if height <= 0.0 {
        height = policy.title_height;
    }
    height = height.min(area.height());

    let maximum_x = area.x() + (area.width() - width);
    let maximum_y = area.y() + (area.height() - height);
    let x = clamp_position(desired_rect.x(), area.x(), maximum_x);
    let y = clamp_position(desired_rect.y(), area.y(), maximum_y);
    let recovered = Rect::new(x, y, width, height).map_err(GeometryRecoveryError::Geometry)?;
    if !title_is_reachable(recovered, area, policy) {
        return Err(GeometryRecoveryError::NoUsableMonitor);
    }

    Ok(RecoveredWindowGeometry {
        rect: recovered,
        monitor_index: target.index,
        monitor_key: target.key.clone(),
        diagnostics: diagnostics_base(
            false,
            width != desired_rect.width() || height != desired_rect.height(),
            x != desired_rect.x() || y != desired_rect.y(),
            !preferred_key_matched,
        ),
    })
}

/// Complete result of proportional relocation followed by ordinary WS14
/// reachability recovery. `proportional_rect` is retained separately because
/// it may legitimately remain offscreen before recovery clamps it.
#[derive(Clone, Debug, PartialEq)]
pub struct ProportionalRelocationResult {
    pub proportional_rect: Rect,
    pub reference_monitor_index: usize,
    pub reference_monitor_key: Option<String>,
    pub recovery: RecoveredWindowGeometry,
}

/// Proportionally relocate a logical floating-window rectangle when a monitor
/// work area shrinks or its DPI scale changes. The rectangle's origin and both
/// extents are expressed as fractions of the old logical work area and mapped
/// into the reference monitor's new logical work area. The first new monitor
/// matching the old stable key is the reference; without a key, the first
/// valid new monitor is deterministic fallback. The transformed rectangle is
/// then passed through `recover_window_geometry`, so offscreen or oversized
/// results still receive WS14 reachability treatment.
pub fn relocate_window_proportionally(
    desired_rect: Rect,
    old_monitor: &MonitorWorkArea,
    new_monitors: &[MonitorWorkArea],
    policy: GeometryRecoveryPolicy,
) -> Result<ProportionalRelocationResult, GeometryRecoveryError> {
    let Some(old_area) = logical_monitor_work_area(old_monitor) else {
        return Err(GeometryRecoveryError::NoUsableMonitor);
    };

    let mut normalized_new = Vec::new();
    for (index, monitor) in new_monitors.iter().enumerate() {
        if let Some(logical_work_area) = logical_monitor_work_area(monitor) {
            normalized_new.push(NormalizedMonitor {
                index,
                key: monitor.key.clone(),
                logical_work_area,
            });
        }
    }
    if normalized_new.is_empty() {
        return Err(GeometryRecoveryError::NoUsableMonitor);
    }

    let reference_position = old_monitor
        .key
        .as_deref()
        .and_then(|key| {
            normalized_new
                .iter()
                .position(|monitor| monitor.key.as_deref() == Some(key))
        })
        .unwrap_or(0);
    let reference = &normalized_new[reference_position];
    let new_area = reference.logical_work_area;

    let width_ratio = new_area.width() / old_area.width();
    let height_ratio = new_area.height() / old_area.height();
    let proportional_rect = Rect::new(
        new_area.x() + (desired_rect.x() - old_area.x()) * width_ratio,
        new_area.y() + (desired_rect.y() - old_area.y()) * height_ratio,
        desired_rect.width() * width_ratio,
        desired_rect.height() * height_ratio,
    )
    .map_err(GeometryRecoveryError::Geometry)?;
    let recovery = recover_window_geometry(
        proportional_rect,
        old_monitor.key.as_deref(),
        new_monitors,
        policy,
    )?;

    Ok(ProportionalRelocationResult {
        proportional_rect,
        reference_monitor_index: reference.index,
        reference_monitor_key: reference.key.clone(),
        recovery,
    })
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

/// Deterministically chosen grid dimensions. Rows contain up to `columns`
/// tiles in row-major order; the final row may be partial.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct GridShape {
    pub rows: usize,
    pub columns: usize,
}

/// Choose bounded grid dimensions for up to [`MAX_PANELS`] tiles. Candidate
/// shapes are exhaustive (`1..=tile_count` columns) and scored by squared-off
/// cell aspect under the available aspect ratio plus a deterministic penalty
/// for vacant trailing cells. Exact ties choose the wider shape. This pure
/// helper is exposed so hosts can preview the same shape a grid transaction
/// will use.
pub fn choose_grid_shape(tile_count: usize, available_size: Size) -> Option<GridShape> {
    if tile_count == 0
        || tile_count > MAX_PANELS
        || available_size.width() <= 0.0
        || available_size.height() <= 0.0
    {
        return None;
    }
    let aspect = available_size.width() / available_size.height();
    if aspect == 0.0 {
        return Some(GridShape {
            rows: tile_count,
            columns: 1,
        });
    }
    if !aspect.is_finite() {
        return Some(GridShape {
            rows: 1,
            columns: tile_count,
        });
    }
    let mut best: Option<(f64, usize, usize)> = None;
    for columns in 1..=tile_count {
        let rows = tile_count.div_ceil(columns);
        let slots = rows * columns;
        let cell_aspect = aspect * rows as f64 / columns as f64;
        let vacancy_fraction = (slots - tile_count) as f64 / slots as f64;
        let score = cell_aspect.ln().abs() + 2.0 * vacancy_fraction;
        let replace = best.as_ref().is_none_or(|(best_score, best_columns, _)| {
            score < *best_score - 1e-12
                || ((score - *best_score).abs() <= 1e-12 && columns > *best_columns)
        });
        if replace {
            best = Some((score, columns, rows));
        }
    }
    best.map(|(_, columns, rows)| GridShape { rows, columns })
}

/// Host-supplied legacy migration hint that used to mean “open this panel in
/// its own floating window.” It is not authoritative once workspace topology
/// has been decoded.
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyFloatingPanelHint {
    pub panel: PanelId,
    pub legacy_window: Option<WindowId>,
    pub rect: Rect,
    pub monitor_key: Option<String>,
}

/// Why a legacy per-panel floating hint must not launch another window.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum FloatingHintSuppressionReason {
    OwnedByAuthoritativeWorkspace,
    RepeatedLegacyHint,
}

/// Suppressed legacy hint and, when applicable, the authoritative owner.
#[derive(Clone, Debug, PartialEq)]
pub struct SuppressedFloatingHint {
    pub hint: LegacyFloatingPanelHint,
    pub reason: FloatingHintSuppressionReason,
    pub authoritative_window: Option<WindowId>,
    pub authoritative_group: Option<GroupId>,
}

/// Exactly one launch required for an authoritative floating root, regardless
/// of how many legacy per-panel hints reference its members.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoritativeFloatingLaunch {
    pub window: WindowId,
    pub root_group: GroupId,
    pub rect: Rect,
    pub panels: Vec<PanelId>,
}

/// A visible authoritative tab group containing at least two distinct panels
/// that also have legacy separate-floating hints. Member order is authoritative
/// tab order, not hint order.
#[derive(Clone, Debug, PartialEq)]
pub struct JoinedHintedTabGroup {
    pub window: WindowId,
    pub group: GroupId,
    pub hinted_members: Vec<PanelId>,
}

/// Deterministic reconciliation of authoritative topology with legacy hints.
/// `preserved_hints` are panels not owned by the workspace and remain in input
/// order for host migration.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FloatingHintReconciliation {
    pub authoritative_launches: Vec<AuthoritativeFloatingLaunch>,
    pub joined_hinted_groups: Vec<JoinedHintedTabGroup>,
    pub suppressed_hints: Vec<SuppressedFloatingHint>,
    pub preserved_hints: Vec<LegacyFloatingPanelHint>,
}

/// Legacy floating-hint reconciliation boundary failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FloatingHintReconcileError {
    TooManyHints { count: usize },
}

impl fmt::Display for FloatingHintReconcileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyHints { count } => write!(
                f,
                "received {count} legacy floating hints, above {MAX_LEGACY_FLOATING_HINTS}"
            ),
        }
    }
}

impl Error for FloatingHintReconcileError {}

#[derive(Clone, Copy, Debug)]
struct AuthoritativePanelOwner {
    window: Option<WindowId>,
    group: Option<GroupId>,
}

fn authoritative_panel_owner(
    workspace: &Workspace,
    panel: PanelId,
) -> Option<AuthoritativePanelOwner> {
    if let Some(group) = group_containing_panel_in_node(workspace.main(), panel) {
        return Some(AuthoritativePanelOwner {
            window: Some(WindowId::MAIN),
            group: Some(group),
        });
    }
    for floating in workspace.floats() {
        if let Some(group) = group_containing_panel_in_node(&floating.root, panel) {
            return Some(AuthoritativePanelOwner {
                window: Some(floating.window),
                group: Some(group),
            });
        }
    }
    for item in workspace.closed_items() {
        match item {
            ClosedItem::Panel(closed_panel) if *closed_panel == panel => {
                return Some(AuthoritativePanelOwner {
                    window: None,
                    group: None,
                });
            }
            ClosedItem::Group(node) => {
                if let Some(group) = group_containing_panel_in_node(node, panel) {
                    return Some(AuthoritativePanelOwner {
                        window: None,
                        group: Some(group),
                    });
                }
            }
            ClosedItem::Panel(_) => {}
        }
    }
    None
}

fn collect_joined_hinted_groups(
    node: &LayoutNode,
    window: WindowId,
    hinted: &BTreeSet<PanelId>,
    output: &mut Vec<JoinedHintedTabGroup>,
) {
    match node {
        LayoutNode::Tabs(group) => {
            let members = group
                .members
                .iter()
                .copied()
                .filter(|panel| hinted.contains(panel))
                .collect::<Vec<_>>();
            if members.len() > 1 {
                output.push(JoinedHintedTabGroup {
                    window,
                    group: group.id,
                    hinted_members: members,
                });
            }
        }
        LayoutNode::Split(group) => {
            collect_joined_hinted_groups(&group.first, window, hinted, output);
            collect_joined_hinted_groups(&group.second, window, hinted, output);
        }
    }
}

/// Reconcile authoritative decoded topology with legacy per-panel floating
/// hints. Workspace ownership always wins: hints for panels already visible or
/// closed in the workspace are suppressed, repeated hints are suppressed once,
/// and only panels absent from the workspace are preserved for host migration.
/// Every authoritative floating root produces exactly one launch record, so a
/// joined Mixer+Devices tab cannot become two floating windows.
pub fn reconcile_legacy_floating_hints(
    workspace: &Workspace,
    hints: &[LegacyFloatingPanelHint],
) -> Result<FloatingHintReconciliation, FloatingHintReconcileError> {
    if hints.len() > MAX_LEGACY_FLOATING_HINTS {
        return Err(FloatingHintReconcileError::TooManyHints { count: hints.len() });
    }

    let mut result = FloatingHintReconciliation {
        authoritative_launches: workspace
            .floats()
            .iter()
            .map(|floating| {
                let mut panels = BTreeSet::new();
                collect_panels_in_node(&floating.root, &mut panels);
                AuthoritativeFloatingLaunch {
                    window: floating.window,
                    root_group: floating.root.group_id(),
                    rect: floating.rect,
                    panels: panels.into_iter().collect(),
                }
            })
            .collect(),
        joined_hinted_groups: Vec::new(),
        suppressed_hints: Vec::new(),
        preserved_hints: Vec::new(),
    };

    let unique_hinted = hints.iter().map(|hint| hint.panel).collect::<BTreeSet<_>>();
    collect_joined_hinted_groups(
        workspace.main(),
        WindowId::MAIN,
        &unique_hinted,
        &mut result.joined_hinted_groups,
    );
    for floating in workspace.floats() {
        collect_joined_hinted_groups(
            &floating.root,
            floating.window,
            &unique_hinted,
            &mut result.joined_hinted_groups,
        );
    }

    let mut seen = BTreeSet::new();
    for hint in hints {
        if !seen.insert(hint.panel) {
            result.suppressed_hints.push(SuppressedFloatingHint {
                hint: hint.clone(),
                reason: FloatingHintSuppressionReason::RepeatedLegacyHint,
                authoritative_window: None,
                authoritative_group: None,
            });
            continue;
        }
        if let Some(owner) = authoritative_panel_owner(workspace, hint.panel) {
            result.suppressed_hints.push(SuppressedFloatingHint {
                hint: hint.clone(),
                reason: FloatingHintSuppressionReason::OwnedByAuthoritativeWorkspace,
                authoritative_window: owner.window,
                authoritative_group: owner.group,
            });
        } else {
            result.preserved_hints.push(hint.clone());
        }
    }

    Ok(result)
}

/// Delay reasons for a workspace restore that must not be applied yet. At
/// least one reason must be true; the host still owns timers, Welcome lifetime
/// and display-event handling.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct DelayedRestoreConditions {
    pub display_topology_unavailable: bool,
    pub welcome_active: bool,
}

impl DelayedRestoreConditions {
    pub fn display_topology_unavailable() -> Self {
        Self {
            display_topology_unavailable: true,
            welcome_active: false,
        }
    }

    pub fn welcome_active() -> Self {
        Self {
            display_topology_unavailable: false,
            welcome_active: true,
        }
    }

    pub fn both() -> Self {
        Self {
            display_topology_unavailable: true,
            welcome_active: true,
        }
    }

    fn any(self) -> bool {
        self.display_topology_unavailable || self.welcome_active
    }
}

/// Lifecycle state of one delayed restore plan.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum DelayedRestoreStatus {
    Pending,
    Consumed,
    Cancelled,
}

/// Delayed restore construction failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum DelayedRestoreError {
    NoDelayCondition,
}

impl fmt::Display for DelayedRestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDelayCondition => {
                f.write_str("delayed restore requires unavailable display topology or Welcome")
            }
        }
    }
}

impl Error for DelayedRestoreError {}

/// Result of attempting to consume the payload. Only the first correctly
/// generated pending consumption yields the workspace; repeats are explicit
/// no-ops so hosts cannot launch duplicates by retrying.
#[derive(Clone, Debug, PartialEq)]
pub enum DelayedRestoreConsumeResult {
    Consumed { workspace: Workspace },
    AlreadyConsumed,
    Cancelled,
    StaleGeneration { expected: u64, actual: u64 },
}

/// Result of attempting to cancel a delayed restore plan.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum DelayedRestoreCancelResult {
    Cancelled,
    AlreadyCancelled,
    AlreadyConsumed,
    StaleGeneration { expected: u64, actual: u64 },
}

/// Explicit delayed restore plan. The model stores one immutable workspace
/// snapshot and a host session generation, but never decides when Welcome ends
/// or when display topology becomes available. Hosts call `consume` once at
/// that external transition, or `cancel` when the session becomes irrelevant.
#[derive(Clone, Debug, PartialEq)]
pub struct DelayedRestorePlan {
    workspace: Workspace,
    generation: u64,
    conditions: DelayedRestoreConditions,
    status: DelayedRestoreStatus,
}

impl DelayedRestorePlan {
    pub fn new(
        workspace: Workspace,
        generation: u64,
        conditions: DelayedRestoreConditions,
    ) -> Result<Self, DelayedRestoreError> {
        if !conditions.any() {
            return Err(DelayedRestoreError::NoDelayCondition);
        }
        Ok(Self {
            workspace,
            generation,
            conditions,
            status: DelayedRestoreStatus::Pending,
        })
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn conditions(&self) -> DelayedRestoreConditions {
        self.conditions
    }

    pub fn status(&self) -> DelayedRestoreStatus {
        self.status
    }

    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    /// Consume the payload exactly once for the matching generation. Repeated
    /// consumption is an explicit no-op rather than a duplicate payload.
    pub fn consume(&mut self, generation: u64) -> DelayedRestoreConsumeResult {
        if generation != self.generation {
            return DelayedRestoreConsumeResult::StaleGeneration {
                expected: self.generation,
                actual: generation,
            };
        }
        match self.status {
            DelayedRestoreStatus::Pending => {
                self.status = DelayedRestoreStatus::Consumed;
                DelayedRestoreConsumeResult::Consumed {
                    workspace: self.workspace.clone(),
                }
            }
            DelayedRestoreStatus::Consumed => DelayedRestoreConsumeResult::AlreadyConsumed,
            DelayedRestoreStatus::Cancelled => DelayedRestoreConsumeResult::Cancelled,
        }
    }

    /// Cancel the plan for the matching generation. Repeated cancellation is
    /// idempotent; cancellation after consumption is explicit and does not
    /// retract the already consumed payload.
    pub fn cancel(&mut self, generation: u64) -> DelayedRestoreCancelResult {
        if generation != self.generation {
            return DelayedRestoreCancelResult::StaleGeneration {
                expected: self.generation,
                actual: generation,
            };
        }
        match self.status {
            DelayedRestoreStatus::Pending => {
                self.status = DelayedRestoreStatus::Cancelled;
                DelayedRestoreCancelResult::Cancelled
            }
            DelayedRestoreStatus::Consumed => DelayedRestoreCancelResult::AlreadyConsumed,
            DelayedRestoreStatus::Cancelled => DelayedRestoreCancelResult::AlreadyCancelled,
        }
    }
}

/// Workspace topology: one main root plus bounded floating roots. Collapsed
/// and maximized projections never destroy the underlying tree. Closed items
/// are retained for reopen and remain bounded by the same panel budget. For
/// interaction hit-testing, later floating roots are treated as frontmost.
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
            base_workspace: self.clone(),
            workspace: self.clone(),
        }
    }

    pub fn validate(&self, panels: &PanelCatalog) -> Result<WorkspaceMetrics, ValidationError> {
        validate_workspace(self, panels)
    }

    /// Validate a whole-tab-group stack move without changing topology. The
    /// result exposes the exact panels, selected tab, destination index and
    /// floating-window retirement that the corresponding transaction will use.
    pub fn preflight_tab_group_stack_move(
        &self,
        request: TabGroupStackMoveRequest,
    ) -> Result<TabGroupStackMovePreflight, TransactionError> {
        if request.source_group == request.target_group {
            return Err(TransactionError::InvalidTabGroupMove {
                reason: "source and target groups must differ",
            });
        }
        let find_in_windows = |group| {
            if let Some(node) = find_group_node(self.main(), group) {
                return Some((WindowId::MAIN, node));
            }
            self.floats.iter().find_map(|floating| {
                find_group_node(&floating.root, group).map(|node| (floating.window, node))
            })
        };
        let Some((source_window, source_node)) = find_in_windows(request.source_group) else {
            return Err(TransactionError::UnknownGroup {
                group: request.source_group,
            });
        };
        let Some((target_window, target_node)) = find_in_windows(request.target_group) else {
            return Err(TransactionError::UnknownGroup {
                group: request.target_group,
            });
        };
        if group_is_projection_collapsed(self, request.source_group) {
            return Err(TransactionError::GroupCollapsed {
                group: request.source_group,
            });
        }
        if group_is_projection_collapsed(self, request.target_group) {
            return Err(TransactionError::GroupCollapsed {
                group: request.target_group,
            });
        }
        let LayoutNode::Tabs(source) = source_node else {
            return Err(TransactionError::InvalidTabGroupMove {
                reason: "source group is not a tab group",
            });
        };
        let LayoutNode::Tabs(target) = target_node else {
            return Err(TransactionError::TargetNotTabGroup {
                group: request.target_group,
            });
        };
        if request.index > target.members.len() {
            return Err(TransactionError::InvalidTabIndex {
                group: request.target_group,
                index: request.index,
                len: target.members.len(),
            });
        }
        let retires_window = (source_window != WindowId::MAIN)
            .then(|| {
                self.floats.iter().find_map(|floating| {
                    (floating.window == source_window
                        && floating.root.group_id() == request.source_group)
                        .then_some(floating.window)
                })
            })
            .flatten();
        Ok(TabGroupStackMovePreflight {
            source_window,
            target_window,
            moved_panels: source.members.clone(),
            active_panel: source.active,
            index: request.index,
            retires_window,
        })
    }

    /// Validate a split-subtree move to a complete window edge without
    /// changing topology. The returned target is the current window root, so
    /// descendants, collapsed projections and depth are interpreted against
    /// the same tree the transaction will use.
    pub fn preflight_group_edge_move(
        &self,
        request: GroupEdgeMoveRequest,
    ) -> Result<GroupEdgeMovePreflight, TransactionError> {
        if request.ratio_bp == 0 || request.ratio_bp >= 10_000 {
            return Err(TransactionError::Validation(
                ValidationError::InvalidSplitRatio {
                    group: request.new_split_group,
                    ratio_bp: request.ratio_bp,
                },
            ));
        }
        let find_in_windows = |group| {
            if let Some(node) = find_group_node(self.main(), group) {
                return Some((WindowId::MAIN, node));
            }
            self.floats.iter().find_map(|floating| {
                find_group_node(&floating.root, group).map(|node| (floating.window, node))
            })
        };
        let Some((source_window, source_node)) = find_in_windows(request.group) else {
            return Err(TransactionError::UnknownGroup {
                group: request.group,
            });
        };
        if !matches!(source_node, LayoutNode::Split(_)) {
            return Err(TransactionError::InvalidGroupMove {
                reason: "edge move source is not a split subtree",
            });
        }
        let target_root = if request.target_window == WindowId::MAIN {
            Some(self.main())
        } else {
            self.floats
                .iter()
                .find(|floating| floating.window == request.target_window)
                .map(|floating| &floating.root)
        };
        let Some(target_root) = target_root else {
            return Err(TransactionError::UnknownWindow {
                window: request.target_window,
            });
        };
        let target_group = target_root.group_id();
        if group_is_projection_collapsed(self, request.group) {
            return Err(TransactionError::GroupCollapsed {
                group: request.group,
            });
        }
        if group_is_projection_collapsed(self, target_group) {
            return Err(TransactionError::GroupCollapsed {
                group: target_group,
            });
        }
        if workspace_group_contains(self, request.group, target_group) {
            return Err(TransactionError::InvalidGroupMove {
                reason: "target window root is inside the moving subtree",
            });
        }
        let (axis, side) = match request.edge {
            DropEdge::Left => (Axis::Horizontal, SplitSide::First),
            DropEdge::Right => (Axis::Horizontal, SplitSide::Second),
            DropEdge::Top => (Axis::Vertical, SplitSide::First),
            DropEdge::Bottom => (Axis::Vertical, SplitSide::Second),
        };
        let retires_window = (source_window != WindowId::MAIN)
            .then(|| {
                self.floats.iter().find_map(|floating| {
                    (floating.window == source_window && floating.root.group_id() == request.group)
                        .then_some(floating.window)
                })
            })
            .flatten();
        Ok(GroupEdgeMovePreflight {
            source_window,
            target_window: request.target_window,
            target_group,
            axis,
            side,
            retires_window,
        })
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

/// Solved interaction geometry for one visible split group.
///
/// `extent` is the complete rectangle allocated to the split subtree before it
/// is divided. `actual_center`, `legal_start` and `legal_end` are absolute
/// logical coordinates along the split axis. The legal interval is derived from
/// the solved first/second subtree minima in the same units and order used by
/// the solver. `hit_rect` is present only when both immediate children are
/// visible; collapsed splits remain represented by their extent but are pinned
/// at the hidden boundary and cannot be dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitGroupGeometry {
    pub group: GroupId,
    pub window: WindowId,
    pub axis: Axis,
    pub ratio_bp: u16,
    pub extent: Rect,
    pub hit_rect: Option<Rect>,
    pub actual_center: f64,
    pub legal_start: f64,
    pub legal_end: f64,
    pub hit_thickness: f64,
}

impl SplitGroupGeometry {
    fn extent_start(self) -> f64 {
        match self.axis {
            Axis::Horizontal => self.extent.x(),
            Axis::Vertical => self.extent.y(),
        }
    }

    /// Length of the split extent along its axis.
    pub fn extent_length(self) -> f64 {
        match self.axis {
            Axis::Horizontal => self.extent.width(),
            Axis::Vertical => self.extent.height(),
        }
    }

    /// True when the legal interval has no useful travel, including collapsed
    /// splitters and splits whose child minima exactly consume the extent.
    pub fn pinned(self) -> bool {
        self.hit_rect.is_none() || self.legal_end - self.legal_start <= FIT_EPSILON
    }

    /// Clamp a pointer coordinate on the split axis to the legal interval.
    /// Non-finite input and pinned splits keep the actual center unchanged.
    pub fn clamped_pointer_center(self, pointer: f64) -> f64 {
        if !pointer.is_finite() || self.pinned() {
            return self.actual_center;
        }
        if pointer < self.legal_start {
            self.legal_start
        } else if pointer > self.legal_end {
            self.legal_end
        } else {
            pointer
        }
    }

    fn ratio_at_center(self, center: f64) -> u16 {
        let length = self.extent_length();
        if length <= 0.0 || !length.is_finite() || !center.is_finite() {
            return self.ratio_bp;
        }
        let ratio = ((center - self.extent_start()) / length * 10_000.0).round();
        if !ratio.is_finite() {
            return self.ratio_bp;
        }
        (ratio as i32).clamp(1, 9_999) as u16
    }

    /// Convert a pointer coordinate on the split axis into a clamped preferred
    /// ratio. This is a pure conversion; executing the returned value remains a
    /// normal `SetSplitRatio` command in the host transaction.
    pub fn clamped_pointer_ratio(self, pointer: f64) -> u16 {
        if self.pinned() {
            return self.ratio_bp;
        }
        self.ratio_at_center(self.clamped_pointer_center(pointer))
    }

    /// Step the preferred ratio by basis points while respecting the solved
    /// legal interval. A pinned split returns its current ratio, making the
    /// no-op explicit before a host creates or commits a transaction.
    pub fn stepped_ratio_bp(self, direction: SplitStepDirection, step_bp: u16) -> u16 {
        if step_bp == 0 || self.pinned() {
            return self.ratio_bp;
        }
        let minimum = self.ratio_at_center(self.legal_start);
        let maximum = self.ratio_at_center(self.legal_end);
        if minimum >= maximum {
            return self.ratio_bp;
        }
        let current = self.ratio_bp.clamp(minimum, maximum);
        match direction {
            SplitStepDirection::Decrease => current.saturating_sub(step_bp).max(minimum),
            SplitStepDirection::Increase => current.saturating_add(step_bp).min(maximum),
        }
    }
}

/// Complete deterministic geometry output.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutSolution {
    pub panels: Vec<PanelRect>,
    pub splitters: Vec<SplitterRect>,
    pub split_groups: Vec<SplitGroupGeometry>,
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

    /// Find solved split interaction geometry by its window/group key.
    pub fn split_group_geometry(
        &self,
        window: WindowId,
        group: GroupId,
    ) -> Option<SplitGroupGeometry> {
        self.split_groups
            .iter()
            .copied()
            .find(|entry| entry.window == window && entry.group == group)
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

fn push_split_group_geometry(
    solution: &mut LayoutSolution,
    group: &SplitGroup,
    window: WindowId,
    extent: Rect,
    boundary: f64,
    minima: (Size, Size),
    hit_rect: Option<Rect>,
) {
    let (first_minimum, second_minimum) = minima;
    let (start, length, first_axis_minimum, second_axis_minimum) = match group.axis {
        Axis::Horizontal => (
            extent.x(),
            extent.width(),
            first_minimum.width(),
            second_minimum.width(),
        ),
        Axis::Vertical => (
            extent.y(),
            extent.height(),
            first_minimum.height(),
            second_minimum.height(),
        ),
    };
    let (legal_start, legal_end) = if hit_rect.is_some() {
        let first_floor = first_axis_minimum.min(length);
        let mut first_ceiling = length - second_axis_minimum;
        if first_ceiling < first_floor {
            first_ceiling = first_floor;
        }
        (start + first_floor, start + first_ceiling)
    } else {
        (boundary, boundary)
    };
    solution.split_groups.push(SplitGroupGeometry {
        group: group.id,
        window,
        axis: group.axis,
        ratio_bp: group.ratio_bp,
        extent,
        hit_rect,
        actual_center: boundary,
        legal_start,
        legal_end,
        hit_thickness: SPLITTER_HIT_THICKNESS,
    });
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
                    let hit_rect = if show_splitter {
                        Some(Rect {
                            x: boundary_x - SPLITTER_HIT_THICKNESS * 0.5,
                            y: rect.y(),
                            width: SPLITTER_HIT_THICKNESS,
                            height: rect.height(),
                        })
                    } else {
                        None
                    };
                    if let Some(hit_rect) = hit_rect {
                        solution.splitters.push(SplitterRect {
                            group: group.id,
                            window,
                            axis: group.axis,
                            ratio_bp: group.ratio_bp,
                            rect: hit_rect,
                        });
                    }
                    push_split_group_geometry(
                        solution,
                        group,
                        window,
                        rect,
                        boundary_x,
                        (first_minimum, second_minimum),
                        hit_rect,
                    );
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
                    let hit_rect = if show_splitter {
                        Some(Rect {
                            x: rect.x(),
                            y: boundary_y - SPLITTER_HIT_THICKNESS * 0.5,
                            width: rect.width(),
                            height: SPLITTER_HIT_THICKNESS,
                        })
                    } else {
                        None
                    };
                    if let Some(hit_rect) = hit_rect {
                        solution.splitters.push(SplitterRect {
                            group: group.id,
                            window,
                            axis: group.axis,
                            ratio_bp: group.ratio_bp,
                            rect: hit_rect,
                        });
                    }
                    push_split_group_geometry(
                        solution,
                        group,
                        window,
                        rect,
                        boundary_y,
                        (first_minimum, second_minimum),
                        hit_rect,
                    );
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

/// Request for deterministic gather-to-main. The current target subtree becomes
/// the first in-order tile, followed by each selected floating root in the
/// caller-supplied window order. Every selected root is moved as a whole, so
/// its internal group IDs, split ratios, tab order and active tabs are preserved.
/// `new_split_groups` must contain exactly `windows.len()` fresh IDs for the
/// arrangement that joins the target and gathered subtrees.
#[derive(Clone, Debug, PartialEq)]
pub struct GatherToMainRequest {
    pub windows: Vec<WindowId>,
    pub target_group: GroupId,
    pub axis: Axis,
    pub new_split_groups: Vec<GroupId>,
}

/// Request for arranging the terminal tab groups already owned by one target
/// subtree into a grid. `groups` supplies the desired row-major order and must
/// be exactly the target subtree's terminal tab groups as a set; duplicates or
/// missing/extra groups are rejected before mutation, so panels are never
/// duplicated. `available_size` is the host-supplied logical target extent used
/// both for aspect-aware shape selection and minimum-size refusal.
/// `new_split_groups` must contain exactly `groups.len() - 1` fresh IDs.
#[derive(Clone, Debug, PartialEq)]
pub struct GridArrangementRequest {
    pub window: WindowId,
    pub target_group: GroupId,
    pub groups: Vec<GroupId>,
    pub available_size: Size,
    pub new_split_groups: Vec<GroupId>,
}

/// Request to move every tab owned by one existing tab group into another
/// existing tab group. `index` is interpreted in the target group after source
/// removal; because source and target must be distinct tab groups, it is the
/// target's current insertion position. The source member order is inserted as
/// one contiguous block and the source active tab becomes the destination
/// active tab, preserving the selected tab through the move.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct TabGroupStackMoveRequest {
    pub source_group: GroupId,
    pub target_group: GroupId,
    pub index: usize,
}

/// Pure preflight result for a tab-group stack move. `retires_window` is the
/// floating window that will disappear because the source group is its final
/// visible root. No geometry or topology is speculatively changed by computing
/// this value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TabGroupStackMovePreflight {
    pub source_window: WindowId,
    pub target_window: WindowId,
    pub moved_panels: Vec<PanelId>,
    pub active_panel: PanelId,
    pub index: usize,
    pub retires_window: Option<WindowId>,
}

/// Request to move an existing split subtree to a whole-window edge. The edge
/// determines the split axis and whether the moved subtree is first or second:
/// left/top place it first; right/bottom place it second. `ratio_bp` is the
/// preferred first-child share of the new edge split in basis points.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct GroupEdgeMoveRequest {
    pub group: GroupId,
    pub target_window: WindowId,
    pub edge: DropEdge,
    pub new_split_group: GroupId,
    pub ratio_bp: u16,
}

/// Pure preflight result for moving a split subtree to a window edge.
/// `target_group` is the current root group of the target window, so the new
/// split wraps the complete window contents rather than a speculative half.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct GroupEdgeMovePreflight {
    pub source_window: WindowId,
    pub target_window: WindowId,
    pub target_group: GroupId,
    pub axis: Axis,
    pub side: SplitSide,
    pub retires_window: Option<WindowId>,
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
    WorkspaceBaseMismatch,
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
    TargetNotSplitGroup {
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
    InvalidGather {
        reason: &'static str,
    },
    InvalidTabGroupMove {
        reason: &'static str,
    },
    InvalidGroupMove {
        reason: &'static str,
    },
    InvalidGeometryPreview {
        reason: &'static str,
    },
    InvalidProviderRestoration {
        reason: &'static str,
    },
    ReopenFallbackFailed {
        preferred: Box<TransactionError>,
        fallback: Box<TransactionError>,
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
            Self::WorkspaceBaseMismatch => f.write_str(
                "transaction base revision matches, but the target workspace topology differs",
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
            Self::TargetNotSplitGroup { group } => {
                write!(f, "target group {} is not a split group", group.0)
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
            Self::InvalidGather { reason } => write!(f, "invalid gather-to-main: {reason}"),
            Self::InvalidTabGroupMove { reason } => {
                write!(f, "invalid tab-group stack move: {reason}")
            }
            Self::InvalidGroupMove { reason } => write!(f, "invalid group move: {reason}"),
            Self::InvalidGeometryPreview { reason } => {
                write!(f, "invalid geometry preview: {reason}")
            }
            Self::InvalidProviderRestoration { reason } => {
                write!(f, "invalid provider restoration: {reason}")
            }
            Self::ReopenFallbackFailed {
                preferred,
                fallback,
            } => write!(
                f,
                "reopen failed at preferred destination ({preferred}) and fallback ({fallback})"
            ),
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

/// Solver-staged geometry for one requested group after a command plan.
/// `panel_rects` contains only visible solved panels owned by that group's
/// subtree. A collapsed or otherwise hidden group therefore has an empty list
/// and no bounding rectangle, while `topology_window` still identifies where
/// the hidden topology resides when it exists.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupRectanglesPreview {
    pub group: GroupId,
    pub topology_window: Option<WindowId>,
    pub bounding_rect: Option<Rect>,
    pub panel_rects: Vec<PanelRect>,
}

/// Complete solver-staged plan preview plus extracted per-group rectangles.
/// The outcome is retained so hosts can distinguish insufficient space from a
/// hidden group instead of inferring it from empty rectangles.
#[derive(Clone, Debug, PartialEq)]
pub struct MovedGroupPlanPreview {
    pub outcome: SolveOutcome,
    pub groups: Vec<GroupRectanglesPreview>,
}

/// Owned revision-checked workspace transaction.
///
/// A transaction clones the base workspace. `preview` solves the staged clone,
/// `cancel` drops it, and `commit` validates it before atomically replacing the
/// target workspace if its revision still equals `base_revision` and its value
/// still equals the exact base topology. This rejects wrong-document commits
/// that merely reuse the same revision number.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceTransaction {
    base_revision: u64,
    base_workspace: Workspace,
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

    /// Move a visible split subtree to a complete edge of an existing window.
    /// The subtree is detached and reinserted unchanged beside the current
    /// window root. Collapsed source/target projections and ancestor cycles
    /// are rejected before removal; depth or duplicate-ID failures are rejected
    /// by validation of the candidate, leaving the staged workspace unchanged.
    pub fn move_group_to_window_edge(
        &mut self,
        panels: &PanelCatalog,
        request: GroupEdgeMoveRequest,
    ) -> Result<(), TransactionError> {
        let preflight = self.workspace.preflight_group_edge_move(request)?;
        self.move_group(
            panels,
            request.group,
            GroupMoveTarget::BesideGroup {
                target_group: preflight.target_group,
                new_split_group: request.new_split_group,
                axis: preflight.axis,
                ratio_bp: request.ratio_bp,
                side: preflight.side,
            },
        )
    }

    /// Move every member of one visible tab group into another visible tab
    /// group as a contiguous ordered block. The source active tab becomes the
    /// destination active tab. Empty source structure is pruned by normal
    /// structural rules; if it was the final root of a floating window, that
    /// float is retired by reassembly. All mutation occurs on the candidate
    /// clone, so any validation failure leaves the staged workspace unchanged.
    pub fn move_tab_group_into_stack(
        &mut self,
        panels: &PanelCatalog,
        request: TabGroupStackMoveRequest,
    ) -> Result<(), TransactionError> {
        let preflight = self.workspace.preflight_tab_group_stack_move(request)?;
        let mut detached = detach_workspace(&self.workspace);
        for panel in &preflight.moved_panels {
            if !remove_panel_detached(&mut detached, *panel) {
                return Err(TransactionError::UnknownPanel { panel: *panel });
            }
        }
        for (offset, panel) in preflight.moved_panels.iter().copied().enumerate() {
            insert_panel_target_detached(
                &mut detached,
                panel,
                PanelMoveTarget::Tabs {
                    group: request.target_group,
                    index: preflight.index + offset,
                    activate: false,
                },
            )?;
        }
        if !activate_panel_detached(&mut detached, preflight.active_panel) {
            return Err(TransactionError::UnknownPanel {
                panel: preflight.active_panel,
            });
        }
        self.replace_staged(detached, panels)
    }

    /// Activate one visible panel in its tab group without moving it. Closed
    /// panels are not visible activation targets; hidden/collapsed groups are
    /// rejected so focus cannot resolve to invisible content.
    pub fn activate_tab(
        &mut self,
        panels: &PanelCatalog,
        panel: PanelId,
    ) -> Result<(), TransactionError> {
        let Some(group) = group_containing_panel_in_workspace(&self.workspace, panel) else {
            return Err(TransactionError::UnknownPanel { panel });
        };
        if group_is_projection_collapsed(&self.workspace, group) {
            return Err(TransactionError::GroupCollapsed { group });
        }
        let mut detached = detach_workspace(&self.workspace);
        if !activate_panel_detached(&mut detached, panel) {
            return Err(TransactionError::UnknownPanel { panel });
        }
        self.replace_staged(detached, panels)
    }

    /// Set a visible split group's preferred ratio in basis points. Validation
    /// rejects zero and 10_000 before staged mutation; host minima still take
    /// precedence when the workspace is solved.
    pub fn set_split_ratio(
        &mut self,
        panels: &PanelCatalog,
        group: GroupId,
        ratio_bp: u16,
    ) -> Result<(), TransactionError> {
        if !group_exists_in_workspace(&self.workspace, group) {
            return Err(TransactionError::UnknownGroup { group });
        }
        if group_is_projection_collapsed(&self.workspace, group) {
            return Err(TransactionError::GroupCollapsed { group });
        }
        let mut detached = detach_workspace(&self.workspace);
        match set_split_ratio_detached(&mut detached, group, ratio_bp) {
            Some(true) => self.replace_staged(detached, panels),
            Some(false) => Err(TransactionError::TargetNotSplitGroup { group }),
            None => Err(TransactionError::UnknownGroup { group }),
        }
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

    /// Reopen a closed panel at its prior host destination, falling back to a
    /// host-supplied default when the prior destination or its complete
    /// validated result is invalid. Each destination is tried independently in
    /// a fresh candidate; failure of both candidates is atomic and reports both
    /// precise errors.
    pub fn reopen_panel_with_fallback(
        &mut self,
        panels: &PanelCatalog,
        request: ReopenPanelWithFallbackRequest,
    ) -> Result<ReopenPanelWithFallbackReport, TransactionError> {
        if !closed_contains_panel(&self.workspace.closed, request.panel) {
            return Err(TransactionError::PanelNotClosed {
                panel: request.panel,
            });
        }
        let preferred_error =
            match self.try_reopen_panel_target(panels, request.panel, request.preferred) {
                Ok(()) => {
                    return Ok(ReopenPanelWithFallbackReport {
                        used: ReopenDestinationUsed::Preferred,
                    });
                }
                Err(error) => error,
            };
        let fallback_error =
            match self.try_reopen_panel_target(panels, request.panel, request.fallback) {
                Ok(()) => {
                    return Ok(ReopenPanelWithFallbackReport {
                        used: ReopenDestinationUsed::Fallback,
                    });
                }
                Err(error) => error,
            };
        Err(TransactionError::ReopenFallbackFailed {
            preferred: Box::new(preferred_error),
            fallback: Box::new(fallback_error),
        })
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

    /// Gather selected floating roots into the main window as whole preserved
    /// subtrees. The target subtree remains first in deterministic in-order
    /// arrangement order, followed by the selected floating roots in request
    /// order. The complete candidate is validated once before staging, so depth,
    /// duplicate-ID or other overflow failures leave the transaction unchanged.
    pub fn gather_to_main(
        &mut self,
        panels: &PanelCatalog,
        request: &GatherToMainRequest,
    ) -> Result<(), TransactionError> {
        if request.windows.is_empty() {
            return Err(TransactionError::InvalidGather {
                reason: "at least one floating window is required",
            });
        }
        let mut unique_windows = BTreeSet::new();
        for window in &request.windows {
            if *window == WindowId::MAIN {
                return Err(TransactionError::InvalidGather {
                    reason: "main window cannot be gathered into itself",
                });
            }
            if !unique_windows.insert(*window) {
                return Err(TransactionError::InvalidGather {
                    reason: "duplicate floating window selection",
                });
            }
        }
        if request.new_split_groups.len() != request.windows.len() {
            return Err(TransactionError::ArrangementGroupCount {
                needed: request.windows.len(),
                provided: request.new_split_groups.len(),
            });
        }
        if !node_contains_group(self.workspace.main(), request.target_group) {
            return Err(TransactionError::TargetGroupNotFound {
                group: request.target_group,
            });
        }
        if group_is_projection_collapsed(&self.workspace, request.target_group) {
            return Err(TransactionError::GroupCollapsed {
                group: request.target_group,
            });
        }

        let mut detached = detach_workspace(&self.workspace);
        let mut tiles = Vec::with_capacity(request.windows.len() + 1);
        let Some(target_node) = detached
            .main
            .as_ref()
            .and_then(|root| find_group_node(root, request.target_group).cloned())
        else {
            return Err(TransactionError::TargetGroupNotFound {
                group: request.target_group,
            });
        };
        tiles.push(target_node);
        for window in &request.windows {
            let Some(floating) = detached
                .floats
                .iter()
                .find(|floating| floating.window == *window)
            else {
                return Err(TransactionError::UnknownWindow { window: *window });
            };
            let Some(root) = floating.root.clone() else {
                return Err(TransactionError::UnknownWindow { window: *window });
            };
            tiles.push(root);
        }

        let mut cursor = 0usize;
        let arranged = build_balanced_arrangement(
            &tiles,
            request.axis,
            &request.new_split_groups,
            &mut cursor,
        )?;
        let Some(main) = detached.main.as_mut() else {
            return Err(TransactionError::EmptyMainWorkspace);
        };
        let mut replacement = Some(arranged);
        if !replace_group_node_in_place(main, request.target_group, &mut replacement) {
            return Err(TransactionError::TargetGroupNotFound {
                group: request.target_group,
            });
        }
        detached
            .floats
            .retain(|floating| !request.windows.contains(&floating.window));
        for window in &request.windows {
            detached.maximized.remove(window);
        }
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

    /// Equalize split ratios inside one visible subtree as a single validated
    /// transaction operation. Terminal leaf counts ignore collapsed subtrees so
    /// visible tiles receive equal area across uneven leaf counts and orthogonal
    /// splits. Fully hidden branches keep their existing ratios; the topology,
    /// collapsed/maximized state, tab order and group IDs are not rebuilt.
    /// A tab-only subtree is an explicit successful no-op.
    pub fn equalize_subtree(
        &mut self,
        panels: &PanelCatalog,
        group: GroupId,
    ) -> Result<(), TransactionError> {
        if !group_exists_in_workspace(&self.workspace, group) {
            return Err(TransactionError::UnknownGroup { group });
        }
        if group_is_projection_collapsed(&self.workspace, group) {
            return Err(TransactionError::GroupCollapsed { group });
        }
        let mut detached = detach_workspace(&self.workspace);
        let mut changed = false;
        if let Some(root) = detached.main.as_mut() {
            changed = equalize_subtree_in_node(root, group, &detached.collapsed);
        }
        if !changed {
            for floating in &mut detached.floats {
                if let Some(root) = floating.root.as_mut() {
                    changed = equalize_subtree_in_node(root, group, &detached.collapsed);
                    if changed {
                        break;
                    }
                }
            }
        }
        if !changed {
            return Err(TransactionError::UnknownGroup { group });
        }
        self.replace_staged(detached, panels)
    }

    /// Equalize every split ratio in one complete window root as a single
    /// validated transaction operation. Floating windows are independent; the
    /// operation never crosses window boundaries or alters hidden/closed items.
    pub fn equalize_window(
        &mut self,
        panels: &PanelCatalog,
        window: WindowId,
    ) -> Result<(), TransactionError> {
        let mut detached = detach_workspace(&self.workspace);
        let changed = if window == WindowId::MAIN {
            detached.main.as_mut().is_some_and(|root| {
                equalize_node_ratios(root, &detached.collapsed);
                true
            })
        } else {
            detached
                .floats
                .iter_mut()
                .find(|floating| floating.window == window)
                .and_then(|floating| floating.root.as_mut())
                .is_some_and(|root| {
                    equalize_node_ratios(root, &detached.collapsed);
                    true
                })
        };
        if !changed {
            return Err(TransactionError::UnknownWindow { window });
        }
        self.replace_staged(detached, panels)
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

    /// Restore panels whose providers have been added since an original decode.
    /// Processing is sorted by panel ID, all insertion targets use
    /// `activate = false`, and every change is built in one candidate before
    /// validation. Still-missing or kind-mismatched panels are deferred rather
    /// than failing restoration of panels that are now available.
    pub fn restore_provider_additions(
        &mut self,
        panels: &PanelCatalog,
        request: &ProviderRestorationRequest,
    ) -> Result<ProviderRestorationReport, TransactionError> {
        if request.diagnostics.is_empty() {
            return Err(TransactionError::InvalidProviderRestoration {
                reason: "at least one diagnostic is required",
            });
        }
        if request.diagnostics.len() > MAX_PANELS || request.destinations.len() > MAX_PANELS {
            return Err(TransactionError::InvalidProviderRestoration {
                reason: "restoration input exceeds panel bound",
            });
        }
        let mut diagnostic_ids = BTreeSet::new();
        for fact in &request.diagnostics {
            if !diagnostic_ids.insert(fact.panel) {
                return Err(TransactionError::InvalidProviderRestoration {
                    reason: "duplicate restoration diagnostic",
                });
            }
        }
        let mut destinations = BTreeMap::new();
        for destination in &request.destinations {
            if !diagnostic_ids.contains(&destination.panel) {
                return Err(TransactionError::InvalidProviderRestoration {
                    reason: "destination has no matching diagnostic",
                });
            }
            if destinations
                .insert(destination.panel, destination.target)
                .is_some()
            {
                return Err(TransactionError::InvalidProviderRestoration {
                    reason: "duplicate restoration destination",
                });
            }
        }

        let mut ordered = request.diagnostics.clone();
        ordered.sort_by_key(|fact| fact.panel);
        let mut actions = Vec::new();
        let mut restored_panels = Vec::new();
        let mut already_present_panels = Vec::new();
        let mut deferred_panels = Vec::new();
        for fact in &ordered {
            let now_available = panels
                .get(fact.panel)
                .is_some_and(|spec| spec.kind == fact.serialized_kind);
            if !now_available {
                deferred_panels.push(fact.panel);
                continue;
            }
            if group_containing_panel_in_workspace(&self.workspace, fact.panel).is_some() {
                already_present_panels.push(fact.panel);
                continue;
            }
            let Some(target) = destinations.get(&fact.panel).copied() else {
                return Err(TransactionError::InvalidProviderRestoration {
                    reason: "missing destination for available panel",
                });
            };
            actions.push((
                fact.panel,
                target,
                closed_contains_panel(&self.workspace.closed, fact.panel),
            ));
            restored_panels.push(fact.panel);
        }

        let mut detached = detach_workspace(&self.workspace);
        for (panel, target, was_closed) in actions {
            insert_panel_target_detached(
                &mut detached,
                panel,
                restoration_panel_target_without_activation(target),
            )?;
            if was_closed {
                let Some(closed_index) = closed_panel_index(&detached.closed, panel) else {
                    return Err(TransactionError::PanelNotClosed { panel });
                };
                detached.closed.remove(closed_index);
            }
        }
        self.replace_staged(detached, panels)?;
        Ok(ProviderRestorationReport {
            original_diagnostics: request.diagnostics.clone(),
            restored_panels,
            already_present_panels,
            deferred_panels,
        })
    }

    /// Arrange the existing terminal tab groups of one visible subtree into an
    /// aspect-aware grid without duplicating panels. The supplied group order is
    /// row-major. The candidate grid is minimum-fit checked against the supplied
    /// logical extent and the complete workspace is validated once before
    /// staging, so depth or structural failures are atomic.
    pub fn arrange_grid(
        &mut self,
        panels: &PanelCatalog,
        request: &GridArrangementRequest,
    ) -> Result<(), TransactionError> {
        if request.groups.len() < 2 {
            return Err(TransactionError::InvalidArrangement {
                reason: "grid requires at least two terminal tab groups",
            });
        }
        if request.groups.len() > MAX_PANELS {
            return Err(TransactionError::InvalidArrangement {
                reason: "grid group count exceeds panel bound",
            });
        }
        if request.available_size.width() <= 0.0 || request.available_size.height() <= 0.0 {
            return Err(TransactionError::InvalidArrangement {
                reason: "grid available size must be positive",
            });
        }
        let needed = request.groups.len() - 1;
        if request.new_split_groups.len() != needed {
            return Err(TransactionError::ArrangementGroupCount {
                needed,
                provided: request.new_split_groups.len(),
            });
        }
        let mut unique_groups = BTreeSet::new();
        for group in &request.groups {
            if !unique_groups.insert(*group) {
                return Err(TransactionError::InvalidArrangement {
                    reason: "duplicate grid group selection",
                });
            }
        }

        let root_in_window = if request.window == WindowId::MAIN {
            Some(self.workspace.main())
        } else {
            self.workspace
                .floats
                .iter()
                .find(|floating| floating.window == request.window)
                .map(|floating| &floating.root)
        };
        let Some(root_in_window) = root_in_window else {
            return Err(TransactionError::UnknownWindow {
                window: request.window,
            });
        };
        if !node_contains_group(root_in_window, request.target_group) {
            if group_exists_in_workspace(&self.workspace, request.target_group) {
                return Err(TransactionError::GroupNotInWindow {
                    group: request.target_group,
                    window: request.window,
                });
            }
            return Err(TransactionError::TargetGroupNotFound {
                group: request.target_group,
            });
        }
        if group_is_projection_collapsed(&self.workspace, request.target_group) {
            return Err(TransactionError::GroupCollapsed {
                group: request.target_group,
            });
        }

        let mut detached = detach_workspace(&self.workspace);
        let target_node = if request.window == WindowId::MAIN {
            detached
                .main
                .as_ref()
                .and_then(|root| find_group_node(root, request.target_group).cloned())
        } else {
            detached
                .floats
                .iter()
                .find(|floating| floating.window == request.window)
                .and_then(|floating| floating.root.as_ref())
                .and_then(|root| find_group_node(root, request.target_group).cloned())
        };
        let Some(target_node) = target_node else {
            return Err(TransactionError::TargetGroupNotFound {
                group: request.target_group,
            });
        };

        let mut terminal = BTreeMap::new();
        for node in terminal_tab_nodes(&target_node) {
            let LayoutNode::Tabs(group) = &node else {
                return Err(TransactionError::InvalidArrangement {
                    reason: "terminal grid node is not a tab group",
                });
            };
            terminal.insert(group.id, node);
        }
        if terminal.len() != request.groups.len() {
            return Err(TransactionError::InvalidArrangement {
                reason: "grid group selection does not match target terminal groups",
            });
        }
        let mut tiles = Vec::with_capacity(request.groups.len());
        for group in &request.groups {
            let Some(node) = terminal.remove(group) else {
                return Err(TransactionError::InvalidArrangement {
                    reason: "grid group is missing from target terminal groups",
                });
            };
            tiles.push(node);
        }
        if !terminal.is_empty() {
            return Err(TransactionError::InvalidArrangement {
                reason: "grid group selection does not match target terminal groups",
            });
        }
        let Some(shape) = choose_grid_shape(tiles.len(), request.available_size) else {
            return Err(TransactionError::InvalidArrangement {
                reason: "grid shape is not representable",
            });
        };
        let arranged = build_aspect_grid(&tiles, shape, &request.new_split_groups)?;
        let required = minimum_size_with_state(&arranged, panels, &detached.collapsed)?;
        if !fits(request.available_size, required) {
            return Err(TransactionError::InvalidArrangement {
                reason: "grid minimum size exceeds available size",
            });
        }

        let replaced = if request.window == WindowId::MAIN {
            let Some(root) = detached.main.as_mut() else {
                return Err(TransactionError::EmptyMainWorkspace);
            };
            let mut replacement = Some(arranged);
            replace_group_node_in_place(root, request.target_group, &mut replacement)
        } else {
            let Some(floating) = detached
                .floats
                .iter_mut()
                .find(|floating| floating.window == request.window)
            else {
                return Err(TransactionError::UnknownWindow {
                    window: request.window,
                });
            };
            let Some(root) = floating.root.as_mut() else {
                return Err(TransactionError::UnknownWindow {
                    window: request.window,
                });
            };
            let mut replacement = Some(arranged);
            replace_group_node_in_place(root, request.target_group, &mut replacement)
        };
        if !replaced {
            return Err(TransactionError::TargetGroupNotFound {
                group: request.target_group,
            });
        }
        self.replace_staged(detached, panels)
    }

    /// Replace the complete staged topology with a validated host-selected
    /// snapshot, normally a preset, reset layout or concurrently loaded document
    /// state. The replacement is validated before staging; on error the prior
    /// staged transaction is unchanged. Commit remains revision- and base-checked,
    /// so a replacement racing another commit is fully transactional.
    pub fn replace_workspace(
        &mut self,
        panels: &PanelCatalog,
        replacement: Workspace,
    ) -> Result<(), TransactionError> {
        replacement.validate(panels)?;
        self.workspace = replacement;
        Ok(())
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
        if target != &self.base_workspace {
            return Err(TransactionError::WorkspaceBaseMismatch);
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

    fn try_reopen_panel_target(
        &mut self,
        panels: &PanelCatalog,
        panel: PanelId,
        target: PanelMoveTarget,
    ) -> Result<(), TransactionError> {
        let mut detached = detach_workspace(&self.workspace);
        insert_panel_target_detached(&mut detached, panel, target)?;
        let Some(closed_index) = closed_panel_index(&detached.closed, panel) else {
            return Err(TransactionError::PanelNotClosed { panel });
        };
        detached.closed.remove(closed_index);
        self.replace_staged(detached, panels)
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

fn restoration_panel_target_without_activation(target: PanelMoveTarget) -> PanelMoveTarget {
    match target {
        PanelMoveTarget::Tabs {
            group,
            index,
            activate: _,
        } => PanelMoveTarget::Tabs {
            group,
            index,
            activate: false,
        },
        other => other,
    }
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

fn replace_group_node_in_place(
    node: &mut LayoutNode,
    target: GroupId,
    replacement: &mut Option<LayoutNode>,
) -> bool {
    if node.group_id() == target {
        let Some(replacement) = replacement.take() else {
            return false;
        };
        *node = replacement;
        return true;
    }
    match node {
        LayoutNode::Tabs(_) => false,
        LayoutNode::Split(group) => {
            replace_group_node_in_place(&mut group.first, target, replacement)
                || replace_group_node_in_place(&mut group.second, target, replacement)
        }
    }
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

fn equalize_node_ratios(node: &mut LayoutNode, collapsed: &BTreeSet<GroupId>) -> usize {
    if collapsed.contains(&node.group_id()) {
        return 0;
    }
    match node {
        LayoutNode::Tabs(_) => 1,
        LayoutNode::Split(group) => {
            let first = equalize_node_ratios(&mut group.first, collapsed);
            let second = equalize_node_ratios(&mut group.second, collapsed);
            if first > 0 && second > 0 {
                group.ratio_bp = arrangement_ratio(first, first + second);
            }
            first + second
        }
    }
}

fn equalize_subtree_in_node(
    node: &mut LayoutNode,
    target: GroupId,
    collapsed: &BTreeSet<GroupId>,
) -> bool {
    if node.group_id() == target {
        equalize_node_ratios(node, collapsed);
        return true;
    }
    match node {
        LayoutNode::Tabs(_) => false,
        LayoutNode::Split(group) => {
            equalize_subtree_in_node(&mut group.first, target, collapsed)
                || equalize_subtree_in_node(&mut group.second, target, collapsed)
        }
    }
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

fn build_aspect_grid(
    tiles: &[LayoutNode],
    shape: GridShape,
    ids: &[GroupId],
) -> Result<LayoutNode, TransactionError> {
    if tiles.is_empty() {
        return Err(TransactionError::InvalidArrangement {
            reason: "empty grid tile list",
        });
    }
    let mut cursor = 0usize;
    let mut rows = Vec::with_capacity(shape.rows);
    for row in 0..shape.rows {
        let start = row * shape.columns;
        let end = ((row + 1) * shape.columns).min(tiles.len());
        if start >= end {
            return Err(TransactionError::InvalidArrangement {
                reason: "grid shape exceeds tile count",
            });
        }
        rows.push(build_balanced_arrangement(
            &tiles[start..end],
            Axis::Horizontal,
            ids,
            &mut cursor,
        )?);
    }
    build_balanced_arrangement(&rows, Axis::Vertical, ids, &mut cursor)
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

/// Version emitted by the workspace and preset codecs. There is no implicit
/// migration in the model; unsupported versions are explicit decode failures.
pub const WORKSPACE_CODEC_VERSION: u16 = 1;
/// Format tag for one serialized workspace.
pub const WORKSPACE_CODEC_FORMAT: &str = "rizz-workspace-model";
/// Format tag for a serialized named-preset library.
pub const PRESET_LIBRARY_CODEC_FORMAT: &str = "rizz-workspace-presets";
/// Maximum byte length of one serialized workspace input or output.
pub const MAX_WORKSPACE_CODEC_BYTES: usize = 64 * 1024;
/// Maximum byte length of one serialized preset-library input or output.
pub const MAX_PRESET_LIBRARY_CODEC_BYTES: usize = 1024 * 1024;
/// Maximum UTF-8 byte length of a serialized host panel kind.
pub const MAX_KIND_ID_BYTES: usize = 128;
/// Maximum Unicode scalar count in a preset name.
pub const MAX_PRESET_NAME_CHARS: usize = 64;
/// Maximum number of effective named presets in one library.
pub const MAX_PRESETS: usize = 64;

/// Codec boundary failure. All byte, count, version, format and string limits
/// are checked before model mutation; decoding never performs file I/O.
#[derive(Clone, Debug, PartialEq)]
pub enum CodecError {
    EmptyInput,
    InputTooLarge {
        len: usize,
        max: usize,
    },
    OutputTooLarge {
        len: usize,
        max: usize,
    },
    UnsupportedFormat,
    UnsupportedVersion {
        version: u16,
    },
    Malformed {
        message: String,
    },
    Geometry(GeometryError),
    Validation(ValidationError),
    KindTooLong {
        panel: PanelId,
        len: usize,
    },
    DuplicateCodecEntry {
        field: &'static str,
    },
    DuplicatePanelBinding {
        panel: PanelId,
    },
    MissingPanelBinding {
        panel: PanelId,
    },
    ProviderRejected {
        panel: PanelId,
        availability: PanelAvailability,
    },
    UnavailablePanelKept {
        panel: PanelId,
        availability: PanelAvailability,
    },
    EmptyAfterSanitization,
    Preset(PresetError),
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyInput => f.write_str("codec input is empty"),
            Self::InputTooLarge { len, max } => {
                write!(f, "codec input is {len} bytes, above {max}")
            }
            Self::OutputTooLarge { len, max } => {
                write!(f, "codec output is {len} bytes, above {max}")
            }
            Self::UnsupportedFormat => f.write_str("codec format tag is unsupported"),
            Self::UnsupportedVersion { version } => {
                write!(f, "codec version {version} is unsupported")
            }
            Self::Malformed { message } => write!(f, "malformed codec input: {message}"),
            Self::Geometry(error) => write!(f, "invalid serialized geometry: {error}"),
            Self::Validation(error) => write!(f, "decoded workspace is invalid: {error}"),
            Self::KindTooLong { panel, len } => write!(
                f,
                "panel {} kind is {len} bytes, above {MAX_KIND_ID_BYTES}",
                panel.0
            ),
            Self::DuplicateCodecEntry { field } => {
                write!(f, "duplicate codec entry in {field}")
            }
            Self::DuplicatePanelBinding { panel } => {
                write!(f, "duplicate serialized binding for panel {}", panel.0)
            }
            Self::MissingPanelBinding { panel } => {
                write!(f, "owned panel {} has no serialized kind binding", panel.0)
            }
            Self::ProviderRejected {
                panel,
                availability,
            } => write!(
                f,
                "provider rejected panel {} with availability {availability:?}",
                panel.0
            ),
            Self::UnavailablePanelKept {
                panel,
                availability,
            } => write!(f, "panel {} cannot be kept while {availability:?}", panel.0),
            Self::EmptyAfterSanitization => {
                f.write_str("sanitization would leave the main workspace empty")
            }
            Self::Preset(error) => write!(f, "invalid serialized preset: {error}"),
        }
    }
}

impl Error for CodecError {}

impl From<GeometryError> for CodecError {
    fn from(error: GeometryError) -> Self {
        Self::Geometry(error)
    }
}

impl From<ValidationError> for CodecError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error)
    }
}

impl From<PresetError> for CodecError {
    fn from(error: PresetError) -> Self {
        Self::Preset(error)
    }
}

/// Relationship between a serialized panel binding and the host catalog at
/// decode time. Provider policy decides whether missing or mismatched panels
/// are strict failures or deterministically dropped.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum PanelAvailability {
    Available,
    MissingSpec,
    KindMismatch,
}

/// Fact passed to the host/provider policy for each used serialized panel.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PanelDecodeFact {
    pub panel: PanelId,
    pub serialized_kind: KindId,
    pub catalog_kind: Option<KindId>,
    pub availability: PanelAvailability,
}

/// Host-supplied default destination for one panel restored after its provider
/// becomes available. For tab insertion targets the model always uses
/// `activate = false`, so restoration never steals the active tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProviderRestorationDestination {
    pub panel: PanelId,
    pub target: PanelMoveTarget,
}

/// Request for restoring panels that were previously unavailable during decode.
/// `diagnostics` should be the original provider facts captured by the decode
/// policy. They are retained verbatim in the report even when restoration
/// succeeds. Destinations are needed only for unavailable panels that are now
/// available and not already visible.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderRestorationRequest {
    pub diagnostics: Vec<PanelDecodeFact>,
    pub destinations: Vec<ProviderRestorationDestination>,
}

/// Deterministic provider restoration outcome. Panel lists are sorted by panel
/// ID independent of input ordering; `original_diagnostics` is the exact
/// caller-supplied diagnostic sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderRestorationReport {
    pub original_diagnostics: Vec<PanelDecodeFact>,
    pub restored_panels: Vec<PanelId>,
    pub already_present_panels: Vec<PanelId>,
    pub deferred_panels: Vec<PanelId>,
}

/// Request to reopen a closed panel at a previously saved destination, falling
/// back to a host-supplied destination when the prior target is no longer
/// valid. Activation semantics remain host-controlled in both targets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReopenPanelWithFallbackRequest {
    pub panel: PanelId,
    pub preferred: PanelMoveTarget,
    pub fallback: PanelMoveTarget,
}

/// Destination actually used by a fallback-aware reopen.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ReopenDestinationUsed {
    Preferred,
    Fallback,
}

/// Successful fallback-aware reopen result.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct ReopenPanelWithFallbackReport {
    pub used: ReopenDestinationUsed,
}

/// Sanitization decision returned by a provider policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum PanelSanitizeAction {
    Keep,
    Drop,
    Reject,
}

/// Strict policy: exact host matches restore; anything else is a codec error.
pub fn strict_panel_policy(fact: &PanelDecodeFact) -> PanelSanitizeAction {
    if fact.availability == PanelAvailability::Available {
        PanelSanitizeAction::Keep
    } else {
        PanelSanitizeAction::Reject
    }
}

/// Repairing policy: exact host matches restore; missing or mismatched panels
/// are dropped deterministically instead of failing the whole workspace.
pub fn drop_unavailable_panel_policy(fact: &PanelDecodeFact) -> PanelSanitizeAction {
    if fact.availability == PanelAvailability::Available {
        PanelSanitizeAction::Keep
    } else {
        PanelSanitizeAction::Drop
    }
}

/// Deterministic repair summary produced while decoding.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SanitizationReport {
    pub dropped_panels: Vec<PanelId>,
    pub ignored_bindings: Vec<PanelId>,
}

impl SanitizationReport {
    pub fn is_clean(&self) -> bool {
        self.dropped_panels.is_empty() && self.ignored_bindings.is_empty()
    }
}

/// Decoded workspace plus its deterministic sanitization report.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedWorkspace {
    pub workspace: Workspace,
    pub report: SanitizationReport,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum AxisWire {
    Horizontal,
    Vertical,
}

impl From<Axis> for AxisWire {
    fn from(axis: Axis) -> Self {
        match axis {
            Axis::Horizontal => Self::Horizontal,
            Axis::Vertical => Self::Vertical,
        }
    }
}

impl From<AxisWire> for Axis {
    fn from(axis: AxisWire) -> Self {
        match axis {
            AxisWire::Horizontal => Self::Horizontal,
            AxisWire::Vertical => Self::Vertical,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct RectWire {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl From<Rect> for RectWire {
    fn from(rect: Rect) -> Self {
        Self {
            x: rect.x(),
            y: rect.y(),
            width: rect.width(),
            height: rect.height(),
        }
    }
}

impl TryFrom<RectWire> for Rect {
    type Error = GeometryError;

    fn try_from(rect: RectWire) -> Result<Self, Self::Error> {
        Self::new(rect.x, rect.y, rect.width, rect.height)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "node", rename_all = "snake_case")]
enum NodeWire {
    Tabs {
        group: u64,
        members: Vec<u64>,
        active: u64,
    },
    Split {
        group: u64,
        axis: AxisWire,
        ratio_bp: u16,
        first: Box<NodeWire>,
        second: Box<NodeWire>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "item", rename_all = "snake_case")]
enum ClosedWire {
    Panel { panel: u64 },
    Group { node: NodeWire },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct FloatingWire {
    window: u64,
    rect: RectWire,
    root: NodeWire,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct MaximizedWire {
    window: u64,
    group: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct PanelBindingWire {
    panel: u64,
    kind: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct WorkspaceWire {
    format: String,
    version: u16,
    revision: u64,
    panels: Vec<PanelBindingWire>,
    main: NodeWire,
    floats: Vec<FloatingWire>,
    closed: Vec<ClosedWire>,
    collapsed: Vec<u64>,
    maximized: Vec<MaximizedWire>,
}

fn node_to_wire(node: &LayoutNode) -> NodeWire {
    match node {
        LayoutNode::Tabs(group) => NodeWire::Tabs {
            group: group.id.0,
            members: group.members.iter().map(|panel| panel.0).collect(),
            active: group.active.0,
        },
        LayoutNode::Split(group) => NodeWire::Split {
            group: group.id.0,
            axis: group.axis.into(),
            ratio_bp: group.ratio_bp,
            first: Box::new(node_to_wire(&group.first)),
            second: Box::new(node_to_wire(&group.second)),
        },
    }
}

fn node_from_wire(node: NodeWire) -> LayoutNode {
    match node {
        NodeWire::Tabs {
            group,
            members,
            active,
        } => LayoutNode::Tabs(TabGroup {
            id: GroupId(group),
            members: members.into_iter().map(PanelId).collect(),
            active: PanelId(active),
        }),
        NodeWire::Split {
            group,
            axis,
            ratio_bp,
            first,
            second,
        } => LayoutNode::Split(SplitGroup {
            id: GroupId(group),
            axis: axis.into(),
            ratio_bp,
            first: Box::new(node_from_wire(*first)),
            second: Box::new(node_from_wire(*second)),
        }),
    }
}

fn closed_to_wire(item: &ClosedItem) -> ClosedWire {
    match item {
        ClosedItem::Panel(panel) => ClosedWire::Panel { panel: panel.0 },
        ClosedItem::Group(node) => ClosedWire::Group {
            node: node_to_wire(node),
        },
    }
}

fn closed_from_wire(item: ClosedWire) -> ClosedItem {
    match item {
        ClosedWire::Panel { panel } => ClosedItem::Panel(PanelId(panel)),
        ClosedWire::Group { node } => ClosedItem::Group(node_from_wire(node)),
    }
}

fn collect_panels_in_node(node: &LayoutNode, panels: &mut BTreeSet<PanelId>) {
    match node {
        LayoutNode::Tabs(group) => {
            panels.extend(group.members.iter().copied());
        }
        LayoutNode::Split(group) => {
            collect_panels_in_node(&group.first, panels);
            collect_panels_in_node(&group.second, panels);
        }
    }
}

fn workspace_panel_ids(workspace: &Workspace) -> BTreeSet<PanelId> {
    let mut panels = BTreeSet::new();
    collect_panels_in_node(workspace.main(), &mut panels);
    for floating in workspace.floats() {
        collect_panels_in_node(&floating.root, &mut panels);
    }
    for closed in workspace.closed_items() {
        if let ClosedItem::Group(node) = closed {
            collect_panels_in_node(node, &mut panels);
        } else if let ClosedItem::Panel(panel) = closed {
            panels.insert(*panel);
        }
    }
    panels
}

fn workspace_wire(
    workspace: &Workspace,
    panels: &PanelCatalog,
) -> Result<WorkspaceWire, CodecError> {
    workspace.validate(panels)?;
    let mut bindings = Vec::new();
    for panel in workspace_panel_ids(workspace) {
        let Some(spec) = panels.get(panel) else {
            return Err(CodecError::Validation(ValidationError::UnknownPanel {
                panel,
            }));
        };
        if spec.kind.len() > MAX_KIND_ID_BYTES {
            return Err(CodecError::KindTooLong {
                panel,
                len: spec.kind.len(),
            });
        }
        bindings.push(PanelBindingWire {
            panel: panel.0,
            kind: spec.kind.clone(),
        });
    }
    Ok(WorkspaceWire {
        format: WORKSPACE_CODEC_FORMAT.to_owned(),
        version: WORKSPACE_CODEC_VERSION,
        revision: workspace.revision(),
        panels: bindings,
        main: node_to_wire(workspace.main()),
        floats: workspace
            .floats()
            .iter()
            .map(|floating| FloatingWire {
                window: floating.window.0,
                rect: floating.rect.into(),
                root: node_to_wire(&floating.root),
            })
            .collect(),
        closed: workspace
            .closed_items()
            .iter()
            .map(closed_to_wire)
            .collect(),
        collapsed: workspace
            .collapsed_groups()
            .iter()
            .map(|group| group.0)
            .collect(),
        maximized: workspace
            .maximized_groups()
            .iter()
            .map(|(window, group)| MaximizedWire {
                window: window.0,
                group: group.0,
            })
            .collect(),
    })
}

fn workspace_from_wire(wire: WorkspaceWire) -> Result<Workspace, CodecError> {
    if wire.format != WORKSPACE_CODEC_FORMAT {
        return Err(CodecError::UnsupportedFormat);
    }
    if wire.version != WORKSPACE_CODEC_VERSION {
        return Err(CodecError::UnsupportedVersion {
            version: wire.version,
        });
    }

    let mut collapsed = BTreeSet::new();
    for group in wire.collapsed {
        if !collapsed.insert(GroupId(group)) {
            return Err(CodecError::DuplicateCodecEntry { field: "collapsed" });
        }
    }
    let mut maximized = BTreeMap::new();
    for entry in wire.maximized {
        if maximized
            .insert(WindowId(entry.window), GroupId(entry.group))
            .is_some()
        {
            return Err(CodecError::DuplicateCodecEntry { field: "maximized" });
        }
    }

    let mut floats = Vec::with_capacity(wire.floats.len());
    for floating in wire.floats {
        floats.push(FloatingRoot {
            window: WindowId(floating.window),
            rect: floating.rect.try_into()?,
            root: node_from_wire(floating.root),
        });
    }

    Ok(Workspace {
        main: node_from_wire(wire.main),
        floats,
        closed: wire.closed.into_iter().map(closed_from_wire).collect(),
        collapsed,
        maximized,
        revision: wire.revision,
    })
}

fn encode_wire<T: Serialize>(wire: &T, max: usize) -> Result<Vec<u8>, CodecError> {
    let bytes = serde_json::to_vec(wire).map_err(|error| CodecError::Malformed {
        message: error.to_string(),
    })?;
    if bytes.len() > max {
        return Err(CodecError::OutputTooLarge {
            len: bytes.len(),
            max,
        });
    }
    Ok(bytes)
}

fn decode_bytes<T: for<'de> Deserialize<'de>>(bytes: &[u8], max: usize) -> Result<T, CodecError> {
    if bytes.is_empty() {
        return Err(CodecError::EmptyInput);
    }
    if bytes.len() > max {
        return Err(CodecError::InputTooLarge {
            len: bytes.len(),
            max,
        });
    }
    serde_json::from_slice(bytes).map_err(|error| CodecError::Malformed {
        message: error.to_string(),
    })
}

/// Encode a valid workspace and the kind bindings of only its owned panels as
/// deterministic versioned JSON bytes. Minimum sizes intentionally remain
/// host/registry data and are not serialized.
pub fn encode_workspace(
    workspace: &Workspace,
    panels: &PanelCatalog,
) -> Result<Vec<u8>, CodecError> {
    encode_wire(
        &workspace_wire(workspace, panels)?,
        MAX_WORKSPACE_CODEC_BYTES,
    )
}

fn decode_workspace_wire(
    wire: WorkspaceWire,
    panels: &PanelCatalog,
    provider_policy: &dyn Fn(&PanelDecodeFact) -> PanelSanitizeAction,
) -> Result<DecodedWorkspace, CodecError> {
    let bindings_wire = wire.panels.clone();
    let mut workspace = workspace_from_wire(wire)?;
    let mut bindings = BTreeMap::new();
    for binding in bindings_wire {
        let panel = PanelId(binding.panel);
        if binding.kind.len() > MAX_KIND_ID_BYTES {
            return Err(CodecError::KindTooLong {
                panel,
                len: binding.kind.len(),
            });
        }
        if bindings.insert(panel, binding.kind).is_some() {
            return Err(CodecError::DuplicatePanelBinding { panel });
        }
    }

    let used = workspace_panel_ids(&workspace);
    let mut dropped = BTreeSet::new();
    let mut ignored = Vec::new();
    for panel in bindings.keys().copied() {
        if !used.contains(&panel) {
            ignored.push(panel);
        }
    }

    for panel in used {
        let Some(serialized_kind) = bindings.get(&panel) else {
            return Err(CodecError::MissingPanelBinding { panel });
        };
        let catalog_kind = panels.get(panel).map(|spec| spec.kind.clone());
        let availability = match catalog_kind.as_deref() {
            Some(kind) if kind == serialized_kind => PanelAvailability::Available,
            Some(_) => PanelAvailability::KindMismatch,
            None => PanelAvailability::MissingSpec,
        };
        let fact = PanelDecodeFact {
            panel,
            serialized_kind: serialized_kind.clone(),
            catalog_kind,
            availability,
        };
        match provider_policy(&fact) {
            PanelSanitizeAction::Keep => {
                if availability != PanelAvailability::Available {
                    return Err(CodecError::UnavailablePanelKept {
                        panel,
                        availability,
                    });
                }
            }
            PanelSanitizeAction::Drop => {
                dropped.insert(panel);
            }
            PanelSanitizeAction::Reject => {
                return Err(CodecError::ProviderRejected {
                    panel,
                    availability,
                });
            }
        }
    }

    for panel in dropped.iter().copied() {
        remove_panel_for_sanitization(&mut workspace, panel)?;
    }
    workspace.validate(panels)?;

    Ok(DecodedWorkspace {
        workspace,
        report: SanitizationReport {
            dropped_panels: dropped.into_iter().collect(),
            ignored_bindings: ignored,
        },
    })
}

/// Precise workspace-restore rejection stage. Stages are stable semantic
/// pipeline positions rather than serde implementation details, so hosts can
/// present deterministic diagnostics and tests can pin exact validation
/// boundaries for corrupt or out-of-range payloads.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum WorkspaceRestoreStage {
    EmptyInput,
    InputLengthBoundary,
    JsonSyntaxOrSchema,
    FormatTag,
    Version,
    CollectionDuplicate,
    SerializedGeometry,
    HostCatalogConsistency,
    CatalogPanelConsistency,
    OwnershipUniqueness,
    GroupTopology,
    WindowSet,
    SplitRatioBounds,
    DepthBounds,
    CountBounds,
    MinimumGeometry,
    CollapsedProjection,
    MaximizedProjection,
    PanelBinding,
    ProviderPolicy,
    Sanitization,
    PresetCodec,
}

/// Deterministic restore rejection. `input_len` is exact input byte length;
/// `stage` classifies the first pipeline failure; `error` retains the existing
/// typed codec error without flattening away its precise IDs and counts.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceRestoreReport {
    pub input_len: usize,
    pub stage: WorkspaceRestoreStage,
    pub error: CodecError,
}

fn validation_restore_stage(error: &ValidationError) -> WorkspaceRestoreStage {
    match error {
        ValidationError::EmptyPanelKind { .. } | ValidationError::DuplicatePanelSpec { .. } => {
            WorkspaceRestoreStage::HostCatalogConsistency
        }
        ValidationError::UnknownPanel { .. } => WorkspaceRestoreStage::CatalogPanelConsistency,
        ValidationError::RepeatedPanelOwnership { .. } => {
            WorkspaceRestoreStage::OwnershipUniqueness
        }
        ValidationError::EmptyTabGroup { .. }
        | ValidationError::ActiveTabNotMember { .. }
        | ValidationError::DuplicateGroup { .. } => WorkspaceRestoreStage::GroupTopology,
        ValidationError::DuplicateWindow { .. } | ValidationError::FloatingWindowUsesMainId => {
            WorkspaceRestoreStage::WindowSet
        }
        ValidationError::InvalidSplitRatio { .. } => WorkspaceRestoreStage::SplitRatioBounds,
        ValidationError::MaxDepthExceeded { .. } => WorkspaceRestoreStage::DepthBounds,
        ValidationError::TooManyPanels { .. } | ValidationError::TooManyFloatingRoots { .. } => {
            WorkspaceRestoreStage::CountBounds
        }
        ValidationError::MinimumSizeOverflow { .. } => WorkspaceRestoreStage::MinimumGeometry,
        ValidationError::UnknownCollapsedGroup { .. } => WorkspaceRestoreStage::CollapsedProjection,
        ValidationError::UnknownMaximizedGroup { .. } => WorkspaceRestoreStage::MaximizedProjection,
    }
}

/// Map a codec failure to the precise restore-validation stage at which it
/// occurred. This mapping is total and deterministic for every `CodecError`.
pub fn workspace_restore_stage(error: &CodecError) -> WorkspaceRestoreStage {
    match error {
        CodecError::EmptyInput => WorkspaceRestoreStage::EmptyInput,
        CodecError::InputTooLarge { .. } | CodecError::OutputTooLarge { .. } => {
            WorkspaceRestoreStage::InputLengthBoundary
        }
        CodecError::Malformed { .. } => WorkspaceRestoreStage::JsonSyntaxOrSchema,
        CodecError::UnsupportedFormat => WorkspaceRestoreStage::FormatTag,
        CodecError::UnsupportedVersion { .. } => WorkspaceRestoreStage::Version,
        CodecError::DuplicateCodecEntry { .. } => WorkspaceRestoreStage::CollectionDuplicate,
        CodecError::Geometry(_) => WorkspaceRestoreStage::SerializedGeometry,
        CodecError::Validation(error) => validation_restore_stage(error),
        CodecError::KindTooLong { .. }
        | CodecError::DuplicatePanelBinding { .. }
        | CodecError::MissingPanelBinding { .. } => WorkspaceRestoreStage::PanelBinding,
        CodecError::ProviderRejected { .. } | CodecError::UnavailablePanelKept { .. } => {
            WorkspaceRestoreStage::ProviderPolicy
        }
        CodecError::EmptyAfterSanitization => WorkspaceRestoreStage::Sanitization,
        CodecError::Preset(_) => WorkspaceRestoreStage::PresetCodec,
    }
}

/// Decode bounded versioned workspace bytes without file I/O. `provider_policy`
/// is consulted once for every used panel binding; exact catalog matches can be
/// kept, while missing/mismatched panels may be dropped or rejected by policy.
/// Extra unused bindings are ignored and reported rather than failing the load.
pub fn decode_workspace(
    bytes: &[u8],
    panels: &PanelCatalog,
    provider_policy: &dyn Fn(&PanelDecodeFact) -> PanelSanitizeAction,
) -> Result<DecodedWorkspace, CodecError> {
    let wire = decode_bytes::<WorkspaceWire>(bytes, MAX_WORKSPACE_CODEC_BYTES)?;
    decode_workspace_wire(wire, panels, provider_policy)
}

/// Decode workspace bytes and convert rejection into a deterministic restore
/// report mapped to the precise validation stage. The workspace input and
/// catalog are immutable; failure reports can be compared directly across
/// repeated attempts.
pub fn restore_workspace_with_report(
    bytes: &[u8],
    panels: &PanelCatalog,
    provider_policy: &dyn Fn(&PanelDecodeFact) -> PanelSanitizeAction,
) -> Result<DecodedWorkspace, WorkspaceRestoreReport> {
    decode_workspace(bytes, panels, provider_policy).map_err(|error| WorkspaceRestoreReport {
        input_len: bytes.len(),
        stage: workspace_restore_stage(&error),
        error,
    })
}

fn remove_panel_for_sanitization(
    workspace: &mut Workspace,
    panel: PanelId,
) -> Result<(), CodecError> {
    let mut detached = detach_workspace(workspace);
    remove_panel_detached(&mut detached, panel);
    let mut retained_closed = Vec::with_capacity(detached.closed.len());
    for item in detached.closed {
        match item {
            ClosedItem::Panel(closed_panel) => {
                if closed_panel != panel {
                    retained_closed.push(ClosedItem::Panel(closed_panel));
                }
            }
            ClosedItem::Group(node) => {
                let removal = remove_panel_node(&node, panel);
                if removal.removed {
                    if let Some(node) = removal.node {
                        retained_closed.push(ClosedItem::Group(node));
                    }
                } else {
                    retained_closed.push(ClosedItem::Group(node));
                }
            }
        }
    }
    detached.closed = retained_closed;
    prune_projection_state_to_visible(&mut detached);
    let candidate =
        reassemble_workspace(detached).map_err(|_| CodecError::EmptyAfterSanitization)?;
    *workspace = candidate;
    Ok(())
}

/// Named preset validation or CRUD failure. Preset libraries are in-memory
/// model values; hosts own any file I/O.
#[derive(Clone, Debug, PartialEq)]
pub enum PresetError {
    InvalidName { reason: &'static str },
    NameAlreadyExists { name: String },
    NameNotFound { name: String },
    TooManyPresets { count: usize },
    Validation(ValidationError),
}

impl fmt::Display for PresetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName { reason } => write!(f, "invalid preset name: {reason}"),
            Self::NameAlreadyExists { name } => {
                write!(f, "preset name `{name}` already exists")
            }
            Self::NameNotFound { name } => write!(f, "preset name `{name}` was not found"),
            Self::TooManyPresets { count } => {
                write!(f, "preset library has {count} names, above {MAX_PRESETS}")
            }
            Self::Validation(error) => write!(f, "preset workspace is invalid: {error}"),
        }
    }
}

impl Error for PresetError {}

impl From<ValidationError> for PresetError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error)
    }
}

fn validate_preset_name(name: &str) -> Result<(), PresetError> {
    if name.is_empty() {
        return Err(PresetError::InvalidName { reason: "empty" });
    }
    if name.chars().count() > MAX_PRESET_NAME_CHARS {
        return Err(PresetError::InvalidName {
            reason: "too many characters",
        });
    }
    if name.trim() != name {
        return Err(PresetError::InvalidName {
            reason: "leading or trailing whitespace",
        });
    }
    if name.chars().any(char::is_control) {
        return Err(PresetError::InvalidName {
            reason: "control character",
        });
    }
    Ok(())
}

/// Bounded in-memory library of immutable factory workspaces and personal
/// overrides/copies. `restore` prefers a personal entry; resetting removes the
/// personal entry and deterministically reveals any factory entry of the same
/// name. No serialization or file I/O happens inside these methods.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspacePresetLibrary {
    factory: BTreeMap<String, Workspace>,
    personal: BTreeMap<String, Workspace>,
}

impl WorkspacePresetLibrary {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn factory_len(&self) -> usize {
        self.factory.len()
    }

    pub fn personal_len(&self) -> usize {
        self.personal.len()
    }

    pub fn effective_len(&self) -> usize {
        self.factory
            .keys()
            .chain(self.personal.keys())
            .collect::<BTreeSet<_>>()
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.effective_len() == 0
    }

    pub fn factory_names(&self) -> Vec<&str> {
        self.factory.keys().map(String::as_str).collect()
    }

    pub fn personal_names(&self) -> Vec<&str> {
        self.personal.keys().map(String::as_str).collect()
    }

    pub fn effective_names(&self) -> Vec<&str> {
        self.factory
            .keys()
            .chain(self.personal.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(String::as_str)
            .collect()
    }

    pub fn factory_preset(&self, name: &str) -> Option<&Workspace> {
        self.factory.get(name)
    }

    pub fn personal_preset(&self, name: &str) -> Option<&Workspace> {
        self.personal.get(name)
    }

    /// Restore the effective preset as an owned immutable snapshot. Personal
    /// overrides shadow factory entries but never mutate them.
    pub fn restore(&self, name: &str) -> Option<Workspace> {
        self.personal
            .get(name)
            .or_else(|| self.factory.get(name))
            .cloned()
    }

    /// Install a bounded factory preset. Factory entries cannot be renamed or
    /// edited through personal CRUD; personal overrides shadow them instead.
    pub fn install_factory(
        &mut self,
        name: impl Into<String>,
        workspace: &Workspace,
        panels: &PanelCatalog,
    ) -> Result<(), PresetError> {
        let name = name.into();
        validate_preset_name(&name)?;
        workspace.validate(panels)?;
        if self.factory.contains_key(&name) {
            return Err(PresetError::NameAlreadyExists { name });
        }
        self.ensure_insert_capacity(&name)?;
        self.factory.insert(name, workspace.clone());
        Ok(())
    }

    /// Create a new personal preset. Use `save_personal` for an intentional
    /// factory override or replacement of an existing personal entry.
    pub fn create_personal(
        &mut self,
        name: impl Into<String>,
        workspace: &Workspace,
        panels: &PanelCatalog,
    ) -> Result<(), PresetError> {
        let name = name.into();
        validate_preset_name(&name)?;
        workspace.validate(panels)?;
        if self.factory.contains_key(&name) || self.personal.contains_key(&name) {
            return Err(PresetError::NameAlreadyExists { name });
        }
        self.ensure_insert_capacity(&name)?;
        self.personal.insert(name, workspace.clone());
        Ok(())
    }

    /// Save a personal snapshot, replacing an existing personal entry or
    /// intentionally shadowing a factory entry of the same name.
    pub fn save_personal(
        &mut self,
        name: impl Into<String>,
        workspace: &Workspace,
        panels: &PanelCatalog,
    ) -> Result<(), PresetError> {
        let name = name.into();
        validate_preset_name(&name)?;
        workspace.validate(panels)?;
        if !self.personal.contains_key(&name) {
            self.ensure_insert_capacity(&name)?;
        }
        self.personal.insert(name, workspace.clone());
        Ok(())
    }

    pub fn rename_personal(
        &mut self,
        old_name: &str,
        new_name: impl Into<String>,
    ) -> Result<(), PresetError> {
        validate_preset_name(old_name)?;
        let new_name = new_name.into();
        validate_preset_name(&new_name)?;
        if self.factory.contains_key(&new_name) || self.personal.contains_key(&new_name) {
            return Err(PresetError::NameAlreadyExists { name: new_name });
        }
        let Some(workspace) = self.personal.remove(old_name) else {
            return Err(PresetError::NameNotFound {
                name: old_name.to_owned(),
            });
        };
        self.personal.insert(new_name, workspace);
        Ok(())
    }

    /// Duplicate the effective source preset into a new personal name. The
    /// factory source remains immutable and unchanged.
    pub fn duplicate_personal(
        &mut self,
        source_name: &str,
        target_name: impl Into<String>,
    ) -> Result<(), PresetError> {
        validate_preset_name(source_name)?;
        let target_name = target_name.into();
        validate_preset_name(&target_name)?;
        if self.factory.contains_key(&target_name) || self.personal.contains_key(&target_name) {
            return Err(PresetError::NameAlreadyExists { name: target_name });
        }
        let Some(workspace) = self.restore(source_name) else {
            return Err(PresetError::NameNotFound {
                name: source_name.to_owned(),
            });
        };
        self.ensure_insert_capacity(&target_name)?;
        self.personal.insert(target_name, workspace);
        Ok(())
    }

    /// Remove one personal entry. If it shadowed a factory entry, the factory
    /// preset becomes effective again; otherwise the preset is removed.
    pub fn reset_personal(&mut self, name: &str) -> bool {
        self.personal.remove(name).is_some()
    }

    /// Remove every personal entry, leaving all factory presets intact.
    pub fn reset_all_personal(&mut self) {
        self.personal.clear();
    }

    fn ensure_insert_capacity(&self, name: &str) -> Result<(), PresetError> {
        if self.factory.contains_key(name) || self.personal.contains_key(name) {
            return Ok(());
        }
        let count = self.effective_len();
        if count >= MAX_PRESETS {
            return Err(PresetError::TooManyPresets { count });
        }
        Ok(())
    }
}

/// Factory/personal tier of a serialized preset.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum PresetTier {
    Factory,
    Personal,
}

/// Sanitization report for one workspace inside a decoded preset library.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PresetWorkspaceReport {
    pub tier: PresetTier,
    pub name: String,
    pub report: SanitizationReport,
}

/// Decoded preset library plus per-preset sanitization reports.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedPresetLibrary {
    pub library: WorkspacePresetLibrary,
    pub reports: Vec<PresetWorkspaceReport>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct NamedWorkspaceWire {
    name: String,
    workspace: WorkspaceWire,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct PresetLibraryWire {
    format: String,
    version: u16,
    factory: Vec<NamedWorkspaceWire>,
    personal: Vec<NamedWorkspaceWire>,
}

fn named_workspace_wires(
    presets: &BTreeMap<String, Workspace>,
    panels: &PanelCatalog,
) -> Result<Vec<NamedWorkspaceWire>, CodecError> {
    let mut wires = Vec::with_capacity(presets.len());
    for (name, workspace) in presets {
        validate_preset_name(name).map_err(CodecError::Preset)?;
        wires.push(NamedWorkspaceWire {
            name: name.clone(),
            workspace: workspace_wire(workspace, panels)?,
        });
    }
    Ok(wires)
}

/// Encode a bounded preset library as deterministic versioned JSON bytes.
/// Names and workspace topology are serialized; host registry minimum sizes,
/// live handles, drag state and polling state are not.
pub fn encode_preset_library(
    library: &WorkspacePresetLibrary,
    panels: &PanelCatalog,
) -> Result<Vec<u8>, CodecError> {
    if library.effective_len() > MAX_PRESETS {
        return Err(CodecError::Preset(PresetError::TooManyPresets {
            count: library.effective_len(),
        }));
    }
    let wire = PresetLibraryWire {
        format: PRESET_LIBRARY_CODEC_FORMAT.to_owned(),
        version: WORKSPACE_CODEC_VERSION,
        factory: named_workspace_wires(&library.factory, panels)?,
        personal: named_workspace_wires(&library.personal, panels)?,
    };
    encode_wire(&wire, MAX_PRESET_LIBRARY_CODEC_BYTES)
}

fn decode_named_workspaces(
    wires: Vec<NamedWorkspaceWire>,
    tier: PresetTier,
    panels: &PanelCatalog,
    provider_policy: &dyn Fn(&PanelDecodeFact) -> PanelSanitizeAction,
    presets: &mut BTreeMap<String, Workspace>,
    reports: &mut Vec<PresetWorkspaceReport>,
) -> Result<(), CodecError> {
    let mut names = BTreeSet::new();
    for named in wires {
        validate_preset_name(&named.name).map_err(CodecError::Preset)?;
        if !names.insert(named.name.clone()) {
            return Err(CodecError::DuplicateCodecEntry {
                field: "preset names",
            });
        }
        let decoded = decode_workspace_wire(named.workspace, panels, provider_policy)?;
        reports.push(PresetWorkspaceReport {
            tier,
            name: named.name.clone(),
            report: decoded.report,
        });
        presets.insert(named.name, decoded.workspace);
    }
    Ok(())
}

/// Decode bounded versioned preset-library bytes without file I/O. Each
/// workspace is sanitized independently through the same provider policy.
pub fn decode_preset_library(
    bytes: &[u8],
    panels: &PanelCatalog,
    provider_policy: &dyn Fn(&PanelDecodeFact) -> PanelSanitizeAction,
) -> Result<DecodedPresetLibrary, CodecError> {
    let wire = decode_bytes::<PresetLibraryWire>(bytes, MAX_PRESET_LIBRARY_CODEC_BYTES)?;
    if wire.format != PRESET_LIBRARY_CODEC_FORMAT {
        return Err(CodecError::UnsupportedFormat);
    }
    if wire.version != WORKSPACE_CODEC_VERSION {
        return Err(CodecError::UnsupportedVersion {
            version: wire.version,
        });
    }

    let mut factory = BTreeMap::new();
    let mut personal = BTreeMap::new();
    let mut reports = Vec::new();
    decode_named_workspaces(
        wire.factory,
        PresetTier::Factory,
        panels,
        provider_policy,
        &mut factory,
        &mut reports,
    )?;
    decode_named_workspaces(
        wire.personal,
        PresetTier::Personal,
        panels,
        provider_policy,
        &mut personal,
        &mut reports,
    )?;
    let library = WorkspacePresetLibrary { factory, personal };
    if library.effective_len() > MAX_PRESETS {
        return Err(CodecError::Preset(PresetError::TooManyPresets {
            count: library.effective_len(),
        }));
    }
    Ok(DecodedPresetLibrary { library, reports })
}

fn activate_panel_in_node(node: &mut LayoutNode, panel: PanelId) -> bool {
    match node {
        LayoutNode::Tabs(group) => {
            if group.members.contains(&panel) {
                group.active = panel;
                true
            } else {
                false
            }
        }
        LayoutNode::Split(group) => {
            activate_panel_in_node(&mut group.first, panel)
                || activate_panel_in_node(&mut group.second, panel)
        }
    }
}

fn activate_panel_detached(detached: &mut DetachedWorkspace, panel: PanelId) -> bool {
    if let Some(root) = detached.main.as_mut()
        && activate_panel_in_node(root, panel)
    {
        return true;
    }
    detached.floats.iter_mut().any(|floating| {
        floating
            .root
            .as_mut()
            .is_some_and(|root| activate_panel_in_node(root, panel))
    })
}

fn group_containing_panel_in_node(node: &LayoutNode, panel: PanelId) -> Option<GroupId> {
    match node {
        LayoutNode::Tabs(group) => group.members.contains(&panel).then_some(group.id),
        LayoutNode::Split(group) => group_containing_panel_in_node(&group.first, panel)
            .or_else(|| group_containing_panel_in_node(&group.second, panel)),
    }
}

fn group_containing_panel_in_workspace(workspace: &Workspace, panel: PanelId) -> Option<GroupId> {
    group_containing_panel_in_node(workspace.main(), panel).or_else(|| {
        workspace
            .floats()
            .iter()
            .find_map(|floating| group_containing_panel_in_node(&floating.root, panel))
    })
}

fn set_split_ratio_in_node(
    node: &mut LayoutNode,
    group_id: GroupId,
    ratio_bp: u16,
) -> Option<bool> {
    if node.group_id() == group_id {
        return match node {
            LayoutNode::Tabs(_) => Some(false),
            LayoutNode::Split(group) => {
                group.ratio_bp = ratio_bp;
                Some(true)
            }
        };
    }
    match node {
        LayoutNode::Tabs(_) => None,
        LayoutNode::Split(group) => set_split_ratio_in_node(&mut group.first, group_id, ratio_bp)
            .or_else(|| set_split_ratio_in_node(&mut group.second, group_id, ratio_bp)),
    }
}

fn set_split_ratio_detached(
    detached: &mut DetachedWorkspace,
    group_id: GroupId,
    ratio_bp: u16,
) -> Option<bool> {
    if let Some(root) = detached.main.as_mut()
        && let result @ Some(_) = set_split_ratio_in_node(root, group_id, ratio_bp)
    {
        return result;
    }
    for floating in &mut detached.floats {
        if let Some(root) = floating.root.as_mut()
            && let result @ Some(_) = set_split_ratio_in_node(root, group_id, ratio_bp)
        {
            return result;
        }
    }
    None
}

/// Maximum number of commands in one atomic workspace command plan. Batching
/// is intended for small keyboard/menu gestures, not unbounded scripts.
pub const MAX_COMMAND_STEPS: usize = 16;
/// Default edge strip fraction used for drop-zone hit testing. The center is
/// the remaining interior; edges mean split insertion and center means tabs.
pub const DEFAULT_DROP_EDGE_FRACTION: f64 = 0.25;

/// One executable workspace operation. Pointer drops, keyboard commands and
/// single-click menu items all use this same plan representation, so equivalent
/// gestures cannot diverge into separate mutation implementations.
#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceCommand {
    MovePanel {
        panel: PanelId,
        target: PanelMoveTarget,
    },
    MoveGroup {
        group: GroupId,
        target: GroupMoveTarget,
    },
    ClosePanel {
        panel: PanelId,
    },
    CloseGroup {
        group: GroupId,
    },
    ReopenPanel {
        panel: PanelId,
        target: PanelMoveTarget,
    },
    ReopenPanelWithFallback {
        request: ReopenPanelWithFallbackRequest,
    },
    ReopenGroup {
        group: GroupId,
        target: GroupMoveTarget,
    },
    CollapseGroup {
        group: GroupId,
    },
    ExpandGroup {
        group: GroupId,
    },
    MaximizeGroup {
        window: WindowId,
        group: GroupId,
    },
    RestoreWindow {
        window: WindowId,
    },
    RedockWindow {
        window: WindowId,
        placement: RedockPlacement,
    },
    GatherFloats {
        area: Rect,
        arrangement: EqualArrangement,
    },
    GatherToMain {
        request: GatherToMainRequest,
    },
    EqualizeSubtree {
        group: GroupId,
    },
    EqualizeWindow {
        window: WindowId,
    },
    ArrangeWindow {
        window: WindowId,
        arrangement: EqualArrangement,
        new_split_groups: Vec<GroupId>,
    },
    ArrangeGrid {
        request: GridArrangementRequest,
    },
    MoveTabGroupIntoStack {
        request: TabGroupStackMoveRequest,
    },
    MoveGroupToWindowEdge {
        request: GroupEdgeMoveRequest,
    },
    ActivateTab {
        panel: PanelId,
    },
    SetSplitRatio {
        group: GroupId,
        ratio_bp: u16,
    },
    /// Replace the staged topology with a host-selected snapshot, normally a
    /// factory/personal preset or reset layout. The committed revision still
    /// advances from the transaction base; the snapshot revision is not reused.
    ResetToWorkspace {
        workspace: Box<Workspace>,
    },
}

/// Bounded atomic command plan. Execution stages commands in order inside one
/// revision-checked transaction; the host still owns preview, commit or cancel.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceCommandPlan {
    commands: Vec<WorkspaceCommand>,
}

impl WorkspaceCommandPlan {
    pub fn single(command: WorkspaceCommand) -> Self {
        Self {
            commands: vec![command],
        }
    }

    pub fn new(commands: Vec<WorkspaceCommand>) -> Result<Self, CommandPlanError> {
        if commands.is_empty() {
            return Err(CommandPlanError::EmptyPlan);
        }
        if commands.len() > MAX_COMMAND_STEPS {
            return Err(CommandPlanError::TooManySteps {
                count: commands.len(),
            });
        }
        Ok(Self { commands })
    }

    pub fn commands(&self) -> &[WorkspaceCommand] {
        &self.commands
    }

    /// Stage every command in order on an existing transaction. The plan is
    /// atomic at transaction scope: if any step fails, all earlier steps in
    /// this plan are rolled back before the error is returned.
    pub fn execute(
        &self,
        transaction: &mut WorkspaceTransaction,
        panels: &PanelCatalog,
    ) -> Result<(), TransactionError> {
        let before = transaction.workspace.clone();
        for command in &self.commands {
            let result = match command {
                WorkspaceCommand::MovePanel { panel, target } => {
                    transaction.move_panel(panels, *panel, *target)
                }
                WorkspaceCommand::MoveGroup { group, target } => {
                    transaction.move_group(panels, *group, *target)
                }
                WorkspaceCommand::ClosePanel { panel } => transaction.close_panel(panels, *panel),
                WorkspaceCommand::CloseGroup { group } => transaction.close_group(panels, *group),
                WorkspaceCommand::ReopenPanel { panel, target } => {
                    transaction.reopen_panel(panels, *panel, *target)
                }
                WorkspaceCommand::ReopenPanelWithFallback { request } => transaction
                    .reopen_panel_with_fallback(panels, *request)
                    .map(|_| ()),
                WorkspaceCommand::ReopenGroup { group, target } => {
                    transaction.reopen_group(panels, *group, *target)
                }
                WorkspaceCommand::CollapseGroup { group } => {
                    transaction.collapse_group(panels, *group)
                }
                WorkspaceCommand::ExpandGroup { group } => transaction.expand_group(panels, *group),
                WorkspaceCommand::MaximizeGroup { window, group } => {
                    transaction.maximize_group(panels, *window, *group)
                }
                WorkspaceCommand::RestoreWindow { window } => {
                    transaction.restore_window(panels, *window)
                }
                WorkspaceCommand::RedockWindow { window, placement } => {
                    transaction.redock_window(panels, *window, *placement)
                }
                WorkspaceCommand::GatherFloats { area, arrangement } => {
                    transaction.gather_floats(panels, *area, *arrangement)
                }
                WorkspaceCommand::GatherToMain { request } => {
                    transaction.gather_to_main(panels, request)
                }
                WorkspaceCommand::EqualizeSubtree { group } => {
                    transaction.equalize_subtree(panels, *group)
                }
                WorkspaceCommand::EqualizeWindow { window } => {
                    transaction.equalize_window(panels, *window)
                }
                WorkspaceCommand::ArrangeWindow {
                    window,
                    arrangement,
                    new_split_groups,
                } => transaction.arrange_window(panels, *window, *arrangement, new_split_groups),
                WorkspaceCommand::ArrangeGrid { request } => {
                    transaction.arrange_grid(panels, request)
                }
                WorkspaceCommand::MoveTabGroupIntoStack { request } => {
                    transaction.move_tab_group_into_stack(panels, *request)
                }
                WorkspaceCommand::MoveGroupToWindowEdge { request } => {
                    transaction.move_group_to_window_edge(panels, *request)
                }
                WorkspaceCommand::ActivateTab { panel } => transaction.activate_tab(panels, *panel),
                WorkspaceCommand::SetSplitRatio { group, ratio_bp } => {
                    transaction.set_split_ratio(panels, *group, *ratio_bp)
                }
                WorkspaceCommand::ResetToWorkspace { workspace } => {
                    transaction.replace_workspace(panels, workspace.as_ref().clone())
                }
            };
            if let Err(error) = result {
                transaction.workspace = before;
                return Err(error);
            }
        }
        Ok(())
    }
}

/// Preview a command plan in a fresh transaction without mutating the
/// workspace. The returned full solution is the exact geometry a host can use
/// for drop labels, future rectangles and keyboard/menu previews.
pub fn preview_command_plan(
    workspace: &Workspace,
    panels: &PanelCatalog,
    main_rect: Rect,
    plan: &WorkspaceCommandPlan,
) -> Result<TransactionPreview, TransactionError> {
    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, panels)?;
    transaction.preview(panels, main_rect)
}

/// Preview exact post-plan rectangles for existing group subtrees. This uses
/// the same `WorkspaceCommandPlan::execute` transaction path as a commit and
/// then solves the staged workspace once. It never derives edge previews by
/// halving a target rectangle: minima, collapse, maximize projections and
/// insufficient-space outcomes are exactly those of the staged commit plan.
/// The base workspace is not mutated.
pub fn preview_moved_group_rectangles(
    workspace: &Workspace,
    panels: &PanelCatalog,
    main_rect: Rect,
    plan: &WorkspaceCommandPlan,
    groups: &[GroupId],
) -> Result<MovedGroupPlanPreview, TransactionError> {
    if groups.is_empty() {
        return Err(TransactionError::InvalidGeometryPreview {
            reason: "at least one group is required",
        });
    }
    if groups.len() > MAX_PANELS {
        return Err(TransactionError::InvalidGeometryPreview {
            reason: "group preview count exceeds panel bound",
        });
    }
    let mut unique = BTreeSet::new();
    for group in groups {
        if !unique.insert(*group) {
            return Err(TransactionError::InvalidGeometryPreview {
                reason: "duplicate group preview request",
            });
        }
    }

    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, panels)?;
    let staged = transaction.staged_workspace().clone();
    let preview = transaction.preview(panels, main_rect)?;
    let solution = match &preview.outcome {
        SolveOutcome::Solved(solution) => Some(solution),
        SolveOutcome::InsufficientSpace(_) => None,
    };

    let mut previews = Vec::with_capacity(groups.len());
    for group in groups {
        let mut topology_window = None;
        let mut subtree = None;
        if let Some(node) = find_group_node(staged.main(), *group) {
            topology_window = Some(WindowId::MAIN);
            subtree = Some(node);
        } else {
            for floating in staged.floats() {
                if let Some(node) = find_group_node(&floating.root, *group) {
                    topology_window = Some(floating.window);
                    subtree = Some(node);
                    break;
                }
            }
        }
        let Some(subtree) = subtree else {
            return Err(TransactionError::UnknownGroup { group: *group });
        };
        let mut owned = BTreeSet::new();
        collect_panels_in_node(subtree, &mut owned);
        let panel_rects = solution
            .map(|solution| {
                solution
                    .panels
                    .iter()
                    .copied()
                    .filter(|entry| owned.contains(&entry.panel))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let rects = panel_rects
            .iter()
            .map(|entry| entry.rect)
            .collect::<Vec<_>>();
        let bounding_rect = union_rectangles(&rects);
        previews.push(GroupRectanglesPreview {
            group: *group,
            topology_window,
            bounding_rect,
            panel_rects,
        });
    }
    Ok(MovedGroupPlanPreview {
        outcome: preview.outcome,
        groups: previews,
    })
}

/// Command-plan construction failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CommandPlanError {
    EmptyPlan,
    TooManySteps { count: usize },
    UnknownPanel { panel: PanelId },
    UnknownGroup { group: GroupId },
    TargetGroupNotFound { group: GroupId },
    TargetNotTabGroup { group: GroupId },
    TargetNotSplitGroup { group: GroupId },
    InvalidDropTarget { reason: &'static str },
    InvalidCommand { reason: &'static str },
}

impl fmt::Display for CommandPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPlan => f.write_str("command plan is empty"),
            Self::TooManySteps { count } => {
                write!(
                    f,
                    "command plan has {count} steps, above {MAX_COMMAND_STEPS}"
                )
            }
            Self::UnknownPanel { panel } => {
                write!(f, "panel {} is not visible for command planning", panel.0)
            }
            Self::UnknownGroup { group } => {
                write!(f, "group {} is not visible for command planning", group.0)
            }
            Self::TargetGroupNotFound { group } => {
                write!(f, "drop target group {} was not found", group.0)
            }
            Self::TargetNotTabGroup { group } => {
                write!(f, "drop target group {} is not a tab group", group.0)
            }
            Self::TargetNotSplitGroup { group } => {
                write!(f, "splitter target group {} is not a split group", group.0)
            }
            Self::InvalidDropTarget { reason } => write!(f, "invalid drop target: {reason}"),
            Self::InvalidCommand { reason } => write!(f, "invalid keyboard command: {reason}"),
        }
    }
}

impl Error for CommandPlanError {}

/// Drop edge. Left/right produce horizontal splits; top/bottom produce
/// vertical splits. The same enum is also used for directional keyboard moves.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum DropEdge {
    Left,
    Right,
    Top,
    Bottom,
}

/// Drop-zone semantics: center joins the target tab stack; an edge splits the
/// target group on that side.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum DropZoneKind {
    Center,
    Edge(DropEdge),
}

/// Geometry-independent drop target. Keyboard and menu commands can construct
/// this directly; pointer hit testing returns the same value inside `DropZone`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct DropTarget {
    pub window: WindowId,
    pub group: GroupId,
    pub kind: DropZoneKind,
}

/// One hit-testable drop zone. `target_rect` is the whole tab-group rectangle;
/// `zone_rect` is the edge/center strip used for hit testing and preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropZone {
    pub target: DropTarget,
    pub target_rect: Rect,
    pub zone_rect: Rect,
}

impl DropZone {
    pub const fn target(&self) -> DropTarget {
        self.target
    }
}

/// Host-configurable drop-zone strip policy. Values must be finite and in
/// `(0, 0.5]`; the default is 25% edge strips.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropZonePolicy {
    pub edge_fraction: f64,
}

impl DropZonePolicy {
    pub fn new(edge_fraction: f64) -> Option<Self> {
        (edge_fraction.is_finite() && edge_fraction > 0.0 && edge_fraction <= 0.5)
            .then_some(Self { edge_fraction })
    }
}

impl Default for DropZonePolicy {
    fn default() -> Self {
        Self {
            edge_fraction: DEFAULT_DROP_EDGE_FRACTION,
        }
    }
}

#[derive(Clone, Copy)]
struct TabRectFacts {
    window: WindowId,
    group: GroupId,
    rect: Rect,
}

fn tab_rect_facts(solution: &LayoutSolution) -> Vec<TabRectFacts> {
    let mut facts = Vec::<TabRectFacts>::new();
    for panel in &solution.panels {
        if !facts
            .iter()
            .any(|entry| entry.window == panel.window && entry.group == panel.group)
        {
            facts.push(TabRectFacts {
                window: panel.window,
                group: panel.group,
                rect: panel.rect,
            });
        }
    }
    facts
}

/// Return bounded center and edge drop zones for every solved tab group. Zones
/// are generic interaction geometry and contain no panel-specific sizing.
pub fn drop_zones(solution: &LayoutSolution, policy: DropZonePolicy) -> Vec<DropZone> {
    let mut zones = Vec::new();
    for facts in tab_rect_facts(solution) {
        let rect = facts.rect;
        let edge_width = rect.width() * policy.edge_fraction;
        let edge_height = rect.height() * policy.edge_fraction;
        let center_width = (rect.width() - 2.0 * edge_width).max(0.0);
        let center_height = (rect.height() - 2.0 * edge_height).max(0.0);
        let candidates = [
            (
                DropZoneKind::Edge(DropEdge::Left),
                Rect::new(rect.x(), rect.y(), edge_width, rect.height()),
            ),
            (
                DropZoneKind::Edge(DropEdge::Right),
                Rect::new(
                    rect.x() + rect.width() - edge_width,
                    rect.y(),
                    edge_width,
                    rect.height(),
                ),
            ),
            (
                DropZoneKind::Edge(DropEdge::Top),
                Rect::new(rect.x(), rect.y(), rect.width(), edge_height),
            ),
            (
                DropZoneKind::Edge(DropEdge::Bottom),
                Rect::new(
                    rect.x(),
                    rect.y() + rect.height() - edge_height,
                    rect.width(),
                    edge_height,
                ),
            ),
            (
                DropZoneKind::Center,
                Rect::new(
                    rect.x() + edge_width,
                    rect.y() + edge_height,
                    center_width,
                    center_height,
                ),
            ),
        ];
        for (kind, zone_rect) in candidates {
            if let Ok(zone_rect) = zone_rect {
                zones.push(DropZone {
                    target: DropTarget {
                        window: facts.window,
                        group: facts.group,
                        kind,
                    },
                    target_rect: rect,
                    zone_rect,
                });
            }
        }
    }
    zones
}

fn rect_contains(rect: Rect, x: f64, y: f64) -> bool {
    x >= rect.x() && x <= rect.x() + rect.width() && y >= rect.y() && y <= rect.y() + rect.height()
}

fn hit_test_drop_zone_impl(
    solution: &LayoutSolution,
    window: Option<WindowId>,
    x: f64,
    y: f64,
    policy: DropZonePolicy,
) -> Option<DropZone> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let zones = drop_zones(solution, policy);
    let facts = tab_rect_facts(solution);
    for facts in facts.iter().rev() {
        if window.is_some_and(|window| facts.window != window) {
            continue;
        }
        for kind in [
            DropZoneKind::Edge(DropEdge::Left),
            DropZoneKind::Edge(DropEdge::Right),
            DropZoneKind::Edge(DropEdge::Top),
            DropZoneKind::Edge(DropEdge::Bottom),
            DropZoneKind::Center,
        ] {
            if let Some(zone) = zones.iter().copied().find(|zone| {
                zone.target.window == facts.window
                    && zone.target.group == facts.group
                    && zone.target.kind == kind
            }) && zone.zone_rect.width() > 0.0
                && zone.zone_rect.height() > 0.0
                && rect_contains(zone.zone_rect, x, y)
            {
                return Some(zone);
            }
        }
    }
    None
}

/// Hit-test a finite logical point. Edge zones are tested before center zones;
/// later solved roots win ties, matching normal back-to-front host ordering.
pub fn hit_test_drop_zone(
    solution: &LayoutSolution,
    x: f64,
    y: f64,
    policy: DropZonePolicy,
) -> Option<DropZone> {
    hit_test_drop_zone_impl(solution, None, x, y, policy)
}

/// Hit-test a logical point only against zones owned by one window. This is
/// useful when a host supplies per-client solver solutions in a multi-window
/// compositor or a combined solution whose logical spaces overlap.
pub fn hit_test_drop_zone_in_window(
    solution: &LayoutSolution,
    window: WindowId,
    x: f64,
    y: f64,
    policy: DropZonePolicy,
) -> Option<DropZone> {
    hit_test_drop_zone_impl(solution, Some(window), x, y, policy)
}

/// Visibility/currency state of a caller-supplied client surface. Hidden
/// surfaces are transparent and excluded before clipping. Stale surfaces are
/// excluded from drop hit-testing but still occlude lower surfaces because the
/// caller presented them in the back-to-front compositor order.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum DropSurfaceState {
    Active,
    Hidden,
    Stale,
}

/// One project-independent client surface used for multi-window drop routing.
/// Surfaces are supplied back-to-front. `client_rect` is physical display
/// geometry; `logical_origin_x/y` is the logical solver coordinate represented
/// by the rectangle's top-left corner; `scale_percent` converts physical
/// offsets into logical units. `solution` is the solver output for this client.
#[derive(Clone, Debug)]
pub struct DropClientSurface<'a> {
    pub window: WindowId,
    pub client_rect: Rect,
    pub logical_origin_x: f64,
    pub logical_origin_y: f64,
    pub scale_percent: f64,
    pub state: DropSurfaceState,
    pub solution: &'a LayoutSolution,
}

/// Routed logical pointer and optional drop zone. `zone` is `None` when the
/// frontmost active clipped surface contains the pointer but no drop zone does;
/// routing does not fall through to an occluded rear surface in that case.
#[derive(Clone, Debug, PartialEq)]
pub struct RoutedDrop {
    pub window: WindowId,
    pub surface_index: usize,
    pub logical_x: f64,
    pub logical_y: f64,
    pub zone: Option<DropZone>,
}

/// Result of routing through client surfaces. `StaleSurface` means a stale
/// front surface clipped the pointer: no drop target is returned and lower
/// surfaces remain occluded.
#[derive(Clone, Debug, PartialEq)]
pub enum DropRouteOutcome {
    NoSurface,
    Routed(RoutedDrop),
    StaleSurface {
        window: WindowId,
        surface_index: usize,
    },
}

/// Drop-routing input failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DropRoutingError {
    InvalidSurface {
        window: WindowId,
        reason: &'static str,
    },
}

impl fmt::Display for DropRoutingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSurface { window, reason } => {
                write!(
                    f,
                    "drop surface for window {} is invalid: {reason}",
                    window.0
                )
            }
        }
    }
}

impl Error for DropRoutingError {}

fn client_rect_contains(rect: Rect, x: f64, y: f64) -> bool {
    x >= rect.x() && x < rect.right() && y >= rect.y() && y < rect.bottom()
}

/// Route a physical display point through caller-supplied back-to-front client
/// surfaces and hit-test the frontmost active surface's solver solution. The
/// shared seam between adjacent rectangles belongs to the rectangle whose
/// origin is at that seam: surface intervals are half-open (`[left,right)`,
/// `[top,bottom)`), making cross-DPI adjacent edges deterministic. Hidden
/// surfaces are transparent; stale surfaces are excluded from hit-testing but
/// still occlude lower surfaces.
pub fn route_drop_position(
    x: f64,
    y: f64,
    surfaces: &[DropClientSurface<'_>],
    policy: DropZonePolicy,
) -> Result<DropRouteOutcome, DropRoutingError> {
    if !x.is_finite() || !y.is_finite() {
        return Ok(DropRouteOutcome::NoSurface);
    }
    for (index, surface) in surfaces.iter().enumerate().rev() {
        if surface.state == DropSurfaceState::Hidden {
            continue;
        }
        if !client_rect_contains(surface.client_rect, x, y) {
            continue;
        }
        if surface.state == DropSurfaceState::Stale {
            return Ok(DropRouteOutcome::StaleSurface {
                window: surface.window,
                surface_index: index,
            });
        }
        if !surface.scale_percent.is_finite() || surface.scale_percent <= 0.0 {
            return Err(DropRoutingError::InvalidSurface {
                window: surface.window,
                reason: "scale must be finite and positive",
            });
        }
        if !surface.logical_origin_x.is_finite() || !surface.logical_origin_y.is_finite() {
            return Err(DropRoutingError::InvalidSurface {
                window: surface.window,
                reason: "logical origin must be finite",
            });
        }
        let scale = 100.0 / surface.scale_percent;
        let logical_x = surface.logical_origin_x + (x - surface.client_rect.x()) * scale;
        let logical_y = surface.logical_origin_y + (y - surface.client_rect.y()) * scale;
        if !logical_x.is_finite() || !logical_y.is_finite() {
            return Err(DropRoutingError::InvalidSurface {
                window: surface.window,
                reason: "logical coordinate transform overflowed",
            });
        }
        let zone = hit_test_drop_zone_in_window(
            surface.solution,
            surface.window,
            logical_x,
            logical_y,
            policy,
        );
        return Ok(DropRouteOutcome::Routed(RoutedDrop {
            window: surface.window,
            surface_index: index,
            logical_x,
            logical_y,
            zone,
        }));
    }
    Ok(DropRouteOutcome::NoSurface)
}

fn edge_axis_and_side(edge: DropEdge) -> (Axis, SplitSide) {
    match edge {
        DropEdge::Left => (Axis::Horizontal, SplitSide::First),
        DropEdge::Right => (Axis::Horizontal, SplitSide::Second),
        DropEdge::Top => (Axis::Vertical, SplitSide::First),
        DropEdge::Bottom => (Axis::Vertical, SplitSide::Second),
    }
}

/// Host-supplied group IDs used when a drop or keyboard move creates a split
/// and, for panel moves, the moved panel's new tab group. Center-tab drops do
/// not consume these IDs but accept the same value for uniform host planning.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct DropCommandIds {
    pub new_split_group: GroupId,
    pub new_tab_group: GroupId,
}

/// Result of traversing directional keyboard drop candidates until a legal
/// destination is found. `target` and `plan` are the same typed destination and
/// command plan a genuine pointer drop would use. `skipped` preserves the
/// directional targets that were rejected before the first legal target, in
/// traversal order.
#[derive(Clone, Debug, PartialEq)]
pub struct LegalDropTraversal {
    pub target: DropTarget,
    pub plan: WorkspaceCommandPlan,
    pub skipped: Vec<DropTarget>,
}

/// Host docking restrictions layered over the pure geometry/transaction model.
/// Empty `allowed_edges` means no edge is allowed; use `Default` for the normal
/// four-edge policy. Panel/group IDs are host-owned metadata and are only
/// compared, never interpreted.
#[derive(Clone, Debug, PartialEq)]
pub struct DockingRestrictions {
    pub pinned_moving_panels: Vec<PanelId>,
    pub pinned_moving_groups: Vec<GroupId>,
    pub pinned_target_groups: Vec<GroupId>,
    pub pinned_target_owner_panels: Vec<PanelId>,
    pub allowed_edges: Vec<DropEdge>,
    pub allow_center: bool,
}

impl Default for DockingRestrictions {
    fn default() -> Self {
        Self {
            pinned_moving_panels: Vec::new(),
            pinned_moving_groups: Vec::new(),
            pinned_target_groups: Vec::new(),
            pinned_target_owner_panels: Vec::new(),
            allowed_edges: vec![
                DropEdge::Left,
                DropEdge::Right,
                DropEdge::Top,
                DropEdge::Bottom,
            ],
            allow_center: true,
        }
    }
}

/// Deterministic reason a candidate is not admitted. Multiple target-side
/// reasons are retained together in candidate evaluation order.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum DockingRefusalReason {
    PinnedTargetOwner,
    TargetEdgeNotAllowed,
    CenterNotAllowed,
    TransactionIllegal,
}

/// A directional candidate rejected before selection, with all target-side
/// restriction reasons or `TransactionIllegal` when the genuine pointer plan
/// failed topology/transaction validation.
#[derive(Clone, Debug, PartialEq)]
pub struct DockingTargetRefusal {
    pub target: DropTarget,
    pub reasons: Vec<DockingRefusalReason>,
}

/// Restricted traversal outcome. `legal` is the first unrestricted,
/// transaction-legal pointer-equivalent target in deterministic directional
/// order; `refusals` preserves every candidate rejected before it (or all
/// candidates when no legal target exists).
#[derive(Clone, Debug, PartialEq)]
pub struct RestrictedDockingTraversal {
    pub legal: Option<LegalDropTraversal>,
    pub refusals: Vec<DockingTargetRefusal>,
}

/// Request for one restricted directional panel-docking traversal.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct RestrictedPanelDockingRequest {
    pub panel: PanelId,
    pub direction: DropEdge,
    pub ids: DropCommandIds,
    pub activate: bool,
}

/// Source/direction restriction or underlying command-plan failure.
#[derive(Clone, Debug, PartialEq)]
pub enum RestrictedDockingError {
    MovingPanelPinned { panel: PanelId },
    MovingGroupPinned { group: GroupId },
    DirectionNotAllowed { direction: DropEdge },
    CommandPlan(CommandPlanError),
}

impl fmt::Display for RestrictedDockingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MovingPanelPinned { panel } => {
                write!(f, "moving panel {} is pinned", panel.0)
            }
            Self::MovingGroupPinned { group } => {
                write!(f, "moving group {} is pinned", group.0)
            }
            Self::DirectionNotAllowed { direction } => {
                write!(f, "docking direction {direction:?} is not allowed")
            }
            Self::CommandPlan(error) => write!(f, "restricted docking failed: {error}"),
        }
    }
}

impl Error for RestrictedDockingError {}

impl From<CommandPlanError> for RestrictedDockingError {
    fn from(error: CommandPlanError) -> Self {
        Self::CommandPlan(error)
    }
}

fn tab_members_for_group(workspace: &Workspace, group: GroupId) -> Option<Vec<PanelId>> {
    let node = find_group_node(workspace.main(), group).or_else(|| {
        workspace
            .floats()
            .iter()
            .find_map(|floating| find_group_node(&floating.root, group))
    })?;
    match node {
        LayoutNode::Tabs(group) => Some(group.members.clone()),
        LayoutNode::Split(_) => None,
    }
}

/// Evaluate target-side host restrictions for one typed drop target. This
/// helper is pure inspection: an empty result means the host restrictions do
/// not refuse the target, while topology/transaction legality remains the
/// command planner's responsibility.
pub fn docking_target_refusal_reasons(
    workspace: &Workspace,
    target: DropTarget,
    restrictions: &DockingRestrictions,
) -> Vec<DockingRefusalReason> {
    let mut reasons = Vec::new();
    if restrictions.pinned_target_groups.contains(&target.group)
        || tab_members_for_group(workspace, target.group).is_some_and(|members| {
            members
                .iter()
                .any(|panel| restrictions.pinned_target_owner_panels.contains(panel))
        })
    {
        reasons.push(DockingRefusalReason::PinnedTargetOwner);
    }
    match target.kind {
        DropZoneKind::Center => {
            if !restrictions.allow_center {
                reasons.push(DockingRefusalReason::CenterNotAllowed);
            }
        }
        DropZoneKind::Edge(edge) => {
            if !restrictions.allowed_edges.contains(&edge) {
                reasons.push(DockingRefusalReason::TargetEdgeNotAllowed);
            }
        }
    }
    reasons
}

fn validate_drop_target(workspace: &Workspace, target: DropTarget) -> Result<(), CommandPlanError> {
    if group_window_in_workspace(workspace, target.group) != Some(target.window) {
        return Err(CommandPlanError::TargetGroupNotFound {
            group: target.group,
        });
    }
    Ok(())
}

fn target_tab_len(workspace: &Workspace, group_id: GroupId) -> Result<usize, CommandPlanError> {
    let node = find_group_node(workspace.main(), group_id).or_else(|| {
        workspace
            .floats()
            .iter()
            .find_map(|floating| find_group_node(&floating.root, group_id))
    });
    let Some(node) = node else {
        return Err(CommandPlanError::TargetGroupNotFound { group: group_id });
    };
    match node {
        LayoutNode::Tabs(group) => Ok(group.members.len()),
        LayoutNode::Split(_) => Err(CommandPlanError::TargetNotTabGroup { group: group_id }),
    }
}

/// Plan a panel move for a pointer/menu/keyboard drop target. Center appends
/// using correct post-removal tab indices, including reorder within one group;
/// edges create the same split target shape independent of input modality.
pub fn plan_panel_move_to_drop(
    workspace: &Workspace,
    panel: PanelId,
    target: DropTarget,
    ids: DropCommandIds,
    activate: bool,
) -> Result<WorkspaceCommandPlan, CommandPlanError> {
    if group_containing_panel_in_workspace(workspace, panel).is_none() {
        return Err(CommandPlanError::UnknownPanel { panel });
    }
    validate_drop_target(workspace, target)?;
    let move_target = match target.kind {
        DropZoneKind::Center => {
            let len = target_tab_len(workspace, target.group)?;
            let containing_group = group_containing_panel_in_workspace(workspace, panel);
            let post_removal_len = if containing_group == Some(target.group) {
                len.saturating_sub(1)
            } else {
                len
            };
            PanelMoveTarget::Tabs {
                group: target.group,
                index: post_removal_len,
                activate,
            }
        }
        DropZoneKind::Edge(edge) => {
            let (axis, side) = edge_axis_and_side(edge);
            PanelMoveTarget::BesideGroup {
                target_group: target.group,
                new_split_group: ids.new_split_group,
                new_tab_group: ids.new_tab_group,
                axis,
                ratio_bp: 5_000,
                side,
            }
        }
    };
    Ok(WorkspaceCommandPlan::single(WorkspaceCommand::MovePanel {
        panel,
        target: move_target,
    }))
}

/// Plan a whole-group move to an edge split target. Center tab drops are not
/// defined for whole groups because preserving the subtree as a group is more
/// important than merging its members; hosts should offer edge targets instead.
pub fn plan_group_move_to_drop(
    workspace: &Workspace,
    group: GroupId,
    target: DropTarget,
    new_split_group: GroupId,
) -> Result<WorkspaceCommandPlan, CommandPlanError> {
    if !group_exists_in_workspace(workspace, group) {
        return Err(CommandPlanError::UnknownGroup { group });
    }
    validate_drop_target(workspace, target)?;
    let DropZoneKind::Edge(edge) = target.kind else {
        return Err(CommandPlanError::InvalidDropTarget {
            reason: "whole groups require an edge split target",
        });
    };
    let (axis, side) = edge_axis_and_side(edge);
    Ok(WorkspaceCommandPlan::single(WorkspaceCommand::MoveGroup {
        group,
        target: GroupMoveTarget::BesideGroup {
            target_group: target.group,
            new_split_group,
            axis,
            ratio_bp: 5_000,
            side,
        },
    }))
}

fn rect_center(rect: Rect) -> (f64, f64) {
    (
        rect.x() + rect.width() / 2.0,
        rect.y() + rect.height() / 2.0,
    )
}

fn overlap_length(first_start: f64, first_end: f64, second_start: f64, second_end: f64) -> f64 {
    (first_end.min(second_end) - first_start.max(second_start)).max(0.0)
}

fn directional_target_order(
    facts: &[TabRectFacts],
    source_rect: Rect,
    excluded_groups: &BTreeSet<GroupId>,
    direction: DropEdge,
) -> Vec<DropTarget> {
    #[derive(Clone, Copy)]
    struct ScoredTarget {
        score: f64,
        group: GroupId,
        window: WindowId,
    }
    fn sort_targets(targets: &mut [ScoredTarget]) {
        targets.sort_by(|left, right| {
            left.score
                .total_cmp(&right.score)
                .then_with(|| left.group.cmp(&right.group))
                .then_with(|| left.window.cmp(&right.window))
        });
    }

    let (source_x, source_y) = rect_center(source_rect);
    let mut overlapped = Vec::new();
    let mut fallback = Vec::new();
    for candidate in facts
        .iter()
        .copied()
        .filter(|entry| !excluded_groups.contains(&entry.group))
    {
        let (candidate_x, candidate_y) = rect_center(candidate.rect);
        let distance = match direction {
            DropEdge::Left => source_x - candidate_x,
            DropEdge::Right => candidate_x - source_x,
            DropEdge::Top => source_y - candidate_y,
            DropEdge::Bottom => candidate_y - source_y,
        };
        if distance <= 0.0 {
            continue;
        }
        let perpendicular_overlap = match direction {
            DropEdge::Left | DropEdge::Right => overlap_length(
                source_rect.y(),
                source_rect.y() + source_rect.height(),
                candidate.rect.y(),
                candidate.rect.y() + candidate.rect.height(),
            ),
            DropEdge::Top | DropEdge::Bottom => overlap_length(
                source_rect.x(),
                source_rect.x() + source_rect.width(),
                candidate.rect.x(),
                candidate.rect.x() + candidate.rect.width(),
            ),
        };
        let perpendicular_distance = match direction {
            DropEdge::Left | DropEdge::Right => (candidate_y - source_y).abs(),
            DropEdge::Top | DropEdge::Bottom => (candidate_x - source_x).abs(),
        };
        let scored = ScoredTarget {
            score: distance + perpendicular_distance,
            group: candidate.group,
            window: candidate.window,
        };
        if perpendicular_overlap > 0.0 {
            overlapped.push(scored);
        } else {
            fallback.push(scored);
        }
    }
    sort_targets(&mut overlapped);
    sort_targets(&mut fallback);
    overlapped
        .into_iter()
        .chain(fallback)
        .map(|candidate| DropTarget {
            window: candidate.window,
            group: candidate.group,
            kind: DropZoneKind::Edge(direction),
        })
        .collect()
}

fn choose_directional_target(
    facts: &[TabRectFacts],
    source_rect: Rect,
    excluded_groups: &BTreeSet<GroupId>,
    direction: DropEdge,
) -> Option<DropTarget> {
    directional_target_order(facts, source_rect, excluded_groups, direction)
        .into_iter()
        .next()
}

/// Choose the nearest solved neighbor in a keyboard move direction and return
/// the edge target that produces the same tree as a pointer drop on that edge.
/// Main and floating windows share logical coordinates, so candidates may cross
/// window edges. Candidates overlapping on the perpendicular axis are preferred;
/// ties use stable group IDs, so the result is deterministic.
pub fn directional_drop_target(
    solution: &LayoutSolution,
    window: WindowId,
    source_group: GroupId,
    direction: DropEdge,
) -> Option<DropTarget> {
    let facts = tab_rect_facts(solution);
    let source = facts
        .iter()
        .copied()
        .find(|entry| entry.window == window && entry.group == source_group)?;
    let excluded = BTreeSet::from([source_group]);
    choose_directional_target(&facts, source.rect, &excluded, direction)
}

/// Plan keyboard directional focus from the currently active panel using only
/// solved active panel rectangles. Hidden and collapsed content is absent from
/// the solution and inactive tab members are ignored. `window_order` is the
/// host's back-to-front main/floating window order; exact geometric ties prefer
/// the frontmost (later) window, then stable group/panel IDs. Candidates with
/// perpendicular overlap are preferred, with the same diagonal fallback rule as
/// directional move targeting. `Ok(None)` means there is no directional target.
pub fn plan_directional_focus(
    solution: &LayoutSolution,
    active_panel: PanelId,
    direction: DropEdge,
    window_order: &[WindowId],
) -> Result<Option<WorkspaceCommandPlan>, CommandPlanError> {
    if window_order.is_empty() {
        return Err(CommandPlanError::InvalidCommand {
            reason: "window order is empty",
        });
    }
    let mut unique_windows = BTreeSet::new();
    for window in window_order {
        if !unique_windows.insert(*window) {
            return Err(CommandPlanError::InvalidCommand {
                reason: "duplicate window in focus order",
            });
        }
    }
    let rank_of = |window: WindowId| {
        window_order
            .iter()
            .position(|candidate| *candidate == window)
            .ok_or(CommandPlanError::InvalidCommand {
                reason: "solution window missing from focus order",
            })
    };
    let active_entries = solution
        .panels
        .iter()
        .copied()
        .filter(|entry| entry.active)
        .collect::<Vec<_>>();
    for entry in &active_entries {
        rank_of(entry.window)?;
    }
    let Some(source) = active_entries
        .iter()
        .copied()
        .find(|entry| entry.panel == active_panel)
    else {
        if solution
            .panels
            .iter()
            .any(|entry| entry.panel == active_panel)
        {
            return Err(CommandPlanError::InvalidCommand {
                reason: "focus source is not the active tab",
            });
        }
        return Err(CommandPlanError::UnknownPanel {
            panel: active_panel,
        });
    };

    #[derive(Clone, Copy)]
    struct FocusCandidate {
        score: f64,
        rank: usize,
        group: GroupId,
        panel: PanelId,
    }
    fn better(candidate: FocusCandidate, best: Option<FocusCandidate>) -> bool {
        best.is_none_or(|best| {
            candidate.score < best.score
                || (candidate.score == best.score
                    && (candidate.rank > best.rank
                        || (candidate.rank == best.rank
                            && (candidate.group < best.group
                                || (candidate.group == best.group
                                    && candidate.panel < best.panel)))))
        })
    }

    let (source_x, source_y) = rect_center(source.rect);
    let mut overlapped: Option<FocusCandidate> = None;
    let mut fallback: Option<FocusCandidate> = None;
    for candidate in active_entries
        .iter()
        .copied()
        .filter(|entry| entry.panel != active_panel)
    {
        let (candidate_x, candidate_y) = rect_center(candidate.rect);
        let distance = match direction {
            DropEdge::Left => source_x - candidate_x,
            DropEdge::Right => candidate_x - source_x,
            DropEdge::Top => source_y - candidate_y,
            DropEdge::Bottom => candidate_y - source_y,
        };
        if distance <= 0.0 {
            continue;
        }
        let perpendicular_overlap = match direction {
            DropEdge::Left | DropEdge::Right => overlap_length(
                source.rect.y(),
                source.rect.y() + source.rect.height(),
                candidate.rect.y(),
                candidate.rect.y() + candidate.rect.height(),
            ),
            DropEdge::Top | DropEdge::Bottom => overlap_length(
                source.rect.x(),
                source.rect.x() + source.rect.width(),
                candidate.rect.x(),
                candidate.rect.x() + candidate.rect.width(),
            ),
        };
        let perpendicular_distance = match direction {
            DropEdge::Left | DropEdge::Right => (candidate_y - source_y).abs(),
            DropEdge::Top | DropEdge::Bottom => (candidate_x - source_x).abs(),
        };
        let rank = rank_of(candidate.window)?;
        let scored = FocusCandidate {
            score: distance + perpendicular_distance,
            rank,
            group: candidate.group,
            panel: candidate.panel,
        };
        if better(scored, fallback) {
            fallback = Some(scored);
        }
        if perpendicular_overlap > 0.0 && better(scored, overlapped) {
            overlapped = Some(scored);
        }
    }
    Ok(overlapped.or(fallback).map(|candidate| {
        WorkspaceCommandPlan::single(WorkspaceCommand::ActivateTab {
            panel: candidate.panel,
        })
    }))
}

/// Deterministic bulk retirement plan for panels whose optional providers were
/// removed. `plan` is `None` only when every requested panel was already
/// closed; when present it is one atomic command plan of `ClosePanel` commands
/// in ascending panel order.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderRetirementPlan {
    pub original_diagnostics: Vec<PanelDecodeFact>,
    pub retired_panels: Vec<PanelId>,
    pub already_retired_panels: Vec<PanelId>,
    pub plan: Option<WorkspaceCommandPlan>,
}

/// Bulk provider-retirement planning failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProviderRetirementPlanError {
    EmptyDiagnostics,
    TooManyDiagnostics { count: usize },
    DuplicateDiagnostic { panel: PanelId },
    AvailablePanel { panel: PanelId },
    UnknownPanel { panel: PanelId },
    CommandPlan(CommandPlanError),
}

impl fmt::Display for ProviderRetirementPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyDiagnostics => f.write_str("provider retirement diagnostics are empty"),
            Self::TooManyDiagnostics { count } => write!(
                f,
                "provider retirement received {count} diagnostics, above {MAX_PANELS}"
            ),
            Self::DuplicateDiagnostic { panel } => {
                write!(
                    f,
                    "duplicate provider retirement diagnostic for panel {}",
                    panel.0
                )
            }
            Self::AvailablePanel { panel } => {
                write!(
                    f,
                    "panel {} is still available and cannot be retired",
                    panel.0
                )
            }
            Self::UnknownPanel { panel } => {
                write!(f, "panel {} is not owned by the workspace", panel.0)
            }
            Self::CommandPlan(error) => write!(f, "provider retirement plan invalid: {error}"),
        }
    }
}

impl Error for ProviderRetirementPlanError {}

impl From<CommandPlanError> for ProviderRetirementPlanError {
    fn from(error: CommandPlanError) -> Self {
        Self::CommandPlan(error)
    }
}

/// Plan atomic retirement of visible panels whose optional providers are
/// unavailable or kind-mismatched. Diagnostics are sorted by panel ID for the
/// command plan, while the original input sequence is retained verbatim in the
/// report. Already closed panels are idempotently reported rather than
/// duplicated. Available, duplicate, unknown or unbounded inputs are rejected
/// before any command is created. Re-adding the closed panels uses the WS22
/// provider restoration transaction with host-supplied destinations.
pub fn plan_bulk_provider_retirement(
    workspace: &Workspace,
    diagnostics: &[PanelDecodeFact],
) -> Result<ProviderRetirementPlan, ProviderRetirementPlanError> {
    if diagnostics.is_empty() {
        return Err(ProviderRetirementPlanError::EmptyDiagnostics);
    }
    if diagnostics.len() > MAX_PANELS {
        return Err(ProviderRetirementPlanError::TooManyDiagnostics {
            count: diagnostics.len(),
        });
    }
    let mut sorted = diagnostics.to_vec();
    sorted.sort_by_key(|fact| fact.panel);
    for pair in sorted.windows(2) {
        if pair[0].panel == pair[1].panel {
            return Err(ProviderRetirementPlanError::DuplicateDiagnostic {
                panel: pair[0].panel,
            });
        }
    }

    let mut commands = Vec::new();
    let mut retired_panels = Vec::new();
    let mut already_retired_panels = Vec::new();
    for fact in &sorted {
        let panel = fact.panel;
        if fact.availability == PanelAvailability::Available {
            return Err(ProviderRetirementPlanError::AvailablePanel { panel });
        }
        if closed_contains_panel(workspace.closed_items(), panel) {
            already_retired_panels.push(panel);
        } else if group_containing_panel_in_workspace(workspace, panel).is_some() {
            retired_panels.push(panel);
            commands.push(WorkspaceCommand::ClosePanel { panel });
        } else {
            return Err(ProviderRetirementPlanError::UnknownPanel { panel });
        }
    }

    let plan = if commands.is_empty() {
        None
    } else {
        Some(WorkspaceCommandPlan::new(commands)?)
    };
    Ok(ProviderRetirementPlan {
        original_diagnostics: diagnostics.to_vec(),
        retired_panels,
        already_retired_panels,
        plan,
    })
}

/// Solve-aware focus reconciliation result after a topology/projection change.
/// `Preserved` means the prior focused panel is still the active solved tab and
/// no command should be emitted. `Restored` carries the exact activation plan
/// for the nearest visible owner. `NoVisibleOwner` means the current solution
/// has no active panel rectangles (for example everything is collapsed).
#[derive(Clone, Debug, PartialEq)]
pub enum FocusRestoration {
    Preserved {
        panel: PanelId,
    },
    Restored {
        panel: PanelId,
        group: GroupId,
        window: WindowId,
        plan: WorkspaceCommandPlan,
    },
    NoVisibleOwner,
}

fn validate_focus_window_order(
    solution: &LayoutSolution,
    window_order: &[WindowId],
) -> Result<(), CommandPlanError> {
    if window_order.is_empty() {
        return Err(CommandPlanError::InvalidCommand {
            reason: "window order is empty",
        });
    }
    let mut unique_windows = BTreeSet::new();
    for window in window_order {
        if !unique_windows.insert(*window) {
            return Err(CommandPlanError::InvalidCommand {
                reason: "duplicate window in focus order",
            });
        }
    }
    for entry in solution.panels.iter().filter(|entry| entry.active) {
        if !window_order.contains(&entry.window) {
            return Err(CommandPlanError::InvalidCommand {
                reason: "solution window missing from focus order",
            });
        }
    }
    Ok(())
}

fn rect_outside_distance(first: Rect, second: Rect) -> f64 {
    let dx = (second.x() - first.right())
        .max(first.x() - second.right())
        .max(0.0);
    let dy = (second.y() - first.bottom())
        .max(first.y() - second.bottom())
        .max(0.0);
    dx + dy
}

fn center_distance(first: Rect, second: Rect) -> f64 {
    let (first_x, first_y) = rect_center(first);
    let (second_x, second_y) = rect_center(second);
    (first_x - second_x).abs() + (first_y - second_y).abs()
}

/// Reconcile keyboard/menu focus after close, move, collapse or maximize using
/// the before/after solved active-panel rectangles. If the prior focus is
/// still visible and active it is preserved exactly. Otherwise the nearest
/// current active owner is selected by outside rectangle distance, then center
/// distance, then host back-to-front window order (later/frontmost wins), then
/// group and panel IDs. The returned plan is the same `ActivateTab` command
/// used by pointer and keyboard focus.
pub fn plan_focus_restoration_after_topology_change(
    previous_solution: &LayoutSolution,
    current_solution: &LayoutSolution,
    focused_panel: PanelId,
    window_order: &[WindowId],
) -> Result<FocusRestoration, CommandPlanError> {
    validate_focus_window_order(previous_solution, window_order)?;
    validate_focus_window_order(current_solution, window_order)?;

    let Some(previous) = previous_solution
        .panels
        .iter()
        .copied()
        .find(|entry| entry.panel == focused_panel)
    else {
        return Err(CommandPlanError::UnknownPanel {
            panel: focused_panel,
        });
    };
    if !previous.active {
        return Err(CommandPlanError::InvalidCommand {
            reason: "focus source is not the active tab",
        });
    }

    if current_solution
        .panels
        .iter()
        .any(|entry| entry.active && entry.panel == focused_panel)
    {
        return Ok(FocusRestoration::Preserved {
            panel: focused_panel,
        });
    }

    #[derive(Clone, Copy)]
    struct Candidate {
        outside: f64,
        center: f64,
        rank: usize,
        group: GroupId,
        panel: PanelId,
        window: WindowId,
    }
    fn better(candidate: Candidate, best: Option<Candidate>) -> bool {
        best.is_none_or(|best| {
            candidate.outside < best.outside
                || (candidate.outside == best.outside
                    && (candidate.center < best.center
                        || (candidate.center == best.center
                            && (candidate.rank > best.rank
                                || (candidate.rank == best.rank
                                    && (candidate.group < best.group
                                        || (candidate.group == best.group
                                            && candidate.panel < best.panel)))))))
        })
    }

    let mut best = None;
    for entry in current_solution
        .panels
        .iter()
        .copied()
        .filter(|entry| entry.active && entry.panel != focused_panel)
    {
        let rank = window_order
            .iter()
            .position(|window| *window == entry.window)
            .expect("validated focus window order");
        let candidate = Candidate {
            outside: rect_outside_distance(previous.rect, entry.rect),
            center: center_distance(previous.rect, entry.rect),
            rank,
            group: entry.group,
            panel: entry.panel,
            window: entry.window,
        };
        if better(candidate, best) {
            best = Some(candidate);
        }
    }

    Ok(best.map_or(FocusRestoration::NoVisibleOwner, |candidate| {
        FocusRestoration::Restored {
            panel: candidate.panel,
            group: candidate.group,
            window: candidate.window,
            plan: WorkspaceCommandPlan::single(WorkspaceCommand::ActivateTab {
                panel: candidate.panel,
            }),
        }
    }))
}

fn terminal_tab_group_ids(node: &LayoutNode, groups: &mut BTreeSet<GroupId>) {
    match node {
        LayoutNode::Tabs(group) => {
            groups.insert(group.id);
        }
        LayoutNode::Split(group) => {
            terminal_tab_group_ids(&group.first, groups);
            terminal_tab_group_ids(&group.second, groups);
        }
    }
}

fn union_rectangles(rects: &[Rect]) -> Option<Rect> {
    let first = rects.first().copied()?;
    let mut min_x = first.x();
    let mut min_y = first.y();
    let mut max_x = first.x() + first.width();
    let mut max_y = first.y() + first.height();
    for rect in rects.iter().copied().skip(1) {
        min_x = min_x.min(rect.x());
        min_y = min_y.min(rect.y());
        max_x = max_x.max(rect.x() + rect.width());
        max_y = max_y.max(rect.y() + rect.height());
    }
    Rect::new(min_x, min_y, max_x - min_x, max_y - min_y).ok()
}

fn bounds_for_groups(
    solution: &LayoutSolution,
    window: WindowId,
    groups: &BTreeSet<GroupId>,
) -> Option<Rect> {
    let mut seen = BTreeSet::new();
    let rects = solution
        .panels
        .iter()
        .filter(|panel| panel.window == window && groups.contains(&panel.group))
        .filter_map(|panel| seen.insert(panel.group).then_some(panel.rect))
        .collect::<Vec<_>>();
    union_rectangles(&rects)
}

/// Plan a directional keyboard panel move through the exact same drop-target
/// planner used for pointer/menu drops.
pub fn plan_keyboard_panel_move(
    workspace: &Workspace,
    solution: &LayoutSolution,
    panel: PanelId,
    direction: DropEdge,
    ids: DropCommandIds,
    activate: bool,
) -> Result<WorkspaceCommandPlan, CommandPlanError> {
    let source_group = group_containing_panel_in_workspace(workspace, panel)
        .ok_or(CommandPlanError::UnknownPanel { panel })?;
    let window = group_window_in_workspace(workspace, source_group)
        .ok_or(CommandPlanError::UnknownPanel { panel })?;
    let target = directional_drop_target(solution, window, source_group, direction).ok_or(
        CommandPlanError::InvalidDropTarget {
            reason: "no directional neighbor",
        },
    )?;
    plan_panel_move_to_drop(workspace, panel, target, ids, activate)
}

/// Plan a directional keyboard whole-group move through the exact same edge
/// drop-target planner used for pointer/menu drops.
pub fn plan_keyboard_group_move(
    workspace: &Workspace,
    solution: &LayoutSolution,
    group: GroupId,
    direction: DropEdge,
    new_split_group: GroupId,
) -> Result<WorkspaceCommandPlan, CommandPlanError> {
    if !group_exists_in_workspace(workspace, group) {
        return Err(CommandPlanError::UnknownGroup { group });
    }
    let window = group_window_in_workspace(workspace, group)
        .ok_or(CommandPlanError::UnknownGroup { group })?;
    let node = find_group_node(workspace.main(), group).or_else(|| {
        workspace
            .floats()
            .iter()
            .find_map(|floating| find_group_node(&floating.root, group))
    });
    let Some(node) = node else {
        return Err(CommandPlanError::UnknownGroup { group });
    };
    let mut excluded = BTreeSet::new();
    terminal_tab_group_ids(node, &mut excluded);
    let Some(source_rect) = bounds_for_groups(solution, window, &excluded) else {
        return Err(CommandPlanError::InvalidDropTarget {
            reason: "moving group has no solved geometry",
        });
    };
    let facts = tab_rect_facts(solution);
    let target = choose_directional_target(&facts, source_rect, &excluded, direction).ok_or(
        CommandPlanError::InvalidDropTarget {
            reason: "no directional neighbor",
        },
    )?;
    plan_group_move_to_drop(workspace, group, target, new_split_group)
}

fn command_plan_is_transaction_legal(
    workspace: &Workspace,
    panels: &PanelCatalog,
    plan: &WorkspaceCommandPlan,
) -> bool {
    let mut transaction = workspace.begin_transaction();
    plan.execute(&mut transaction, panels).is_ok()
}

/// Traverse directional keyboard panel-drop candidates in deterministic order
/// until one produces a transaction-legal command plan. Candidate construction
/// uses `plan_panel_move_to_drop`, so a returned target is a genuine pointer
/// drop destination rather than a keyboard-only approximation. Candidates whose
/// typed target is invalid or whose exact plan fails validation are skipped.
pub fn plan_next_legal_keyboard_panel_move(
    workspace: &Workspace,
    panels: &PanelCatalog,
    solution: &LayoutSolution,
    panel: PanelId,
    direction: DropEdge,
    ids: DropCommandIds,
    activate: bool,
) -> Result<Option<LegalDropTraversal>, CommandPlanError> {
    let source_group = group_containing_panel_in_workspace(workspace, panel)
        .ok_or(CommandPlanError::UnknownPanel { panel })?;
    let window = group_window_in_workspace(workspace, source_group)
        .ok_or(CommandPlanError::UnknownPanel { panel })?;
    let facts = tab_rect_facts(solution);
    let Some(source) = facts
        .iter()
        .copied()
        .find(|entry| entry.window == window && entry.group == source_group)
    else {
        return Err(CommandPlanError::InvalidDropTarget {
            reason: "moving panel has no solved geometry",
        });
    };
    let excluded = BTreeSet::from([source_group]);
    let mut skipped = Vec::new();
    for target in directional_target_order(&facts, source.rect, &excluded, direction) {
        match plan_panel_move_to_drop(workspace, panel, target, ids, activate) {
            Ok(plan) if command_plan_is_transaction_legal(workspace, panels, &plan) => {
                return Ok(Some(LegalDropTraversal {
                    target,
                    plan,
                    skipped,
                }));
            }
            _ => skipped.push(target),
        }
    }
    Ok(None)
}

/// Traverse directional keyboard whole-group drop candidates in deterministic
/// order until one produces a transaction-legal edge command plan. The exact
/// pointer-drop planner is used for every candidate; invalid descendants,
/// collapsed/hidden targets and depth overflows are skipped rather than
/// terminating the traversal at the nearest geometric candidate.
pub fn plan_next_legal_keyboard_group_move(
    workspace: &Workspace,
    panels: &PanelCatalog,
    solution: &LayoutSolution,
    group: GroupId,
    direction: DropEdge,
    new_split_group: GroupId,
) -> Result<Option<LegalDropTraversal>, CommandPlanError> {
    if !group_exists_in_workspace(workspace, group) {
        return Err(CommandPlanError::UnknownGroup { group });
    }
    let window = group_window_in_workspace(workspace, group)
        .ok_or(CommandPlanError::UnknownGroup { group })?;
    let node = find_group_node(workspace.main(), group).or_else(|| {
        workspace
            .floats()
            .iter()
            .find_map(|floating| find_group_node(&floating.root, group))
    });
    let Some(node) = node else {
        return Err(CommandPlanError::UnknownGroup { group });
    };
    let mut excluded = BTreeSet::new();
    terminal_tab_group_ids(node, &mut excluded);
    let Some(source_rect) = bounds_for_groups(solution, window, &excluded) else {
        return Err(CommandPlanError::InvalidDropTarget {
            reason: "moving group has no solved geometry",
        });
    };
    let facts = tab_rect_facts(solution);
    let mut skipped = Vec::new();
    for target in directional_target_order(&facts, source_rect, &excluded, direction) {
        match plan_group_move_to_drop(workspace, group, target, new_split_group) {
            Ok(plan) if command_plan_is_transaction_legal(workspace, panels, &plan) => {
                return Ok(Some(LegalDropTraversal {
                    target,
                    plan,
                    skipped,
                }));
            }
            _ => skipped.push(target),
        }
    }
    Ok(None)
}

/// Traverse directional keyboard panel-drop candidates under host docking
/// restrictions. Candidate geometry/order and command construction are exactly
/// the WS21 pointer-equivalent traversal; restricted candidates are recorded
/// with precise refusal reasons and traversal continues to the next candidate.
pub fn plan_next_restricted_keyboard_panel_move(
    workspace: &Workspace,
    panels: &PanelCatalog,
    solution: &LayoutSolution,
    request: RestrictedPanelDockingRequest,
    restrictions: &DockingRestrictions,
) -> Result<RestrictedDockingTraversal, RestrictedDockingError> {
    let panel = request.panel;
    let direction = request.direction;
    if restrictions.pinned_moving_panels.contains(&panel) {
        return Err(RestrictedDockingError::MovingPanelPinned { panel });
    }
    if !restrictions.allowed_edges.contains(&direction) {
        return Err(RestrictedDockingError::DirectionNotAllowed { direction });
    }
    let source_group = group_containing_panel_in_workspace(workspace, panel)
        .ok_or(CommandPlanError::UnknownPanel { panel })?;
    let window = group_window_in_workspace(workspace, source_group)
        .ok_or(CommandPlanError::UnknownPanel { panel })?;
    let facts = tab_rect_facts(solution);
    let Some(source) = facts
        .iter()
        .copied()
        .find(|entry| entry.window == window && entry.group == source_group)
    else {
        return Err(CommandPlanError::InvalidDropTarget {
            reason: "moving panel has no solved geometry",
        }
        .into());
    };
    let excluded = BTreeSet::from([source_group]);
    let mut refusals = Vec::new();
    let mut skipped = Vec::new();
    for target in directional_target_order(&facts, source.rect, &excluded, direction) {
        let reasons = docking_target_refusal_reasons(workspace, target, restrictions);
        if !reasons.is_empty() {
            refusals.push(DockingTargetRefusal { target, reasons });
            skipped.push(target);
            continue;
        }
        match plan_panel_move_to_drop(workspace, panel, target, request.ids, request.activate) {
            Ok(plan) if command_plan_is_transaction_legal(workspace, panels, &plan) => {
                return Ok(RestrictedDockingTraversal {
                    legal: Some(LegalDropTraversal {
                        target,
                        plan,
                        skipped,
                    }),
                    refusals,
                });
            }
            _ => {
                refusals.push(DockingTargetRefusal {
                    target,
                    reasons: vec![DockingRefusalReason::TransactionIllegal],
                });
                skipped.push(target);
            }
        }
    }
    Ok(RestrictedDockingTraversal {
        legal: None,
        refusals,
    })
}

/// Traverse directional keyboard whole-group drop candidates under host
/// docking restrictions, preserving the exact WS21 pointer-plan semantics.
pub fn plan_next_restricted_keyboard_group_move(
    workspace: &Workspace,
    panels: &PanelCatalog,
    solution: &LayoutSolution,
    group: GroupId,
    direction: DropEdge,
    new_split_group: GroupId,
    restrictions: &DockingRestrictions,
) -> Result<RestrictedDockingTraversal, RestrictedDockingError> {
    if restrictions.pinned_moving_groups.contains(&group) {
        return Err(RestrictedDockingError::MovingGroupPinned { group });
    }
    if !restrictions.allowed_edges.contains(&direction) {
        return Err(RestrictedDockingError::DirectionNotAllowed { direction });
    }
    if !group_exists_in_workspace(workspace, group) {
        return Err(CommandPlanError::UnknownGroup { group }.into());
    }
    let window = group_window_in_workspace(workspace, group)
        .ok_or(CommandPlanError::UnknownGroup { group })?;
    let node = find_group_node(workspace.main(), group).or_else(|| {
        workspace
            .floats()
            .iter()
            .find_map(|floating| find_group_node(&floating.root, group))
    });
    let Some(node) = node else {
        return Err(CommandPlanError::UnknownGroup { group }.into());
    };
    let mut excluded = BTreeSet::new();
    terminal_tab_group_ids(node, &mut excluded);
    let Some(source_rect) = bounds_for_groups(solution, window, &excluded) else {
        return Err(CommandPlanError::InvalidDropTarget {
            reason: "moving group has no solved geometry",
        }
        .into());
    };
    let facts = tab_rect_facts(solution);
    let mut refusals = Vec::new();
    let mut skipped = Vec::new();
    for target in directional_target_order(&facts, source_rect, &excluded, direction) {
        let reasons = docking_target_refusal_reasons(workspace, target, restrictions);
        if !reasons.is_empty() {
            refusals.push(DockingTargetRefusal { target, reasons });
            skipped.push(target);
            continue;
        }
        match plan_group_move_to_drop(workspace, group, target, new_split_group) {
            Ok(plan) if command_plan_is_transaction_legal(workspace, panels, &plan) => {
                return Ok(RestrictedDockingTraversal {
                    legal: Some(LegalDropTraversal {
                        target,
                        plan,
                        skipped,
                    }),
                    refusals,
                });
            }
            _ => {
                refusals.push(DockingTargetRefusal {
                    target,
                    reasons: vec![DockingRefusalReason::TransactionIllegal],
                });
                skipped.push(target);
            }
        }
    }
    Ok(RestrictedDockingTraversal {
        legal: None,
        refusals,
    })
}

/// Direction for keyboard tab cycling or tab reordering.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum TabKeyboardDirection {
    Previous,
    Next,
}

/// Direction for a keyboard splitter step. `Decrease` shrinks the first child
/// share and `Increase` grows it, independent of split orientation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum SplitStepDirection {
    Decrease,
    Increase,
}

fn tab_group_for_panel(
    workspace: &Workspace,
    panel: PanelId,
) -> Result<(GroupId, Vec<PanelId>, PanelId), CommandPlanError> {
    fn find_tabs(node: &LayoutNode, panel: PanelId) -> Option<(GroupId, Vec<PanelId>, PanelId)> {
        match node {
            LayoutNode::Tabs(group) if group.members.contains(&panel) => {
                Some((group.id, group.members.clone(), group.active))
            }
            LayoutNode::Tabs(_) => None,
            LayoutNode::Split(group) => {
                find_tabs(&group.first, panel).or_else(|| find_tabs(&group.second, panel))
            }
        }
    }
    find_tabs(workspace.main(), panel)
        .or_else(|| {
            workspace
                .floats()
                .iter()
                .find_map(|floating| find_tabs(&floating.root, panel))
        })
        .ok_or(CommandPlanError::UnknownPanel { panel })
}

/// Plan keyboard tab cycling with wrapping. The result is the same
/// `ActivateTab` command used by mouse selection, Enter/menu activation and
/// focus restoration; there is no separate mutation path.
pub fn plan_keyboard_tab_cycle(
    workspace: &Workspace,
    group_id: GroupId,
    direction: TabKeyboardDirection,
) -> Result<WorkspaceCommandPlan, CommandPlanError> {
    let node = find_group_node(workspace.main(), group_id).or_else(|| {
        workspace
            .floats()
            .iter()
            .find_map(|floating| find_group_node(&floating.root, group_id))
    });
    let Some(LayoutNode::Tabs(group)) = node else {
        return Err(CommandPlanError::TargetNotTabGroup { group: group_id });
    };
    let Some(active_index) = group
        .members
        .iter()
        .position(|panel| *panel == group.active)
    else {
        return Err(CommandPlanError::InvalidCommand {
            reason: "active tab is not a member",
        });
    };
    let len = group.members.len();
    let index = match direction {
        TabKeyboardDirection::Previous => active_index.checked_sub(1).unwrap_or(len - 1),
        TabKeyboardDirection::Next => (active_index + 1) % len,
    };
    let Some(panel) = group.members.get(index).copied() else {
        return Err(CommandPlanError::InvalidCommand {
            reason: "tab cycle index is out of range",
        });
    };
    Ok(WorkspaceCommandPlan::single(
        WorkspaceCommand::ActivateTab { panel },
    ))
}

/// Plan keyboard reorder of a tab one position earlier or later. Boundary
/// moves are explicit errors rather than silent no-ops; interior moves use the
/// same post-removal `MovePanel` command shape as a pointer tab drag.
pub fn plan_keyboard_tab_reorder(
    workspace: &Workspace,
    panel: PanelId,
    direction: TabKeyboardDirection,
    activate: bool,
) -> Result<WorkspaceCommandPlan, CommandPlanError> {
    let (group, members, _) = tab_group_for_panel(workspace, panel)?;
    let Some(index) = members.iter().position(|member| *member == panel) else {
        return Err(CommandPlanError::UnknownPanel { panel });
    };
    let target_index = match direction {
        TabKeyboardDirection::Previous => {
            if index == 0 {
                return Err(CommandPlanError::InvalidCommand {
                    reason: "first tab cannot move earlier",
                });
            }
            index - 1
        }
        TabKeyboardDirection::Next => {
            if index + 1 >= members.len() {
                return Err(CommandPlanError::InvalidCommand {
                    reason: "last tab cannot move later",
                });
            }
            index + 1
        }
    };
    Ok(WorkspaceCommandPlan::single(WorkspaceCommand::MovePanel {
        panel,
        target: PanelMoveTarget::Tabs {
            group,
            index: target_index,
            activate,
        },
    }))
}

fn split_ratio_in_workspace(
    workspace: &Workspace,
    group_id: GroupId,
) -> Result<u16, CommandPlanError> {
    let node = find_group_node(workspace.main(), group_id).or_else(|| {
        workspace
            .floats()
            .iter()
            .find_map(|floating| find_group_node(&floating.root, group_id))
    });
    match node {
        Some(LayoutNode::Split(group)) => Ok(group.ratio_bp),
        Some(LayoutNode::Tabs(_)) => Err(CommandPlanError::TargetNotSplitGroup { group: group_id }),
        None => Err(CommandPlanError::TargetGroupNotFound { group: group_id }),
    }
}

fn solved_split_geometry(
    solution: &LayoutSolution,
    window: WindowId,
    group: GroupId,
) -> Result<SplitGroupGeometry, CommandPlanError> {
    solution
        .split_group_geometry(window, group)
        .ok_or(CommandPlanError::TargetGroupNotFound { group })
}

/// Plan a pointer splitter drag from solved geometry. The pointer is the
/// logical coordinate along the split axis; out-of-range movement is clamped
/// to the legal subtree-minima interval before becoming the same
/// `SetSplitRatio` command used by keyboard and menu controls.
pub fn plan_pointer_split_drag(
    solution: &LayoutSolution,
    window: WindowId,
    group: GroupId,
    pointer: f64,
) -> Result<WorkspaceCommandPlan, CommandPlanError> {
    let geometry = solved_split_geometry(solution, window, group)?;
    Ok(WorkspaceCommandPlan::single(
        WorkspaceCommand::SetSplitRatio {
            group,
            ratio_bp: geometry.clamped_pointer_ratio(pointer),
        },
    ))
}

/// Plan a keyboard/menu splitter step from solved geometry. Unlike
/// [`plan_keyboard_split_step`], this variant knows the current legal interval
/// and therefore cannot step beyond child subtree minima. A pinned split
/// produces its current ratio, an explicit no-op the host may skip before
/// opening a transaction.
pub fn plan_solved_keyboard_split_step(
    solution: &LayoutSolution,
    window: WindowId,
    group: GroupId,
    direction: SplitStepDirection,
    step_bp: u16,
) -> Result<WorkspaceCommandPlan, CommandPlanError> {
    if step_bp == 0 {
        return Err(CommandPlanError::InvalidCommand {
            reason: "splitter step must be nonzero",
        });
    }
    let geometry = solved_split_geometry(solution, window, group)?;
    Ok(WorkspaceCommandPlan::single(
        WorkspaceCommand::SetSplitRatio {
            group,
            ratio_bp: geometry.stepped_ratio_bp(direction, step_bp),
        },
    ))
}

/// Plan a bounded keyboard splitter step. Pointer drags and keyboard/menu
/// steps both execute `SetSplitRatio`; only the host-chosen delta differs.
pub fn plan_keyboard_split_step(
    workspace: &Workspace,
    group: GroupId,
    direction: SplitStepDirection,
    step_bp: u16,
) -> Result<WorkspaceCommandPlan, CommandPlanError> {
    if step_bp == 0 {
        return Err(CommandPlanError::InvalidCommand {
            reason: "splitter step must be nonzero",
        });
    }
    let current = split_ratio_in_workspace(workspace, group)?;
    let next = match direction {
        SplitStepDirection::Decrease => current.saturating_sub(step_bp).max(1),
        SplitStepDirection::Increase => current.saturating_add(step_bp).min(9_999),
    };
    Ok(WorkspaceCommandPlan::single(
        WorkspaceCommand::SetSplitRatio {
            group,
            ratio_bp: next,
        },
    ))
}
