//! Host-neutral factory/custom preset browsing state.
//!
//! The browser owns canonical query, cursor wraparound and preview-selection
//! semantics. Hosts own text-field focus, key routing, drawing, hit testing
//! and whether a preview is auditioned. All operations are UI/control-thread
//! patch-draft operations; this is not an audio parameter stream.

use super::{Draft, Preset, validate};
use serde_json::json;

/// Keyboard action applied to the currently filtered preset list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetBrowseKey {
    /// Move to the next match. With no cursor this previews the first match.
    Next,
    /// Move to the previous match. With no cursor this previews the last match.
    Previous,
    /// Preview the current match, defaulting to the first match.
    Submit,
}

/// Maximum canonical preset token length accepted by the v1 patch format.
pub const CUSTOM_PRESET_NAME_MAX_CHARS: usize = 64;

/// Why a candidate custom preset name cannot be used for a new library entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetNameConflict {
    /// The name collides with the immutable factory library, ignoring ASCII case.
    Factory,
    /// The name collides with an entry in the host-supplied library, ignoring
    /// ASCII case. The index is in that supplied library.
    Library { index: usize },
}

/// Trim and validate a custom preset name against the durable patch token
/// constraints. The canonical name keeps interior whitespace but removes outer
/// whitespace, is non-empty, contains no line breaks and is at most 64 chars.
pub fn custom_preset_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Forge preset name is empty".into());
    }
    if name.chars().count() > CUSTOM_PRESET_NAME_MAX_CHARS {
        return Err(format!(
            "Forge preset name must be at most {CUSTOM_PRESET_NAME_MAX_CHARS} characters"
        ));
    }
    if name.contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
        return Err("Forge preset name cannot contain a line break".into());
    }
    Ok(name.to_owned())
}

/// Find a case-insensitive collision for an already validated candidate name.
/// Factory collisions win over host-library collisions because factory presets
/// are immutable and must never be shadowed.
pub fn custom_preset_name_conflict(name: &str, library: &[Preset]) -> Option<PresetNameConflict> {
    if rizz_dsp::forge::presets::ALL
        .iter()
        .any(|preset| preset.name.eq_ignore_ascii_case(name))
    {
        return Some(PresetNameConflict::Factory);
    }
    library
        .iter()
        .position(|preset| preset.name.eq_ignore_ascii_case(name))
        .map(|index| PresetNameConflict::Library { index })
}

/// Validate that a candidate can be added as a new entry in the supplied
/// library snapshot. Hosts own persistence and any explicit overwrite flow;
/// this canonical creation path never silently replaces an existing preset.
pub fn new_custom_preset_name(name: &str, library: &[Preset]) -> Result<String, String> {
    let name = custom_preset_name(name)?;
    match custom_preset_name_conflict(&name, library) {
        None => Ok(name),
        Some(PresetNameConflict::Factory) => {
            Err("Forge preset name conflicts with the factory library".into())
        }
        Some(PresetNameConflict::Library { .. }) => Err("Forge preset name already exists".into()),
    }
}

/// Capture the current canonical draft as a custom preset candidate. This is
/// pure UI/control-thread data construction: the host owns duplicate rechecks,
/// insertion, persistence, undo and whether the document draft is applied or
/// later rebound to the saved library entry. The patch stores the validated
/// preset token as metadata; playback still uses the actual override values.
pub fn custom_preset_from_draft(
    name: &str,
    draft: &Draft,
    mappings: &[super::Mapping],
    library: &[Preset],
) -> Result<Preset, String> {
    let name = new_custom_preset_name(name, library)?;
    let mut patch = draft.patch().clone();
    patch["preset"] = json!(name);
    validate(&patch)?;
    Ok(Preset {
        name,
        patch,
        mappings: mappings.to_vec(),
    })
}

/// Count and cursor state suitable for visual and accessible status text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresetBrowserStatus {
    pub match_count: usize,
    pub total_count: usize,
    /// One-based position within the filtered matches when a cursor exists.
    pub cursor_position: Option<usize>,
}

/// Canonical preset search/browser state shared by native hosts.
///
/// Typing a different query clears the keyboard cursor. Next/Previous wrap
/// through the filtered result list; with no cursor, Next starts at the first
/// match and Previous at the last. Submit uses the cursor or the first match.
/// Successful explicit selection clears the query so a reopened picker starts
/// from the full library. Failed selection preserves the query and cursor so
/// the musician does not lose their place.
#[derive(Clone, Debug, Default)]
pub struct PresetBrowser {
    query: String,
    cursor: Option<usize>,
}

