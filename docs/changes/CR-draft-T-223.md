# T-223 — Atomic project-extension edits in DocumentController

## Status

Superseded by the scoped `DocumentController::commit_timeline` UI method,
2026-12-15. The unrestricted `edit_document` proposal below is not needed.
No frozen core API is changed.

## Reason

T5 (time editing across tracks) must move clips, track automation, loop range
and project sections/markers in **one** undo step. `rizz-ui`'s
`DocumentController` can stage track passthrough and clips in one gesture
(`edit_recipes` / `edit_batch`), but project-level `Passthrough`
(`org.rizzdaw.sections`) can only be changed through `ModelAction::Cue`.
That action explicitly rejects an open gesture, and it edits one cue at a
time. A multi-cue time edit therefore records several history entries, even
though every track/clip/automation edit is coalesced.

The session module has no way to install an immutable candidate
`Arc<Document>` with a label, validation and one `UndoStack::push`.

## Old behaviour

- `ModelAction::Cue(CueEdit)` applies one section/marker edit and pushes a
  history entry. It returns `"Finish the current edit first"` inside a
  gesture.
- `DocumentController::edit_track_data`, `edit_recipes` and
  `replace_track_audio` stage tracks/media only; none can update project
  passthrough or combine it with arbitrary clip commands in one entry.

## New behaviour

Add one public controller method (name negotiable):

```rust
pub fn edit_document(
    &mut self,
    label: &str,
    update: impl FnOnce(&Arc<Document>) -> Result<Arc<Document>, String>,
) -> Result<bool, String>
```

It stages a candidate from the current snapshot, rejects an open gesture
(or coalesces like `edit()` inside one), validates/publishes it with a single
`undo.push(label, next)` and `after_document_change()`. On error neither the
document nor history changes. `T-223` can then apply its already-validated
`TimeOp` plan (clips, loops, track extensions and sections) as one entry and
drop the per-cue fallback.

## Affected crates and tasks

`rizz-ui` model controller; session timeline editing (`T-223`). No core,
engine or persistence change, no dependency.

## Compatibility impact

Additive API only. No serde, project format or migration change. Unknown
project/track/clip passthrough is preserved by the caller's candidate.

## Checks to rerun

`cargo fmt --check`, `git diff --check`, and (once a build slot exists)
`cargo test -p rizz-ui`, `cargo test -p rizzdaw arrange::time_tests`.

## Integration decision

The host stages clip additions/deletions, loop changes, track lane data and
an optional complete cue sheet. The UI rejects a live gesture, unrelated
commands, unknown or duplicate track IDs, malformed or future cue sheets and
invalid final documents before publishing one undo snapshot. It reuses the
ordinary cue writer, including its explicit empty-sheet convention. No caller
can install an arbitrary document. The time edit tests exercise multi-cue
undo/redo and a late sheet error after a valid loop change. Runtime checks
are required before T5 acceptance.
