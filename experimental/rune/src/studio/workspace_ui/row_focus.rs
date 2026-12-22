//! Shared row/focus primitives (UIW63) — the minimum reusable adapter
//! offered to AWK01 in #15. Host-agnostic, no widget coupling: operates
//! over row-identity slices, so any list-shaped panel (automation lanes,
//! AWK parameter rows, channel rack entries) can adopt the same contract
//! without duplicating logic.
//!
//! Contract:
//! - `RowFocus` carries cursor INDEX plus row IDENTITY — identity is the
//!   truth, index is derived.
//! - `focus_move` clamps within bounds and records direction of travel.
//! - `focus_retain` follows identity across filtering/reordering: the row
//!   the user was on keeps the cursor at its new index; if the row is
//!   gone the cursor honestly drops (None) rather than jumping to whatever
//!   row inherited the index — hidden-row acceptance means a row that
//!   filters OUT never silently receives the focus/activation intended
//!   for another.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowFocus {
    pub cursor: Option<usize>,
    pub row_id: Option<String>,
    /// +1 down / -1 up, cleared by retention and explicit clears.
    pub last_dir: Option<i32>,
}

/// Move within `ids` (the visible row identities in order). First move
/// engages at the edge the direction points from; movement clamps at
/// bounds — no wraparound surprises mid-editing.
pub fn focus_move(ids: &[String], focus: &mut RowFocus, dir: i32) {
    if ids.is_empty() {
        focus.cursor = None;
        focus.row_id = None;
        return;
    }
    let next = match focus.cursor {
        None => {
            if dir >= 0 { 0 } else { ids.len() - 1 }
        }
        Some(c) => (c as i32 + dir).clamp(0, ids.len() as i32 - 1) as usize,
    };
    focus.cursor = Some(next);
    focus.row_id = ids.get(next).cloned();
    focus.last_dir = Some(dir.signum());
}

/// Retain identity across a filter/reorder: if the focused row still
/// exists in `ids` the cursor follows it; otherwise the cursor drops
/// rather than inheriting a foreign row. Returns true when retained.
pub fn focus_retain(ids: &[String], focus: &mut RowFocus) -> bool {
    let retained = focus.row_id.as_ref().and_then(|id| ids.iter().position(|r| r == id));
    focus.cursor = retained;
    if retained.is_none() {
        focus.row_id = None;
    }
    focus.last_dir = None;
    retained.is_some()
}

/// Hidden-row acceptance: activation keyed by identity resolves against
/// the visible set — a row that has filtered out is NEVER activated by a
/// stale cursor/queued key. Returns the visible index only when the row
/// is genuinely present.
pub fn accept_row(ids: &[String], row_id: &str) -> Option<usize> {
    ids.iter().position(|r| r == row_id)
}
