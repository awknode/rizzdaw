# Forge · make a held note move

**NL1 development preview.** Start with a saved, editable project. Put a
long synth note on a dedicated track in MIDI Studio. Leave space after it
so you can hear the release. Save again before opening Forge.

## Try a triplet pulse

1. In **Files**, search `type:forge bank:wobble`. Click **Wobble 1/8T**
   or focus it and press **Space**. This auditions the preset at project
   tempo. It doesn't play your score.
2. Select the synth track and press **Enter** on the preset, or drop it on
   the track lane. This opens a local draft. To start from the track instead,
   choose **Project → Forge instrument…**. Under **Choose an instrument track**,
   choose **Convert synth** for editable synth clips or **Edit Forge** for an
   enabled Forge instrument. A name in the list doesn't guarantee eligibility.
3. On **Simple**, use **Find preset** and **Select match** if you still need
   to choose the sound. Choosing a preset replaces the draft, including its
   routes. The waveform is a visual aid. Use **Apply** to regenerate the
   backing, then play the arrangement. Count three pulses per quarter note.
4. Reopen the track. Lower **Wobble Depth**, apply and compare the same note.
   Use **Cancel** to discard a draft or **Undo** for a completed edit. Save
   the project to keep the result.

## Change one thing at a time

On mapped presets, **PERFORMANCE** provides four shortcuts. These differ
from **Macro 1** and the other sources under **MACROS / MATRIX SOURCES**.

| Control | What changes |
| --- | --- |
| **Wobble Rate** | LFO 1's division. A fixed choice **clears the rate pattern**. |
| **Wobble Depth** | Matrix slot 1 depth. Check its destination on **Mod**. |
| **Grit** | Filter 1 drive and a linked enabled Shaper. Use **Unlink Grit from Shaper** to leave inserts alone. |
| **Vowel/Table** | Oscillator 1 position in its wavetable. |

On **Oscillators**, pick a **Wavetable**, then move **Position**. Listen for
a change in the overtones before adding **Warp** or **Unison**. On **Filter**,
lower **Cutoff** until the bright edge just disappears. Raise **Resonance**
slightly to hear where the sweep turns. Use [Mod](modulation.md) to change
the rhythm. Add [bass effects](sound-bass.md) after checking the dry sound.

## Reopen a song

Keep the backing media beside the project. Ordinary playback can use the
printed audio. For a song you trust, **Project → Open trusted Forge project…**
checks the score and backing for live editing. If you see **Compatibility
audio**, don't trim or move the print to change the notes. Restore the matching
song and media first. Unfreeze a frozen track before editing.

Resolve local changes before switching songs. If the project changes under
the editor, copy the settings you need before discarding the retained draft.
See the [Forge design](forge-design.md), [playback notes](forge-playback.md)
and [agent exercise](agent-guide.md#make-it-wobble).
