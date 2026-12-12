# Workspace decisions

The simplest path from hearing something to editing it is to click the
sound on the timeline. Keep playback and neighboring tracks visible. A
change of selection is cheap to undo mentally; an implicit document edit
or an irreversible draft replacement is not.

* [Microsoft: customize window layouts](https://learn.microsoft.com/en-us/visualstudio/ide/customizing-window-layouts-in-visual-studio)
  describes docked and floating tools and remembered layouts. A lower
  drawer gives the time axis room on a laptop. Float lets a musician keep
  the mixer and editor in view at the same time. Both presentations use
  the same editor instance. An in-app window stays within the workspace.
* [WAI's splitter pattern](https://www.w3.org/WAI/ARIA/apg/patterns/windowsplitter/)
  and [WCAG's dragging guidance](https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html)
  motivate explicit size controls alongside dragging. Narrow windows need
  a recovery path. These are design references, not a conformance claim.
* [WAI tabs](https://www.w3.org/WAI/ARIA/apg/patterns/tabs/) distinguish
  focus from selection. In this native application, showing the selected
  clip should not turn an arrangement Delete into an edit of a note. The
  clicked editor gets local actions; nested confirmations take priority.
* [egui Window](https://docs.rs/egui/0.38.0/egui/containers/struct.Window.html)
  supports constraining a movable surface. Hit-testing needs to respect
  layers as well as rectangles, especially for raw wheel and key events.

Route on an explicit click after selection, not every change in the model.
Drag, split, additive selection, undo and background imports also change
selection. Re-clicking the same clip after closing its pane should work.
Keep musical identity with each clip: duplicating a clip can share audio
without coupling future edits. Older audio files need no migration.
