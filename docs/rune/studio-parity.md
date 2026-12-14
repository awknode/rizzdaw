# Testing the integrated Studio

Launch [Studio](README.md#try-it) on a disposable, writable copy of a song.
All workspaces share the same project, engine, playhead and history. The
[shipping desktop inventory](desktop-parity.md) is the original comparison
at `1ffd283`. This pass adds the following test routes. An available control
does not establish complete equivalence with its desktop counterpart.

## A session from start to finish

1. **Night Market → Arrange.** Use Space to play or pause. Click the ruler
   between bar labels; click a label for an exact bar. Home/End seek the
   boundaries with timeline focus. Use the arrows to select a clip, Enter to
   seek to it, and Alt+Home/End or Alt+Page Up/Down for the first/last clip or
   track. Drag a clip horizontally or to another lane. Hold Shift when
   starting the drag for tick precision. Undo should restore the whole move.
2. **Edit (Ctrl+4).** Cycle Step, use the arrows to nudge or change lanes,
   and Alt+arrows to select. Try Ctrl+C/X/V/D, Delete, S to split inside the
   clip, and both trim edges. Select the fade shape, add a fade, then undo.
   Loop a selection or 1/2/4/8 bars from the current bar. L toggles the loop.
   The −/+ beside Loop change tempo by one BPM. Shift+click adds clips to
   the selection, Ctrl+A selects all. Copy, cut, duplicate, delete and loop
   operate on the group. Paste places the clipboard on the selected lane.
   Paired, frozen, linked or opaque data can restrict what is editable.
3. **Mixer (Ctrl+2) → Devices (Ctrl+3).** Drag a fader, pan, mute or solo,
   adjust the pinned master, then add a filter to the selected channel.
   Change a parameter, bypass, reorder and undo. Inspect the master chain.
   The integrated chain supports the built-in processors. Try Freeze on a
   supported synth track and Thaw to restore the recipe.
4. **MIDI (Ctrl+5).** Select Lantern call on Lanterns. Add a note in an empty
   cell, change velocity, undo, redo and remove it. Add a new one-bar pattern
   at the track end. **Drums (Ctrl+6)** operates on embedded rack clips:
   select a clip, cue it, toggle a step or paint a velocity. Changes render a
   new WAV for the clip. Existing files stay on disk for history and recovery.
5. **Sampler (Alt+3).** Select an audio clip in Arrange. Change the order,
   pitch and envelope of slices, then print one pad or a bar. The print is
   inserted at the end of the track. The pad setup is transient.
6. **Mix Map (Ctrl+9).** Add an echo or room bus, route a send and change its
   amount. Try an invalid route and check that the last valid graph survives.
7. **Export (Ctrl+8).** Choose full song, stored loop or selected clip time
   span. All three render the **master mix**, including other audible tracks.
   Choose Float32, PCM24 or PCM16. Render, keep editing, and use Show last WAV
   after completion. The new file is a sibling of the active project. Finish
   the render before closing or switching projects. See [export](export.md).
8. **New (Ctrl+N)** creates one empty track. Import a PCM or float WAV
   (Ctrl+I, up to 64 MiB subject to aggregate admission) at the playhead.
   Drop a single supported audio file or project onto Studio. Check Undo,
   Redo, Save as and Open. Try opening another project with unsaved edits,
   cancel the prompt, then confirm the current project is still editable.

**Browser (Ctrl+7)** searches resident project media, shows a waveform preview
and places a source on the selected track at the playhead. The five example
buttons open the bundled projects directly. Use the launcher for disposable copies.

**Ctrl+K** searches actions and shows shortcuts. Esc closes command search,
cancels the discard prompt or returns to Arrange. Ctrl+1 returns to Arrange.

## File behavior

- **Save as** (Ctrl+Shift+S) adopts a fresh `.rizz` sibling; **Save copy**
  writes a fresh sibling without changing the active file or dirty state.
  The destination filesystem must support hard links. Existing project
  inputs are protected. Keep all WAVs with their projects.
- **Ctrl+S** uses Save as on opened projects and on Windows. On Unix a file
  explicitly created by New or Save as in this session can be saved again
  with an independent backup and file identity checks. Concurrent external
  writers are unsupported; rename cannot compare-and-swap file identity.
- [Recovery](recovery.md) writes verified sibling checkpoints while dirty.
  A Recover button offers a newer generation on subsequent opens. These
  files are independent of the desktop recovery system and are retained.
- The default driver is silent. `RIZZ_AUDIO=1` requests the default device.
  Check the footer for the actual driver. Load, import, some edits, freeze
  and normal save can block the UI. The unoptimized development build can
  feel slow. See [performance evidence](performance.md).

## Still outside parity

Primary gaps include external plugin sessions and native editors, recording,
comping, multi-clip dragging, full automation, advanced pattern and sampler
workflows, time stretching, missing-media repair, device configuration and
recovery, collaboration, and production project-management tools. The review
lab remains an offline fixture. A successful Linux render cannot verify the
Windows audio path, accessibility tools, native dialogs, GPU timing or
audible quality. Use [the native validation queue](windows-handoff.md).
