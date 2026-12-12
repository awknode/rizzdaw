# A song and its editors in one window

Open `examples/afterglow/Afterglow-Live.rizz.json`. Press **Space** to
start the song. Click the **body** of a clip once. The matching editor
appears below the arrangement. Click another clip to change editors.

![The selected Glass keys clip with the piano roll open below the timeline](screenshots/workspace-midi.png)

| Click | What opens | How to hear your change in the song |
|---|---|---|
| **MIDI · Glass keys** | Piano roll with the clip's full note pattern and synth tone | Move a note. Choose **Update MIDI clip** to revise the selected instance or **Add MIDI clip** to keep both. |
| **Carbon break** | Sampler with the audio clip's source range | Adjust the region or chop it into pads. Use **Print to Arrange** to create a separate WAV track. |
| A **Kit** clip in [Radio Walk](link.md) | Drums with the recipe saved on that particular bar | Change a few steps, listen with **Preview**, then print the variation to a new track. |

The new print starts at the arrangement cursor. Mute the original track
if you want to compare versions without doubling the sound. **Preview**
auditions a snapshot of the editor, independently of song playback.

![Selecting the second Carbon break clip opens its waveform and pads](screenshots/workspace-sampler.png)

## Keep the right tools in reach

* Drag the top edge of the drawer to give the editor more room. **Float**
  brings back the usual mixer and device dock. Move the Studio window by
  its title bar; choose **Dock** to put it below the tracks again.
* Open **Mix Map** and choose **Float** to adjust routing alongside the
  timeline. **Expand** returns to the large graph. **Back** closes the map.
* Click a track header to select a track without opening an editor. Drag
  to move a clip, **Shift+click** to toggle membership of a selection, or
  **Ctrl+click** to split. These gestures don't switch editors.
* You can still start with an empty project. Open **Drums**, **MIDI
  Studio**, **Sampler** or **Record** from the strip below the transport.

## What the project remembers

Browsing clips adds no undo steps and doesn't change the saved song.
**Return to draft** brings back your previous work in that editor, including
its undo history. Use it **before** editing the clicked clip: the first
change makes the new version that editor's project draft. To keep an
earlier melody as well, use **Add MIDI clip** before editing another one.

The association comes from data on the clip, not the track name. An old
drum print with no saved recipe, a microphone recording and a frozen
instrument print are all audio. A drum recipe stores the pattern, not an
external sample file. If a pad needs a sample, supply it again before
printing. Keep the project's audio files together.

Use **Ideas → Load recipe…** to review a variation saved by Ideas for
the same selected track. Check the preview, then choose **Apply**.
General CLI action batches belong in `rizzdaw-cli plan` and `apply`.

See also: [Studio tutorial](studio.md) · [Recipe guide](agent-guide.md) ·
[Design references](workspace-design.md).