impl PresetBrowser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// Replace the query text. Any actual text edit resets keyboard browsing
    /// to the canonical no-cursor state.
    pub fn set_query(&mut self, query: impl Into<String>) {
        let query = query.into();
        if query != self.query {
            self.query = query;
            self.cursor = None;
        }
    }

    pub fn clear(&mut self) {
        self.query.clear();
        self.cursor = None;
    }

    /// Cursor within the filtered match list, not the unfiltered preset list.
    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// Indices into `presets` matching the current query, in library order.
    pub fn matching_indices(&self, presets: &[Preset]) -> Vec<usize> {
        let query = self.query.trim();
        presets
            .iter()
            .enumerate()
            .filter_map(|(index, preset)| preset.matches_query(query).then_some(index))
            .collect()
    }

    pub fn status(&self, match_count: usize, total_count: usize) -> PresetBrowserStatus {
        PresetBrowserStatus {
            match_count,
            total_count,
            cursor_position: (match_count != 0)
                .then(|| self.cursor.map(|index| index.min(match_count - 1) + 1))
                .flatten(),
        }
    }

    /// Move the cursor through a filtered list with wraparound. Returns the
    /// cursor within the match list. Empty lists and zero deltas leave or
    /// absence of a cursor otherwise unchanged.
    pub fn move_cursor(&mut self, match_count: usize, delta: isize) -> Option<usize> {
        if match_count == 0 {
            return None;
        }
        if delta == 0 {
            return self.cursor.map(|index| index.min(match_count - 1));
        }
        let len = match_count as isize;
        let next = match self.cursor {
            None if delta > 0 => 0,
            None => len - 1,
            Some(index) => (index as isize + delta).rem_euclid(len),
        };
        let next = next as usize;
        self.cursor = Some(next);
        Some(next)
    }

    /// The match-list index Submit would use: the cursor when present, or the
    /// first match by default.
    pub fn submission_index(&self, match_count: usize) -> Option<usize> {
        (match_count != 0).then(|| self.cursor.unwrap_or(0).min(match_count - 1))
    }

    /// Move through the filtered list and preview the landing preset.
    /// Positive/negative deltas preserve the canonical first/last opening
    /// behavior and wraparound. Empty result sets and zero deltas are no-ops.
    pub fn preview_move<'a>(
        &mut self,
        draft: &mut Draft,
        presets: &'a [Preset],
        delta: isize,
    ) -> Result<Option<&'a Preset>, String> {
        if delta == 0 {
            return Ok(None);
        }
        let matches = self.matching_indices(presets);
        let Some(index) = self.move_cursor(matches.len(), delta) else {
            return Ok(None);
        };
        let preset = &presets[matches[index]];
        draft.select(preset)?;
        Ok(Some(preset))
    }

    /// Apply one keyboard browsing action as a local draft preview selection.
    /// Returns the selected preset. Empty result sets are a no-op.
    pub fn preview_key<'a>(
        &mut self,
        draft: &mut Draft,
        presets: &'a [Preset],
        key: PresetBrowseKey,
    ) -> Result<Option<&'a Preset>, String> {
        match key {
            PresetBrowseKey::Next => self.preview_move(draft, presets, 1),
            PresetBrowseKey::Previous => self.preview_move(draft, presets, -1),
            PresetBrowseKey::Submit => {
                let matches = self.matching_indices(presets);
                let Some(index) = self.submission_index(matches.len()) else {
                    return Ok(None);
                };
                let preset = &presets[matches[index]];
                draft.select(preset)?;
                self.cursor = Some(index);
                Ok(Some(preset))
            }
        }
    }

    /// Explicitly choose a preset known to the host, such as a row activated
    /// outside the filtered browser. A successful selection clears the query
    /// and cursor; failure preserves them for correction or cancellation.
    /// Rows inside the filtered browser should normally use `choose_match` so
    /// stale row indices cannot select a hidden preset.
    pub fn choose<'a>(
        &mut self,
        draft: &mut Draft,
        preset: &'a Preset,
    ) -> Result<&'a Preset, String> {
        draft.select(preset)?;
        self.clear();
        Ok(preset)
    }

    /// Explicitly choose a row in the currently filtered match list. The row
    /// index is validated before any draft mutation, so a stale click after
    /// the query or library changed cannot select the wrong preset.
    pub fn choose_match<'a>(
        &mut self,
        draft: &mut Draft,
        presets: &'a [Preset],
        match_index: usize,
    ) -> Result<&'a Preset, String> {
        let matches = self.matching_indices(presets);
        let preset_index = *matches
            .get(match_index)
            .ok_or("Stale Forge preset browser row")?;
        self.choose(draft, &presets[preset_index])
    }
}
