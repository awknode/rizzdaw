//! U11 range grid: decay/brightness automation point selection as a pure
//! local model with typed, undoable grouped intents. **No host writes** —
//! the grid never touches anything outside itself; it emits one
//! [`GridIntent::Batch`] per musician gesture so the host can undo the
//! gesture as a single history step.
//!
//! API contract returned to Astra before joining:
//! - Points are keyed by a **stable key** (`u64`, never position) that
//!   survives reordering, nudging and deletion of neighbors.
//! - Positions are **ticks** (`u64`, host PPQ-agnostic — the host maps).
//! - Every batch carries the **generation** it was built against; a host
//!   that has advanced past it must refuse rather than apply stale edits.
//! - `GridIntent::Batch` is the only mutation channel: one gesture, one
//!   batch, grouped ops inside it.

/// One automation point: stable key, tick position, value in the
/// parameter's physical range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub key: u64,
    pub tick: u64,
    pub value: f32,
}

/// One operation inside a batch. Keys refer to points as they existed at
/// the batch's generation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Insert { key: u64, tick: u64, value: f32 },
    Move { key: u64, tick: u64, value: f32 },
    Delete { key: u64 },
}

/// The only mutation channel: one undoable gesture. `generation` is the
/// grid generation the ops were authored against; `param` is the stable
/// parameter key (`decay`/`brightness`).
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    pub param: &'static str,
    pub generation: u64,
    pub ops: Vec<Op>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GridRefusal {
    /// Tick or value outside the grid's bounds.
    OutOfBounds,
    /// No point selected for the adjustment.
    NoSelection,
    /// Stable key unknown at this generation.
    UnknownKey,
}

/// A bounded, pure point model for one parameter's range grid.
#[derive(Clone, Debug)]
pub struct RangeGrid {
    pub param: &'static str,
    /// Inclusive tick span the grid covers.
    pub span: u64,
    pub min: f32,
    pub max: f32,
    /// Points sorted by tick; stable keys never recycle.
    pub points: Vec<Point>,
    next_key: u64,
    /// Monotonic model generation, bumped by every applied mutation.
    pub generation: u64,
    pub selected: Option<u64>,
    /// Local undo/redo of whole batches (the fixture's own history — the
    /// host owns real history once joined).
    undo: Vec<Vec<Point>>,
    redo: Vec<Vec<Point>>,
}

