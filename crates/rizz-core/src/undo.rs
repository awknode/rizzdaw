//! Snapshot undo stack with gestures and dirty tracking (SPEC §3.4, R-DOC-02).
//!
//! The stack stores `Arc<Document>` snapshots. These are cheap because
//! [`crate::edit::apply`] shares untouched subtrees. Undo returns the
//! **exact** previous snapshot (pointer-equal), so the engine can match
//! unchanged devices and keep their DSP state.
//!
//! ```
//! use std::sync::Arc;
//! use rizz_core::{Document, ProjectMeta, ProjectId};
//! use rizz_core::edit::{apply, EditCommand};
//! use rizz_core::undo::UndoStack;
//!
//! let doc = Arc::new(Document::new(ProjectMeta::new(ProjectId::new(), "x", "t", "0")));
//! let mut undo = UndoStack::new(doc.clone());
//! let cmd = EditCommand::SetTempo { bpm: 90.0 };
//! let next = apply(undo.current(), &cmd).unwrap();
//! undo.push(cmd.label(), next);
//! assert!(undo.is_dirty());
//! assert!(Arc::ptr_eq(&undo.undo().unwrap(), &doc));
//! assert!(!undo.is_dirty());
//! ```
//!
//! # Gestures
//!
//! Between [`UndoStack::begin_gesture`] and [`UndoStack::end_gesture`],
//! [`UndoStack::push`] only updates the current document. `end_gesture`
//! then records **one** entry, labelled with the gesture label, that undoes
//! back to the state before the gesture. A gesture that changes nothing
//! records nothing.
//!
//! The 500 ms quiet debounce for plugin-editor state changes (R-DOC-02) is a
//! UI concern: the UI calls `begin_gesture` on the first change notification
//! and `end_gesture` once the 500 ms timer expires. This module has no clock.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::document::Document;

/// Default maximum number of undo entries (§3.4).
pub const UNDO_CAPACITY: usize = 256;

#[derive(Debug, Clone)]
struct Entry {
    label: String,
    doc: Arc<Document>,
}

#[derive(Debug, Clone)]
struct Gesture {
    label: String,
    before: Arc<Document>,
}

/// Undo/redo history of document snapshots (R-DOC-02).
#[derive(Debug, Clone)]
pub struct UndoStack {
    current: Arc<Document>,
    /// Entries hold the document *before* the labelled edit. Oldest first.
    undo: VecDeque<Entry>,
    /// Entries hold the document *after* the labelled edit. Next redo is last.
    redo: Vec<Entry>,
    saved: Option<Arc<Document>>,
    gesture: Option<Gesture>,
    capacity: usize,
}

impl UndoStack {
    /// New history whose current document is `doc`, treated as saved (clean).
    /// Call [`Self::mark_unsaved`] for a document that was never saved.
    #[must_use]
    pub fn new(doc: Arc<Document>) -> Self {
        Self::with_capacity(doc, UNDO_CAPACITY)
    }

    /// Like [`Self::new`] with a custom capacity (minimum 1).
    #[must_use]
    pub fn with_capacity(doc: Arc<Document>, capacity: usize) -> Self {
        Self {
            saved: Some(Arc::clone(&doc)),
            current: doc,
            undo: VecDeque::new(),
            redo: Vec::new(),
            gesture: None,
            capacity: capacity.max(1),
        }
    }

    /// The current document.
    #[must_use]
    pub fn current(&self) -> &Arc<Document> {
        &self.current
    }

    /// Records `doc` as the result of an edit labelled `label` ("Move Clip").
    ///
    /// Clears the redo stack. Drops the oldest entry beyond capacity. Inside a
    /// gesture, only replaces the current document (see module docs). Pushing
    /// the current snapshot itself (pointer-equal) is a no-op.
    pub fn push(&mut self, label: impl Into<String>, doc: Arc<Document>) {
        if Arc::ptr_eq(&doc, &self.current) {
            return;
        }
        if self.gesture.is_some() {
            self.current = doc;
            return;
        }
        let before = std::mem::replace(&mut self.current, doc);
        self.record(label.into(), before);
    }

    fn record(&mut self, label: String, before: Arc<Document>) {
        self.redo.clear();
        self.undo.push_back(Entry { label, doc: before });
        while self.undo.len() > self.capacity {
            self.undo.pop_front();
        }
    }

