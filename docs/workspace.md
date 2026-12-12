# A song and its editors in one window

Change a note in [Afterglow](../examples/afterglow/README.md), hear it
against the drums, then turn a drum recording into playable slices. You
can do both with the mouse. Keep the example folder and its WAVs together.

## Change one note

1. Press **Ctrl+O** and open `examples/afterglow/Afterglow-Live.rizz.json`.
   Use **Ctrl+Shift+S** to save your own `.rizz` copy in the same folder.
2. Press **Space**. Listen to the high melody over the four-bar loop, then
   press **Space** again to stop.
3. Click once in the **middle** of the fourth track's **MIDI · Glass keys**
   clip. The piano roll opens below the tracks. Each rectangle is a note:
   higher means higher pitch, wider means longer.

![MIDI · Glass keys selected on track four, with its notes in the piano roll and Update MIDI clip above the grid](screenshots/workspace-midi.png)

*The roll holds all 19 notes. The waveform above it is the same part on the timeline.*

4. Drag the middle of the opening E5 down two rows to D5. Choose **Preview** to hear the
   melody alone. Try the roll's **Undo** and preview again to compare.
   Preview plays a snapshot, so restart it after each edit.

![The first note is highlighted green on D5 and its velocity is below it](screenshots/learn-note.png)

*Follow the selected note left to check its pitch. Its start time stays the same.*

5. With your preferred edit in the roll, choose **Stop preview**, then
   **Update MIDI clip**. Use **Return to start** in the top bar and play
   the song. The new pitch now plays with the band. Press **Ctrl+S**.

**Prefer to keep both versions?** Instead of updating, return to the start
and choose **Add MIDI clip**. This puts a second editable part on a new
track at the playhead. Mute one track at a time to compare.

## Play the break in pieces

1. Stop the song. Click the second **Carbon break** clip on the first
   track. Sampler opens the range of the recording used by that clip.

![The second Carbon break clip selected at tick 7680 with its waveform and Cuts controls in Sampler](screenshots/workspace-sampler.png)

*Both clips use the same two-bar recording. Moving a cut in Sampler leaves both clips intact.*

2. Under **Cuts**, set **Divisions** to **8** and choose **Even cuts**.
   Play pads **01** through **08**. Each plays one beat at 120 BPM.
3. Pick **Region** and choose **Preview** to hear just the selected slice.
   To make a new bar, follow the [four-hit grid exercise](studio.md#chop-the-drums).
   **Print audio** puts the result on a new WAV track at the playhead.

**Expected a drum grid?** A recording opens Sampler, even if it sounds like
drums. Click a **Kit** bar in [Radio Walk](link.md) to open **Drums** with
that bar's saved pattern. The pattern comes from the clip, not the track
name. A beat that uses slices needs the original sample loaded again to
preview or print it.

## Keep the right tools in reach

* Choose **Expand** for more room, **Compact** to see more tracks or drag
  the drawer's top edge. Choose **Float** to bring back the mixer. Drag
  Studio by its title bar, then choose **Dock** to return below the tracks.
* Open **Mix Map** and choose **Float** to adjust routing alongside the
  timeline. **Expand** returns to the large graph. **Back** closes the map.
* Click a track header to select a track without opening an editor. Drag
  to move a clip, **Shift+click** to toggle membership of a selection, or
  **Ctrl+click** to split. These gestures don't switch editors.
* Check the header for **Studio keys** or **Arrangement keys**. If Space
  toggles a drum step, use the top play button to hear the song. Close
  Studio with **×** to leave the editor while keeping the draft.

![Sampler floating above the mixer with the Dock button in its top right corner](screenshots/learn-float.png)

*Move the window by its header to reach channel controls behind it.*

## What the project remembers

Each editor keeps one working version, called a **draft**. Try this after
making the eight cuts above: click the **Soft sub** clip to inspect its
waveform. Before changing anything, choose **Return to draft**. Your eight
slices should be back. Browsing doesn't add an undo step.

**Return to draft** restores that editor's previous work and local undo
history only **before the first edit**. Editing the newly opened clip makes
it the new draft. Saving the project keeps the draft; to hear it in a song
export, update, add or print it to the timeline first.

To review a saved Ideas variation, select its track and choose **Ideas →
Load recipe…**. Check the proposed change before choosing **Apply**.
For a multi-step recipe like Radio Walk, use `rizzdaw-cli plan` and `apply`.

See also: [Studio tutorial](studio.md) · [Recipe guide](agent-guide.md) ·
[Design references](workspace-design.md).