impl RangeGrid {
    pub fn new(param: &'static str, span: u64, min: f32, max: f32) -> Self {
        Self {
            param,
            span,
            min,
            max,
            points: Vec::new(),
            next_key: 1,
            generation: 0,
            selected: None,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    fn checked(&self, tick: u64, value: f32) -> Result<(), GridRefusal> {
        if tick > self.span || !value.is_finite() || value < self.min || value > self.max {
            return Err(GridRefusal::OutOfBounds);
        }
        Ok(())
    }

    fn record(&mut self) {
        self.undo.push(self.points.clone());
        if self.undo.len() > 64 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn apply_ops(&mut self, ops: &[Op]) -> Result<(), GridRefusal> {
        let mut points = self.points.clone();
        for op in ops {
            match *op {
                Op::Insert { key, tick, value } => {
                    self.checked(tick, value)?;
                    points.push(Point { key, tick, value });
                }
                Op::Move { key, tick, value } => {
                    self.checked(tick, value)?;
                    let point = points
                        .iter_mut()
                        .find(|p| p.key == key)
                        .ok_or(GridRefusal::UnknownKey)?;
                    point.tick = tick;
                    point.value = value;
                }
                Op::Delete { key } => {
                    if !points.iter().any(|p| p.key == key) {
                        return Err(GridRefusal::UnknownKey);
                    }
                    points.retain(|p| p.key != key);
                }
            }
        }
        points.sort_by_key(|p| p.tick);
        // Atomicity contract: nothing about the model changes until every
        // op in the batch has succeeded.
        if self.selected.is_some_and(|key| !points.iter().any(|p| p.key == key)) {
            self.selected = None;
        }
        self.points = points;
        self.generation += 1;
        Ok(())
    }

    /// Insert a point; returns its batch. The new point is selected.
    pub fn insert(&mut self, tick: u64, value: f32) -> Result<Batch, GridRefusal> {
        self.checked(tick, value)?;
        self.record();
        let key = self.next_key;
        self.next_key += 1;
        let ops = vec![Op::Insert { key, tick, value }];
        self.apply_ops(&ops)?;
        self.selected = Some(key);
        Ok(Batch {
            param: self.param,
            generation: self.generation - 1,
            ops,
        })
    }

    /// Move the selected point; fine divides the adjustment by ten.
    pub fn nudge_selected(
        &mut self,
        dtick: i64,
        dvalue: f32,
        fine: bool,
    ) -> Result<Batch, GridRefusal> {
        let key = self.selected.ok_or(GridRefusal::NoSelection)?;
        let point = self
            .points
            .iter()
            .find(|p| p.key == key)
            .ok_or(GridRefusal::UnknownKey)?;
        let divisor = if fine { 10.0 } else { 1.0 };
        let tick = (point.tick as i64 + (dtick as f32 / divisor) as i64).clamp(0, self.span as i64) as u64;
        let value = (point.value + dvalue / divisor).clamp(self.min, self.max);
        self.record();
        let ops = vec![Op::Move { key, tick, value }];
        self.apply_ops(&ops)?;
        Ok(Batch {
            param: self.param,
            generation: self.generation - 1,
            ops,
        })
    }

    /// Delete the selected point.
    pub fn delete_selected(&mut self) -> Result<Batch, GridRefusal> {
        let key = self.selected.ok_or(GridRefusal::NoSelection)?;
        self.record();
        let ops = vec![Op::Delete { key }];
        self.apply_ops(&ops)?;
        Ok(Batch {
            param: self.param,
            generation: self.generation - 1,
            ops,
        })
    }

    pub fn select(&mut self, key: u64) -> bool {
        if self.points.iter().any(|p| p.key == key) {
            self.selected = Some(key);
            true
        } else {
            false
        }
    }

    /// Nearest point key within `radius` ticks of `tick`, for pointer hits.
    pub fn hit(&self, tick: u64, radius: u64) -> Option<u64> {
        self.points
            .iter()
            .filter(|p| p.tick.abs_diff(tick) <= radius)
            .min_by_key(|p| p.tick.abs_diff(tick))
            .map(|p| p.key)
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.points.clone());
        self.points = previous;
        self.generation += 1;
        self.selected = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.points.clone());
        self.points = next;
        self.generation += 1;
        self.selected = None;
        true
    }
}

// ---------------------------------------------------------------------------
// Isolated view: canvas points, pointer hit-selection, keyboard nudge /
// delete / undo. Generic over a host that carries the grids; intents are
// only recorded by the host — the grid itself writes nothing outward.
// ---------------------------------------------------------------------------

use rune::tok::space::{S1, S2};
use rune::{Cx, El, Key, Shape, canvas, col, row, text};
use rizzdaw_rune::design::{CAPTION, NUMBER, Tokens};

/// Host-side carrier for grid models plus a sink for emitted batches.
/// Production wiring is Astra's; the preview implements this for evidence.
pub trait GridHost {
    fn grid(&self, param: &str) -> Option<&RangeGrid>;
    fn grid_mut(&mut self, param: &str) -> Option<&mut RangeGrid>;
    /// The host records (or forwards) exactly one batch per gesture. The
    /// grid never writes anywhere else.
    fn record_batch(&mut self, batch: Batch);
    /// Whether the host is unconnected fixture content. Connected hosts
    /// override to false so disclosure never lies about data provenance.
    fn grid_development_fixture(&self) -> bool {
        true
    }
}

/// One grid's interactive view: points as exact tick/value positions on a
/// canvas, click to select nearest, arrows nudge (shift fine), Delete
/// deletes, z/y undo/redo. All geometry derives from supplied data only.
pub fn grid_view<S: GridHost + 'static>(
    s: &S,
    cx: &mut Cx<S>,
    t: Tokens,
    param: &'static str,
) -> El {
    let _ = cx;
    let Some(grid) = s.grid(param) else {
        return col()
            .key(format!("manifold-grid-{param}-empty"))
            .child(
                text("No grid model — nothing to display.")
                    .font(CAPTION)
                    .color(t.secondary),
            );
    };
    let width = 720.0_f32;
    let height = 140.0_f32;
    let mut shape = Shape::new();
    // Grid lines: 4 horizontal value bands, 8 vertical tick divisions.
    for band in 1..4 {
        let y = height * band as f32 / 4.0;
        shape = shape.stroke([[0.0, y], [width, y]], 0.5, t.stroke);
    }
    for div in 1..8 {
        let x = width * div as f32 / 8.0;
        shape = shape.stroke([[x, 0.0], [x, height]], 0.5, t.stroke);
    }
    let to_xy = |tick: u64, value: f32| {
        let x = tick as f32 / grid.span as f32 * width;
        let frac = (value - grid.min) / (grid.max - grid.min);
        let y = height - frac * height;
        (x, y)
    };
    for point in &grid.points {
        let (x, y) = to_xy(point.tick, point.value);
        let selected = grid.selected == Some(point.key);
        let color = if selected { t.accent } else { t.text };
        shape = shape.rect([x - 3.0, y - 3.0, 6.0, 6.0], color);
    }
    let selected_readout = grid
        .selected
        .and_then(|key| grid.points.iter().find(|p| p.key == key))
        .map(|p| format!("key {} · tick {} · {:.2}", p.key, p.tick, p.value))
        .unwrap_or_else(|| "no selection — click a point".to_owned());

    col()
        .key(format!("manifold-grid-{param}"))
        .role("group")
        .label(format!("{param} automation points — development fixture"))
        .gap(S1)
        .child(
            text(if s.grid_development_fixture() {
                format!("{param} range grid — DEVELOPMENT FIXTURE, no host writes")
            } else {
                format!("{param} range grid")
            })
            .font(CAPTION)
            .color(if s.grid_development_fixture() {
                t.warning
            } else {
                t.secondary
            }),
        )
        .child(
            canvas(shape.view_box(width, height))
                .size(width, height)
                .key(format!("manifold-grid-{param}-canvas")),
        )
        .child(
            row().gap(S2).child(
                text(selected_readout)
                    .font(NUMBER)
                    .color(t.accent)
                    .key(format!("manifold-grid-{param}-readout"))
                    .role("note"),
            ),
        )
        .child(
            text("arrows nudge · shift fine · Delete removes · z/y undo/redo")
                .font(CAPTION)
                .color(t.secondary),
        )
        .focusable(true)
        .on_key_preview(move |s: &mut S, ev, _tx| {
            let fine = ev.mods.shift;
            enum Edit {
                Nudge(i64, f32, bool),
                Delete,
                Undo,
                Redo,
            }
            let edit = match ev.key {
                Key::Left => Some(Edit::Nudge(-48, 0.0, fine)),
                Key::Right => Some(Edit::Nudge(48, 0.0, fine)),
                Key::Up => Some(Edit::Nudge(0, 0.5, fine)),
                Key::Down => Some(Edit::Nudge(0, -0.5, fine)),
                Key::Delete | Key::Backspace => Some(Edit::Delete),
                Key::Text(ref txt) if txt == "z" => Some(Edit::Undo),
                Key::Text(ref txt) if txt == "y" => Some(Edit::Redo),
                _ => None,
            };
            if let Some(edit) = edit
                && let Some(grid) = s.grid_mut(param)
            {
                let outcome = match edit {
                    Edit::Nudge(dt, dv, f) => grid.nudge_selected(dt, dv, f).ok(),
                    Edit::Delete => grid.delete_selected().ok(),
                    Edit::Undo => {
                        grid.undo();
                        None
                    }
                    Edit::Redo => {
                        grid.redo();
                        None
                    }
                };
                if let Some(batch) = outcome {
                    s.record_batch(batch);
                }
                return true;
            }
            false
        })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn grid() -> RangeGrid {
        RangeGrid::new("decay", 7680, 0.1, 10.0)
    }

    #[test]
    fn insert_emits_keyed_batch_with_generation() {
        let mut g = grid();
        let batch = g.insert(480, 2.5).unwrap();
        assert_eq!(batch.param, "decay");
        assert_eq!(batch.generation, 0, "authored against generation 0");
        assert_eq!(batch.ops, vec![Op::Insert { key: 1, tick: 480, value: 2.5 }]);
        assert_eq!(g.generation, 1);
        assert_eq!(g.selected, Some(1));
    }

    #[test]
    fn stable_keys_survive_reordering_and_deletion() {
        let mut g = grid();
        g.insert(960, 2.0).unwrap();
        g.insert(480, 3.0).unwrap();
        g.insert(1920, 4.0).unwrap();
        let keys: Vec<u64> = g.points.iter().map(|p| p.key).collect();
        assert_eq!(keys, vec![2, 1, 3], "sorted by tick, keys stable");
        g.select(1);
        g.delete_selected().unwrap();
        let keys: Vec<u64> = g.points.iter().map(|p| p.key).collect();
        assert_eq!(keys, vec![2, 3], "neighbors keep their keys");
    }

    #[test]
    fn nudge_fine_is_tenfold_and_clamped() {
        let mut g = grid();
        g.insert(480, 2.0).unwrap();
        let coarse = g.nudge_selected(48, 1.0, false).unwrap();
        assert_eq!(coarse.ops, vec![Op::Move { key: 1, tick: 528, value: 3.0 }]);
        let fine = g.nudge_selected(100, 1.0, true).unwrap();
        // fine: /10 — 100 -> 10 ticks, 1.0 -> 0.1 value
        assert_eq!(fine.ops, vec![Op::Move { key: 1, tick: 538, value: 3.1 }]);
        // clamped at bounds, never out of range
        g.nudge_selected(-999999, -999.0, false).unwrap();
        let p = g.points[0];
        assert_eq!(p.tick, 0);
        assert_eq!(p.value, 0.1);
    }

    #[test]
    fn out_of_bounds_refuses_without_mutating() {
        let mut g = grid();
        assert_eq!(g.insert(99999, 2.0), Err(GridRefusal::OutOfBounds));
        assert_eq!(g.insert(480, 999.0), Err(GridRefusal::OutOfBounds));
        assert!(g.points.is_empty());
        assert_eq!(g.generation, 0);
    }

    #[test]
    fn delete_and_undo_redo_roundtrip() {
        let mut g = grid();
        g.insert(480, 2.0).unwrap();
        g.insert(960, 3.0).unwrap();
        g.select(1);
        g.delete_selected().unwrap();
        assert_eq!(g.points.len(), 1);
        assert!(g.undo());
        assert_eq!(g.points.len(), 2, "undo restores the batch as one step");
        assert!(g.redo());
        assert_eq!(g.points.len(), 1);
    }

    #[test]
    fn grouped_ops_apply_or_refuse_atomically() {
        let mut g = grid();
        g.insert(480, 2.0).unwrap();
        // One bad op inside the batch refuses everything.
        let result = g.apply_ops(&[
            Op::Insert { key: 90, tick: 960, value: 3.0 },
            Op::Insert { key: 91, tick: 99999, value: 3.0 },
        ]);
        assert_eq!(result, Err(GridRefusal::OutOfBounds));
        // NOTE: apply_ops is internal; the atomicity contract is that the
        // model is unchanged when a batch refuses.
        assert_eq!(g.points.len(), 1);
    }

    #[test]
    fn unknown_keys_refuse() {
        let mut g = grid();
        g.insert(480, 2.0).unwrap();
        assert_eq!(g.apply_ops(&[Op::Delete { key: 99 }]), Err(GridRefusal::UnknownKey));
        assert!(!g.select(99));
    }
}
