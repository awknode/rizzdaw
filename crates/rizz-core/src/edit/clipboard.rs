//! Clipboard: copy, paste and duplicate (R-DOC-03).

use std::collections::HashSet;
use std::sync::Arc;

use super::{EditError, clip_index, ensure_fresh_ids, ensure_unused, insert_sorted};
use crate::document::{Clip, Document, MediaRef};
use crate::ids::{ClipId, TrackId};
use crate::time::Ticks;

/// Copied clips, independent of any document (R-DOC-03).
///
/// Clip starts are relative to the earliest copied clip (the earliest is at
/// 0). Clips are ordered by relative start. The media each clip references is
/// carried along so the clips can be pasted into another project.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClipboardContents {
    clips: Vec<Arc<Clip>>,
    media: Vec<Arc<MediaRef>>,
}

impl ClipboardContents {
    /// Copied clips with relative starts, ordered by start.
    #[must_use]
    pub fn clips(&self) -> &[Arc<Clip>] {
        &self.clips
    }
    /// Media referenced by the clips (deduplicated).
    #[must_use]
    pub fn media(&self) -> &[Arc<MediaRef>] {
        &self.media
    }
    /// Number of clips.
    #[must_use]
    pub fn len(&self) -> usize {
        self.clips.len()
    }
    /// Whether nothing was copied.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }
    /// Span from the earliest start to the latest end.
    #[must_use]
    pub fn span(&self) -> Ticks {
        self.clips
            .iter()
            .map(|c| c.end())
            .max()
            .unwrap_or(Ticks::ZERO)
    }
}

/// Copies clips to a [`ClipboardContents`] (R-DOC-03). For cut, follow with
/// [`super::EditCommand::DeleteClips`]. Duplicate ids in `clips` are ignored.
///
/// # Errors
/// [`EditError::EmptySelection`], [`EditError::ClipNotFound`],
/// [`EditError::MediaNotFound`].
pub fn copy(doc: &Document, clips: &[ClipId]) -> Result<ClipboardContents, EditError> {
    if clips.is_empty() {
        return Err(EditError::EmptySelection);
    }
    let mut seen = HashSet::new();
    let mut picked: Vec<Arc<Clip>> = Vec::new();
    for id in clips {
        if seen.insert(*id) {
            let (ti, ci) = clip_index(doc, *id)?;
            picked.push(Arc::clone(&doc.tracks[ti].clips[ci]));
        }
    }
    let base = picked.iter().map(|c| c.start).min().unwrap_or(Ticks::ZERO);
    let mut media: Vec<Arc<MediaRef>> = Vec::new();
    for c in &picked {
        if !media.iter().any(|m| m.id == c.media) {
            let m = doc
                .media
                .get(&c.media)
                .ok_or(EditError::MediaNotFound(c.media))?;
            media.push(Arc::clone(m));
        }
    }
    let mut rel: Vec<Arc<Clip>> = picked
        .into_iter()
        .map(|c| {
            let mut c = (*c).clone();
            c.start -= base;
            Arc::new(c)
        })
        .collect();
    rel.sort_by_key(|c| c.start); // stable: equal starts keep selection order
    Ok(ClipboardContents { clips: rel, media })
}

pub(super) fn paste(
    d: &mut Document,
    track: TrackId,
    at: Ticks,
    contents: &ClipboardContents,
    new_ids: &[ClipId],
) -> Result<(), EditError> {
    let ti = d
        .tracks
        .iter()
        .position(|t| t.id == track)
        .ok_or(EditError::TrackNotFound(track))?;
    if contents.is_empty() {
        return Err(EditError::EmptySelection);
    }
    if new_ids.len() != contents.len() {
        return Err(EditError::IdCountMismatch {
            expected: contents.len(),
            got: new_ids.len(),
        });
    }
    if at.get() < 0 {
        return Err(EditError::NegativeStart(at.get()));
    }
    ensure_fresh_ids(d, new_ids)?;
    // Validate media before mutating anything.
    let mut to_add: Vec<Arc<MediaRef>> = Vec::new();
    for c in &contents.clips {
        if d.media.contains_key(&c.media) || to_add.iter().any(|m| m.id == c.media) {
            continue;
        }
        let m = contents
            .media
            .iter()
            .find(|m| m.id == c.media)
            .ok_or(EditError::MediaNotFound(c.media))?;
        ensure_unused(d, m.id.as_uuid())?;
        to_add.push(Arc::clone(m));
    }
    let mut pasted = Vec::with_capacity(contents.len());
    for (c, id) in contents.clips.iter().zip(new_ids) {
        let start = at
            .get()
            .checked_add(c.start.get())
            .ok_or(EditError::NegativeStart(i64::MIN))?;
        let mut c = (**c).clone();
        c.id = *id;
        c.start = Ticks(start);
        pasted.push(Arc::new(c));
    }
    for m in to_add {
        d.media.insert(m.id, m);
    }
    let t = Arc::make_mut(&mut d.tracks[ti]);
    for c in pasted {
        insert_sorted(t, c);
    }
    Ok(())
}

pub(super) fn duplicate(
    d: &mut Document,
    clips: &[ClipId],
    new_ids: &[ClipId],
) -> Result<(), EditError> {
    if clips.is_empty() {
        return Err(EditError::EmptySelection);
    }
    if new_ids.len() != clips.len() {
        return Err(EditError::IdCountMismatch {
            expected: clips.len(),
            got: new_ids.len(),
        });
    }
    let mut seen = HashSet::new();
    let mut locs = Vec::with_capacity(clips.len());
    for id in clips {
        if !seen.insert(*id) {
            return Err(EditError::DuplicateId(id.as_uuid()));
        }
        locs.push(clip_index(d, *id)?);
    }
    ensure_fresh_ids(d, new_ids)?;
    let get = |&(ti, ci): &(usize, usize)| &d.tracks[ti].clips[ci];
    let min_start = locs.iter().map(|l| get(l).start).min().unwrap_or_default();
    let max_end = locs.iter().map(|l| get(l).end()).max().unwrap_or_default();
    let span = max_end - min_start;
    let copies: Vec<(usize, Arc<Clip>)> = locs
        .iter()
        .zip(new_ids)
        .map(|(l, id)| {
            let mut c = (**get(l)).clone();
            c.id = *id;
            c.start += span;
            (l.0, Arc::new(c))
        })
        .collect();
    for (ti, c) in copies {
        insert_sorted(Arc::make_mut(&mut d.tracks[ti]), c);
    }
    Ok(())
}
