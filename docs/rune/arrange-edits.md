# Rune arrangement edits

`DocumentController` accepts stable IDs and integer ticks (960 per beat). Each
change goes through the controller's existing `edit` path. The audio engine
must accept the replacement plan before the document enters undo history.
Failed requests and unchanged values preserve redo. Bracket repeated drag
updates with `begin_gesture` / `end_gesture` for a single undo step.

| Method | Meaning |
| --- | --- |
| `move_clip(clip, delta)` | Move on the same track. Positive deltas move right. |
| `trim_clip(clip, edge, delta)` | Move `TrimEdge::Start` or `TrimEdge::End` by a signed delta. A left-edge trim also advances or rewinds the native-frame source offset. |
| `set_fade(clip, fade_in, fade_out, shape)` | Set both lengths and one `FadeShape`. The lengths must be nonnegative and fit together. |
| `split_clip(clip, at)` | Split strictly inside the clip at an **absolute** tick. The left part retains its ID; the result is the right part's ID. |
| `duplicate_clip(clip)` | Place a copy at the original end and return the new ID. |
| `delete_clip(clip)` | Remove one clip, leaving its media and the rest of the timeline in place. |
| `add_track(name)` | Append an empty audio track and return its ID. |
| `reorder_track(track, to_index)` | Move a track to its final zero-based index. |

## Recipes, links and locks

The current clip's `passthrough()` is the source of its MIDI, rack and opaque
fields. Core split and duplicate clone the entire recipe. A split uses source
offsets to play two windows of that recipe; it does not rewrite the notes.
Render note previews from the current clip, accounting for the source offset
and visible length. Rebuild indices after editing, undo or redo: the load-time
`extensions().clips` compatibility map has no entries for fresh IDs and can
still contain deleted IDs. Saving merges embedded fields for live IDs only.

Unfreeze a track before editing its clips or reordering it. Explicit boolean
`locked` or `org.rizzdaw.locked` flags on the target track or clip also block
edits. Rune rejects clips with fields found only in the compatibility map:
those fields cannot follow a copy through undo. Unlink a source before
splitting, duplicating or deleting it. Tracks with comp or crossfade markers
allow fade edits but block clip placement and membership changes, because a
neighbor may own the pair or depend on the existing overlap.