    /// Steps back one entry and returns the restored document
    /// (pointer-equal to the snapshot before that edit), or `None`.
    /// An open gesture is ended first.
    pub fn undo(&mut self) -> Option<Arc<Document>> {
        self.end_gesture();
        let e = self.undo.pop_back()?;
        let after = std::mem::replace(&mut self.current, e.doc);
        self.redo.push(Entry {
            label: e.label,
            doc: after,
        });
        Some(Arc::clone(&self.current))
    }

    /// Re-applies the most recently undone entry, or returns `None`.
    /// An open gesture is ended first (which clears redo if it changed anything).
    pub fn redo(&mut self) -> Option<Arc<Document>> {
        self.end_gesture();
        let e = self.redo.pop()?;
        let before = std::mem::replace(&mut self.current, e.doc);
        self.undo.push_back(Entry {
            label: e.label,
            doc: before,
        });
        Some(Arc::clone(&self.current))
    }

    /// Whether [`Self::undo`] would do something.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || self.gesture_changed()
    }

    /// Whether [`Self::redo`] would do something.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty() && !self.gesture_changed()
    }

    /// Label of the next undo ("Move Clip"), for the Edit menu.
    #[must_use]
    pub fn undo_label(&self) -> Option<&str> {
        match &self.gesture {
            Some(g) if !Arc::ptr_eq(&g.before, &self.current) => Some(&g.label),
            _ => self.undo.back().map(|e| e.label.as_str()),
        }
    }

    /// Label of the next redo.
    #[must_use]
    pub fn redo_label(&self) -> Option<&str> {
        if self.gesture_changed() {
            return None;
        }
        self.redo.last().map(|e| e.label.as_str())
    }

    /// Number of undo entries (excluding an open gesture).
    #[must_use]
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Number of redo entries.
    #[must_use]
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    /// Starts a continuous gesture (drag, knob turn). Pushes until
    /// [`Self::end_gesture`] coalesce into one entry labelled `label`.
    /// If a gesture is already open, it is ended first.
    pub fn begin_gesture(&mut self, label: impl Into<String>) {
        self.end_gesture();
        self.gesture = Some(Gesture {
            label: label.into(),
            before: Arc::clone(&self.current),
        });
    }

    /// Ends the open gesture, if any. Records one entry if the document changed.
    pub fn end_gesture(&mut self) {
        if let Some(g) = self.gesture.take()
            && !Arc::ptr_eq(&g.before, &self.current)
        {
            self.record(g.label, g.before);
        }
    }

    /// Whether a gesture is open.
    #[must_use]
    pub fn in_gesture(&self) -> bool {
        self.gesture.is_some()
    }

    fn gesture_changed(&self) -> bool {
        self.gesture
            .as_ref()
            .is_some_and(|g| !Arc::ptr_eq(&g.before, &self.current))
    }

    /// Marks the current document as saved.
    pub fn mark_saved(&mut self) {
        self.saved = Some(Arc::clone(&self.current));
    }

    /// Marks a specific snapshot as saved, for example the snapshot a
    /// background save serialized. The stack becomes clean only while the
    /// current document is that snapshot.
    pub fn mark_saved_snapshot(&mut self, doc: &Arc<Document>) {
        self.saved = Some(Arc::clone(doc));
    }

    /// Forgets the saved snapshot (e.g. a new, never-saved project): always dirty.
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }

    /// Whether the current document differs from the last-saved snapshot
    /// (pointer identity, §3.4).
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        !self
            .saved
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(s, &self.current))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::ProjectMeta;
    use crate::edit::{EditCommand, apply};
    use crate::ids::ProjectId;

    fn base() -> Arc<Document> {
        Arc::new(Document::new(ProjectMeta::new(
            ProjectId::new(),
            "t",
            "2026-01-01T00:00:00Z",
            "0.1.0",
        )))
    }

    fn tempo(stack: &mut UndoStack, bpm: f64) -> Arc<Document> {
        let cmd = EditCommand::SetTempo { bpm };
        let d = apply(stack.current(), &cmd).unwrap();
        stack.push(cmd.label(), Arc::clone(&d));
        d
    }

    /// R-DOC-02 example: 10 edits, undo x10, redo x5, new edit clears redo.
    #[test]
    fn r_doc_02_example_sequence() {
        let start = base();
        let mut s = UndoStack::new(Arc::clone(&start));
        let states: Vec<_> = (1..=10)
            .map(|i| tempo(&mut s, 100.0 + f64::from(i)))
            .collect();
        for _ in 0..10 {
            assert!(s.undo().is_some());
        }
        assert!(Arc::ptr_eq(s.current(), &start));
        assert!(s.undo().is_none());
        for _ in 0..5 {
            assert!(s.redo().is_some());
        }
        assert!(Arc::ptr_eq(s.current(), &states[4]));
        assert_eq!(**s.current(), *states[4]);
        assert!(s.can_redo());
        tempo(&mut s, 150.0);
        assert!(!s.can_redo());
        assert!(s.redo().is_none());
        assert_eq!(s.undo_len(), 6);
    }

    #[test]
    fn labels_follow_the_stack() {
        let mut s = UndoStack::new(base());
        assert_eq!(s.undo_label(), None);
        let next = apply(s.current(), &EditCommand::SetTempo { bpm: 99.0 }).unwrap();
        s.push("Move Clip", next);
        assert_eq!(s.undo_label(), Some("Move Clip"));
        s.undo();
        assert_eq!(s.undo_label(), None);
        assert_eq!(s.redo_label(), Some("Move Clip"));
        s.redo();
        assert_eq!(s.undo_label(), Some("Move Clip"));
    }

    #[test]
    fn capacity_drops_oldest() {
        let start = base();
        let mut s = UndoStack::new(Arc::clone(&start));
        for i in 0..300 {
            tempo(&mut s, 30.0 + f64::from(i));
        }
        assert_eq!(s.undo_len(), UNDO_CAPACITY);
        let mut n = 0;
        while s.undo().is_some() {
            n += 1;
        }
        assert_eq!(n, 256);
        assert!(!Arc::ptr_eq(s.current(), &start));
        // 300 edits, 256 kept: the oldest reachable state is after edit 44 (bpm 30 + 43).
        assert_eq!(s.current().tempo().get(), 30.0 + 43.0);
    }

    #[test]
    fn gesture_coalesces_into_one_entry() {
        let start = base();
        let mut s = UndoStack::new(Arc::clone(&start));
        s.begin_gesture("Change Tempo");
        assert!(s.in_gesture());
        for i in 0..60 {
            tempo(&mut s, 100.0 + f64::from(i));
        }
        assert_eq!(s.undo_label(), Some("Change Tempo"));
        assert!(s.can_undo());
        s.end_gesture();
        assert_eq!(s.undo_len(), 1);
        assert_eq!(s.current().tempo().get(), 159.0);
        assert!(Arc::ptr_eq(&s.undo().unwrap(), &start));
        assert_eq!(s.redo().unwrap().tempo().get(), 159.0);
    }

    #[test]
    fn empty_gesture_records_nothing_and_undo_closes_gesture() {
        let start = base();
        let mut s = UndoStack::new(Arc::clone(&start));
        s.begin_gesture("Drag");
        s.end_gesture();
        assert_eq!(s.undo_len(), 0);
        assert!(!s.can_undo());

        tempo(&mut s, 90.0);
        s.undo();
        assert!(s.can_redo());
        s.begin_gesture("Drag");
        tempo(&mut s, 91.0);
        assert!(!s.can_redo());
        // Undo during an open gesture ends it, then undoes the gesture entry.
        assert!(Arc::ptr_eq(&s.undo().unwrap(), &start));
        assert!(!s.in_gesture());
        assert_eq!(s.redo_label(), Some("Drag"));
    }

    #[test]
    fn dirty_tracking() {
        let start = base();
        let mut s = UndoStack::new(Arc::clone(&start));
        assert!(!s.is_dirty());
        let a = tempo(&mut s, 90.0);
        assert!(s.is_dirty());
        s.undo();
        assert!(!s.is_dirty(), "back at the saved snapshot");
        s.redo();
        assert!(s.is_dirty());
        s.mark_saved();
        assert!(!s.is_dirty());
        tempo(&mut s, 91.0);
        assert!(s.is_dirty());
        s.undo();
        assert!(!s.is_dirty());
        s.undo();
        assert!(s.is_dirty(), "the original is no longer the saved one");
        // An equal-but-distinct document is still dirty (pointer identity).
        let copy = Arc::new((*start).clone());
        s.push("Same", copy);
        assert!(s.is_dirty());
        // Background save of an older snapshot.
        s.mark_saved_snapshot(&a);
        assert!(s.is_dirty());
        s.mark_unsaved();
        assert!(s.is_dirty());
    }

    #[test]
    fn pushing_current_is_noop() {
        let mut s = UndoStack::new(base());
        let cur = Arc::clone(s.current());
        s.push("Nothing", cur);
        assert_eq!(s.undo_len(), 0);
    }
}
