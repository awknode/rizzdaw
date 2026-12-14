# Studio Flow: from a sound to a song

Try this in a copy of [Night Market](../examples/night-market/README.md).
The buttons above the timeline open tools. The drawer below holds your
current work. Click a clip to see what it plays, or open a tool directly
to work on its draft.

Already know the editors? [Remix Night Market](#remix-night-market) with
Rizz Rack, filter automation, Groove and a pitch shift.

![Right-clicking Lantern call offers Open in Piano Roll, loop, duplicate, split, clipboard and delete actions.](screenshots/flow-clip.png)

## Change a phrase

1. Click **Lantern call** on the first track at bar 5. Check the name and
   bar in the editor. Right-click a note to duplicate it, change its velocity
   or delete it. **Alt+click** erases a note immediately.
2. Move a note, click **Preview** and listen to the draft by itself. When
   Studio owns the keyboard, **Ctrl+Space** starts or stops the preview.
   Restart the preview to hear further changes.
3. Choose **Update MIDI clip** to hear that version in the song. To keep
   the original instead, choose **Add MIDI clip** for a second track.
   Click the main Play button to listen with the other instruments.
4. Right-click the clip in the timeline. Try duplicating the phrase, then
   press **Ctrl+Z** in the arrangement to undo it. **Esc** dismisses a menu.

![The selected C-sharp note has a menu for duplication, velocity and deletion.](screenshots/flow-note.png)

## Put a sound where you want it

Choose a folder under **Files**. Use `examples/afterglow` for this exercise.
Find `break.wav`. The destination determines what happens:

| Destination | Result |
|---|---|
| A track on the timeline | Places the file at the drop position. |
| Empty space below the tracks | Creates a track for the recording. |
| **Sampler** in the top strip | Opens the file for editing without adding a track. |
| The open Sampler editor | Loads the file there. Check the replacement prompt if you already have a draft. |

Prefer to click? Right-click the file name and choose a destination. Use the
Sampler's **Open sample…** button for a file outside the current folder.
To turn your edits into a recording on a new track, choose **Print audio**.

![A WAV dragged from Files highlights the Sampler drawer with a drop prompt.](screenshots/flow-drop.png)

## Switch tools without losing your place

| Shortcut | Action |
|---|---|
| **Alt+1** | MIDI Studio |
| **Alt+2** | Drums |
| **Alt+3** | Sampler |
| **Alt+4** | Open recording controls; recording starts separately |
| **Alt+5** | Mix Map |
| **Alt+6** | Ideas |
| **Ctrl+E** | Open the selected clip from the arrangement |
| **Ctrl+K** | Find a command |

The shortcuts work from the arrangement and Studio. Finish text entry or
close an open menu first. The focused drum grid uses **Space** to toggle a
step. Right-click a step or press **Shift+F10** on the focused grid for its
options. Use **Help → Keyboard Shortcuts**
for the rest of the controls. See [drafts and clip selection](workspace.md)
for what happens when you switch between clips.

![Drum step menu with velocity presets and row actions above the selected hit.](screenshots/flow-step.png)

![The native shortcut reference groups transport, editing, Studio tools and gestures.](screenshots/flow-shortcuts.png)

## Remix Night Market

Start with a fresh copy of **Night Market.rizz.json** and its WAV files.
Use **Ctrl+Shift+S** to save a working copy. Play bars 1–8: listen for the
opening melody on **Lanterns**, then the answer at bar 5. The aim is to
change their tone and timing without moving the drums. Everything here uses
built-in tools available in 0.8.3.

![The filter curve over the Night Market arrangement. The red playhead crosses the rising line while Lanterns plays.](screenshots/production-lanterns.png)

The screenshots show the Linux preview build with silent output. Choose
your normal audio output for listening. Stop playback between steps.

### Layer two voices

Click the **Lanterns** track name. Open **Project → Production tools… →
Rizz Rack**. Choose **Factory → Crosswind · layered** and check **Synth
layers**. The Foundation chain plays the original register. Air plays an
octave higher. Move **M4 Distance** from 0.50 to 0.85, click **Apply rack**
and play the opening. To compare, tick **Bypass**, apply and play again.
Clear Bypass and apply to return to the layered sound.

![Crosswind on Lanterns with Distance set to 0.85. Air is transposed 12 semitones above Foundation.](screenshots/production-rack.png)

### Insert a filter

In **Plugin library → Browse**, check that **Destination** is **Lanterns**.
Search for `filter`. Click **Insert** beside **Filter · RizzDAW · Built-in**.
This puts one filter on the track after the two layers. No plugin scan is
needed. If the list is empty, choose **Clear** and repeat the search.

![The built-in Filter is the only search result, with Insert on its left.](screenshots/production-library.png)

### Draw a four-bar sweep

Choose **Automation → Lanterns · 1 Filter / Frequency**. Set **Start tick**
to **0** and **Beats** to **16**. Click near the bottom left of the graph
to start low. Add a higher point one quarter across, another near the top
three quarters across, and a lower one at the right edge. Select the second
point and choose **Curved** to ease into the third. In **Read**, play from
bar 1 and listen for the melody to brighten and then soften before bar 5.

![Four frequency points span 16 beats. The selected white point starts the curved rise.](screenshots/production-automation.png)

### Freeze and restore

For this comparison, tick **Bypass** in Rizz Rack and click **Apply rack**.
An active rack prevents track printing. To include the rack in the finished
mix, leave it active and use **Project → Export WAV** instead.

Choose **Print → Freeze chain**. Let the job finish without editing. When a
single waveform replaces the notes, play it, then choose **Restore frozen
track**. Check that the notes and filter return. Clear **Bypass** and apply
the rack again. **Bounce in place** replaces the clips; reversing a bounce
requires Undo before closing the session.

![Lanterns has one Freeze chain waveform above the Print tab’s Restore frozen track button.](screenshots/production-freeze.png)

### Change the timing at bar 5

Close Production tools and click **Lantern call** on Lanterns at **bar 5**.
Choose **Groove** in the piano roll (under **Edit** in a narrow drawer).
Try **Pocket**, **All notes**, **1/16** and **60%** swing. Compare the
outline of the first E4 with its new start. **Preview** plays the draft.
Choose **Commit groove**, then **Update MIDI clip** to hear the change with
the drums. **Cancel** discards the proposal before committing.

![Pocket offsets the solid notes from their outlines. The phrase still has 19 notes.](screenshots/production-groove.png)

### Shift a recording up a fifth

Click the first waveform on **Glass canopy**. Open **Project → Production
tools… → Stretch** and check that the clip is **Glass tide**. Set **Pitch**
to **7 st**, **0 cents**, leave **Duration** at **100%** and choose **Tonal**.
At a comfortable monitor level, use **Preview** to hear the dry clip. Click
**Print to clip** and wait for the new WAV. Play the mix and check that the
next clip still starts in the same place. Undo before trying another pitch
from the original.

![Glass tide set to seven semitones with unchanged duration. Preview is disabled on the silent capture device.](screenshots/production-pitch.png)
