# Sections and markers

Right-click the timeline ruler where a part begins, or choose **Sections +**
for the playhead position. The ruler follows snap; hold **Alt** while
right-clicking for an exact position.

- **Add section** starts a four-bar range. Set the start and end in
  bar · beat · tick, or drag a loop on the ruler first and choose **Use loop
  range**. A section ends just before its end position. Sections can touch
  but cannot overlap.
- **Add marker** pins a point, including inside a section. Give it a name
  and a color. Choose **Apply** to commit the edit.
- Click a colored section or marker to jump there. **Shift-click** a
  section to set the loop and jump to its beginning. **Sections +** also
  lists offscreen items with **Jump**, **Loop section** and **Edit** actions.
- Right-click an item to rename, recolor, move or delete it. Undo and redo
  work on each applied edit. Changing a section does not move clips or
  change a loop you already set.

The project stores these annotations at `project.extensions["org.rizzdaw.sections"]`.
Version 1 stores `cues` with `label`, zero-based track palette `color`,
`start_ticks` and an optional exclusive `end_ticks` (absent for markers).
Positions use 960 ticks per beat. Unsupported annotation data is preserved
without allowing edits to that extension.
