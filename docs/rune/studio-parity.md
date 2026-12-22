# Testing the integrated Studio

Launch [Studio](README.md#try-it) on a disposable, writable copy of a song.
All workspaces share the same project, engine, playhead and history. The
[shipping desktop inventory](desktop-parity.md) tracks changes since the
`411d12e` baseline. Use **Tools ›** for the second bank of tabs, **‹ Studio**
to return, or search either bank with **Ctrl+K**. An available control
does not establish complete equivalence with its desktop counterpart.

## A session from start to finish

1. **Night Market → Arrange.** Space plays/stops; Shift+Space plays/pauses.
   Tab on the timeline toggles a mixer/device dock. Click the ruler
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
   operate on the group. Drag a selected member to move the group together.
   Paste places the clipboard on the selected lane.
   Paired, frozen, linked or opaque data can restrict what is editable.
3. **Mixer (Ctrl+2) → Devices (Ctrl+3).** Drag a fader, pan, mute or solo,
   adjust the pinned master, then add a filter to the selected channel.
   Change a parameter, bypass, reorder and undo. Inspect the master chain.
   The integrated chain supports the built-in processors. Try Freeze on a
   supported synth track and Thaw to restore the recipe.
4. **MIDI (Ctrl+5).** Select Lantern call on Lanterns. Add a note in an empty
   cell, drag to move, Shift-drag to resize, paint velocities, transpose,
   quantize to a triplet grid and undo. Add a new one-bar pattern
   at the track end. **Drums (Ctrl+6)** operates on embedded rack clips:
   select a clip, cue it, try swing and groove, edit a pad's pitch, pan,
   decay or cycle, then toggle a step or paint a velocity. Changes render a
   new WAV for the clip. Existing files stay on disk for history and recovery.
5. **Sampler (Alt+3).** Select an audio clip in Arrange. Change the order,
   slice boundaries, attack snapping, reverse, pitch and envelope. Adjust
   step velocities and repeats, then print one pad or a bar. The print is
   inserted at the end of the track. The pad setup is transient.
6. **Mix Map (Ctrl+9).** Add an echo or room bus, route a send and change its
   amount. Try an invalid route and check that the last valid graph survives.
7. **Export (Ctrl+8).** Choose full song, stored loop or selected clip time
   span. All three render the **master mix**, including other audible tracks.
   Choose Float32, PCM24 or PCM16. Built-in-only sessions render in the
   background; active external effects require a blocking owner-thread render.
   Use Show last WAV
   after completion. The new file is a sibling of the active project. Finish
   the render before closing or switching projects. See [export](export.md).
8. **New (Ctrl+N)** creates one empty track. Import a PCM or float WAV,
   native FLAC or MPEG-1 Layer III MP3 with supported metadata
   (Ctrl+I, up to 64 MiB subject to aggregate admission) at the playhead.
   Drop a single supported audio file or project onto Studio. Check Undo,
   Redo, Save as and Open. Try opening another project with unsaved edits,
   cancel the prompt, then confirm the current project is still editable.

**Browser (Ctrl+7)** searches resident project media, shows a waveform preview
and places a source on the selected track at the playhead. The five example
buttons open the bundled projects directly. Use the launcher for disposable copies.

**Ctrl+K** searches actions and shows shortcuts. Esc closes command search,
cancels the discard prompt or returns to Arrange. Ctrl+1 returns to Arrange.
Use **Ctrl+E** for the selected clip's source editor. Search for Import MIDI
or Export MIDI for Standard MIDI File interchange. Try **Ctrl+K → Help**,
**Style gallery** and **F12** diagnostics.

## Tools bank

1. **Tracks** → rename, recolor and reorder a lane. Lock it and verify that
   arrangement edits fail. Unlock and undo. **Ideas (Alt+6)** → choose Fade in,
   compare three lengths, apply one and undo. Import/export uses local recipes.
2. **Auto** → add a built-in effect in Devices first. Pick a continuous track
   or master parameter, create points and drag them. Compare Step, Linear and
   Curved. Arm Touch, Latch or Write on an eligible lane and drag the write
   value during playback. Stop or choose Read and undo the pass. A failed
   pass can be retried or discarded. Punches splitting curves are guarded.
3. **Stretch** → select an ordinary WAV clip. Try estimation, semitones,
   cents, duration, reverse and marker warping. Print writes a fresh WAV.
   **Bounce** makes a muted print or replaces the source and bypasses its
   printed built-in inserts. **Ctrl+J** consolidates selected same-lane clips dry.
4. **Setup** → refresh outputs, cycle output, rate and buffer, then apply with
   playback stopped. Inspect the actual negotiated rate. Change rates before
   editing or enabling effects. Settings are session-local. To recover after
   device loss, retry or choose silent; live external inserts require reopening.
5. **Record (Alt+4)** → use a hardware output, select a writable audio lane,
   refresh inputs, choose device and mono/stereo channels. Try count-in and
   click, then arm, record, stop and commit or cancel. Try fixed bars or
   punch the loop range, up to eight passes within the total bar and memory
   limits. Commit the stack, then undo once. The WAVs stay on disk.
   Takes above 64 MiB require separate handling; reveal the file before dismissing.
   **Comp** works on takes sharing start and length. Pick phrases or an active
   loop and revert before changing tempo. Isolated partial overlaps support
   manual equal-power crossfades. Search **Toggle automatic crossfades** to
   enable them on supported moves and trims. Check actual input timing on hardware.
6. **Plugins** → scan only trusted folders. Probing runs in a child process;
   Insert and Activate load native code into Studio. Try a supported stereo
   effect on a track or master, play, use the parameter −/+ buttons, allow
   capture to settle, bypass, remove and undo. Save, reopen, rescan and activate
   again. Offline inserts preserve state and block WAV export. Select a MIDI
   pattern track and load a trusted instrument. Use Open editor / Close editor
   on supported plugins. Check instrument playback, undo and offline export.
   Reopening requires a fresh scan and explicit activation.
7. **Relink** → on a disposable copy, hide a WAV and open the project. Locate
   the exact original content, reject a different WAV, then open the repaired
   sibling. **Ctrl+K → Collect project and media** creates a portable copy in
   a fresh directory without switching projects. Verify by reopening the copy.
8. **Ctrl+K → Agent Link** pairs a local client for 30 minutes using a new
   private file. Start with status only. Transport needs a separate explicit
   choice. Return to Arrange without active plugins to accept commands. Use
   Ctrl+Alt+D to disconnect. No proposal, edit or recording requests are accepted.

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
- Studio requests the default device. `RIZZ_AUDIO=0` requests the silent driver; tests use silent audio.
  Check the footer for the actual driver. Load, import, some edits, freeze
  and normal save can block the UI. The unoptimized development build can
  feel slow. See [performance evidence](performance.md).

## Still outside parity

Primary gaps include input monitoring and calibration, plugin automation
recording, full
pattern and sampler workflows, authenticated collaboration and some desktop
project-management tools. Print operations can block the UI. The review
lab remains an offline fixture. A successful Linux render cannot verify the
Windows audio path, accessibility tools, native dialogs, GPU timing or
audible quality. Use [the native validation queue](windows-handoff.md).
