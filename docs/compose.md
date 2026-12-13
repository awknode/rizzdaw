# Compose · arrange and play

These workflows ship in the v0.7.0 Windows release. Projects saved with them
do not open in the older 0.1.0 download; keep a copy of anything shared with
someone still on 0.1.0.

## Shape an arrangement

![Afterglow at 1280×720 with the clip inspector, overview and mixer open](screenshots/compose-inspector.png)

- **Alt+↑ / ↓** selects tracks. **Alt+← / →** walks clips. Use **I** for
  the resizable inspector. Multiple clips move by the same amount. For audio,
  right-click a clip and choose **Stretch & pitch…** to change duration and
  pitch independently. The render creates new media, keeping the old source.
- Create a [section or marker](sections.md) on the ruler. Use the overview
  to get back to the chorus after zooming in. Organize related tracks with
  **+ Folder**. Collapsing a folder changes visibility, not signal routing.
- Right-click a clip and choose **Repeat linked**. Open a tagged beat, change
  a step and choose **Update drum clip**. Linked copies follow the edit.
  Use **Unlink clip** before making an independent fill. Normal duplication
  is independent. Use **Ctrl+J** to consolidate compatible selections on
  one track into one region. MIDI stays editable; plain audio becomes a WAV.
- Turn on [X-Fade](arrange-crossfades.md) to pair isolated overlapping audio
  clips while editing. Leave it off for normal layer playback. Shift-drag
  a clip edge to repeat. See [agent operations](agent-arrangement.md) for
  saved-project inspection and precise edits from the CLI.

## Record a melody

![Afterglow's Glass keys clip open in the piano roll with track tone, freeze and live controls](screenshots/compose-roll.png)

In the piano roll, choose Synth. Connect MIDI input or enable computer keys.
Stop playback, disable Loop and position the playhead. **Record MIDI** starts
the arrangement; **Stop & add MIDI** creates a new editable clip on its own
track. Takes support up to 16 bars and 4,096 notes. Sustain extends note
durations. Bend and modulation affect native monitoring only.

Use **Track tone…** to assign Silk, Prism or Hollow and add a draft to the
same track. [Freeze track](freeze.md) switches native synth clips to rendered
audio and keeps the mixer active. Unfreeze to revise the notes. For external
instruments, use the separate print workflow.

## Choose a sound

1. Open `examples/afterglow/Afterglow-Live.rizz.json`. Open a melody clip
   in the piano roll by clicking its notes in the arrangement.
2. Play the arrangement with Space. A draft preview uses the built-in voice;
   playback follows the instrument assigned to the track.
3. To try an installed instrument, scan its folder in Settings, then open
   **Live CLAP…** in the piano roll. Check the track name at the top.
   Hover over a plugin to see its local file and identifier. Choose **Load**
   only for an instrument you trust: its code runs inside the desktop app.
4. Play the track again. The instrument occupies the first position in the
   device chain. Use the Plugins controls to change its sound. Save the
   project to keep its state with the song.

When you reopen a project, select its MIDI track and choose **Live CLAP… →
Enable for this session** to restore the instrument. The project stores the
assignment, not permission to load code. A recipient needs a compatible local
plugin. To share a recording instead, use **Print CLAP…**; that tool still
renders the draft in a separate process.

## Write parameter changes

Set a continuous parameter in Plugins, position the playhead and open
**Live CLAP…**. The **Write** button shows the name and value that will be
stored. Write the starting value at tick zero, move forward a bar and write a
different value. Play across the change. The steps use project ticks, so they
stay on the same beats if the tempo changes. A second write at the same tick
replaces that parameter's value. Use **Remove** beside a step or Undo to
correct a change. There is a limit of 1,024 steps per track.

## Windows acceptance session

Use a disposable copy of the song. Check save/reopen, Undo and Redo after
each kind of edit. Listen to the exported WAV as well as live playback.

- Use a trusted stereo instrument with note input and state support. Test
  stopped keys, held keys across focus changes, play/stop, transport seeks,
  looping and project replacement. Verify silence after all keys are released.
- Reopen with the plugin absent and again after a fresh scan. Confirm a
  missing device keeps its state and a project cannot authorize a plugin.
- Put a continuous parameter change on a beat boundary. Compare playback and
  export across the boundary at two buffer sizes. Reopen and verify the steps
  and a foreign project extension both survived.
- Check the same controls at 100%, 125% and 150% display scale and navigate
  with a keyboard. Check a short window with both the drawer and a side panel.
