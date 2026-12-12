# Studio Flow: from a sound to a song

Try this in a copy of [Night Market](../examples/night-market/README.md).
The buttons above the timeline open tools. The drawer below holds your
current work. Click a clip to see what it plays, or open a tool directly
to work on its draft.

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
