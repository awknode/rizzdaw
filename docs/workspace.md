# A song and its editors in one window

These screenshots and controls are for the classic app (`rizzdaw.exe`).
For Rune Studio (`studio.exe`), see [First run](first-run.md).

Change a note in [Afterglow](../examples/afterglow/README.md), hear it
against the drums, then turn a drum recording into playable slices. You
can do both with the mouse. Keep the example folder and its WAVs together.

## Read a clip before you open it

Open [Night Market](../examples/night-market/README.md) and look at the first
three tracks. The **Musical** view shows what each clip plays:

![Zoomed timeline showing an ascending melody, four rows of drum hits, audio waveforms and stacked chord notes.](screenshots/clip-detail.png)

* **Lanterns** — the little horizontal bars are notes. Read left to right
  for time and bottom to top for pitch. A longer bar means a longer note.
* **Night bus** — each row is one drum pad. Follow the hits across the four
  groups of four steps. Click **Arcade** to see the full beat in Drums.
* **Glass canopy** — the waveform shows recorded audio. Click **Glass tide**
  to see the part of that recording used by the clip in Sampler.

![Night Market with the Arcade bar selected. The miniature grid in the second track corresponds to the four drum rows below.](screenshots/night-arcade.png)

*Arcade starts at bar 5. Check the kick on steps 1, 7, 9 and 12.*

Choose **Musical** in the Studio strip to switch to **Waveforms** for all
clips. Click again to switch back, or use **View → Clip previews**. The app
remembers the setting. Either way, a click opens the same editor. To reopen
one selected clip from the arrangement, press **Ctrl+E**, or use **Ctrl+K**
and search for **open clip**. Zoom with **Ctrl+wheel** over the part you
want to inspect. **Ctrl++** and **Ctrl+=** also zoom in. **Ctrl+0** fits
the song again.

![Waveforms selected on the right of the Studio strip. All tracks now show audio, with Glass tide open below.](screenshots/clip-waveforms.png)

The timeline shows the version in the song. Use **Update MIDI clip** to
put a revised melody there, or **Print audio** to add a revised beat on a
new track. A split or trimmed clip shows only its portion of the source;
the piano roll or Drums still opens the full pattern.

## Navigate the arrangement by keyboard

With the arrangement active, press **Alt+Right** to select the first clip,
then **Ctrl+E** to open it in Studio. Press **Esc** to leave the editor.
Selection scrolls into view without seeking or editing the song.

| Keys | Selection |
| --- | --- |
| Alt+Up / Down | Previous / next track, clearing clip selection |
| Alt+Page Up / Page Down | First / last track |
| Alt+Left / Right | Previous / next clip in timeline order on the track, continuing across tracks and skipping empty ones |
| Alt+Home / End | First / last clip on the selected track |

With only a track selected, start with **Alt+Right** for its first clip or
**Alt+Left** for its last. A group starts from its last selected clip.
**Plain arrows move clips**: left/right by a grid step or up/down by a track.
Use **Ctrl+K** and search for **navigate**, or open **Help → Keyboard Shortcuts**.

## Change one note

1. Press **Ctrl+O** and open `examples/afterglow/Afterglow-Live.rizz.json`.
   Use **Ctrl+Shift+S** to save your own `.rizz` copy in the same folder.
2. Press **Space**. Listen to the high melody over the four-bar loop, then
   press **Space** again to stop.
3. Click once in the **middle** of the fourth track's **MIDI · Glass keys**
   clip. The piano roll opens below the tracks. Each rectangle is a note:
   higher means higher pitch, wider means longer.

![MIDI · Glass keys selected on track four, with its notes in the piano roll and Update MIDI clip above the grid](screenshots/workspace-midi.png)

*The roll holds all 19 notes. Follow their outline in the fourth track above it.*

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
