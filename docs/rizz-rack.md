# Rizz Rack · T-176

Select a regular track in Arrange and open Rizz Rack. **Apply rack** commits the
whole draft as one project edit and updates playback. **Revert** discards the
draft. **Remove** clears the assignment immediately. For an A/B check, toggle
**Bypass** and apply. Undo/Redo and saving the project operate on the applied
version. A preset file saves the draft, so you can try variants without changing
the project. Choose a new filename for each save.

## Three starting sounds

[Layer two voices on Lanterns](flow.md#layer-two-voices) shows the Crosswind
chains and a before/after check with Bypass.

* **Crosswind**: add a native synth clip, then apply this two-layer sound. A
  felt voice sits under a moving upper octave. Raise M4 Distance to trade
  the close voice for the stereo layer; M1 Open sweeps both filters.
* **Understory**: play notes on either side of MIDI key 60. Below 60 the
  left-hand voice plays. From 60 up, velocities 1–89 use soft keys and
  90–127 switch to a bright strike. Move the upper zones into each other to
  double the notes in the overlap.
* **Side light**: use this on audio. A close, saturated chain plays in parallel
  with chorus, echo and reverb. Reduce M6 Echo for shorter reflections.

**Empty** starts a single direct path. Choose **Clip FX** to feed every chain
the track's clips (including their original synth sounds). Choose **Synth
layers** to replace the sound of supported native synth clips. Ordinary audio
then skips the rack. Both modes follow subsequent edits to the source clips.
These are arrangement sounds; Studio's live keyboard preview is separate.

## Build a rack

1. Add up to four parallel chains. Double copies a whole chain with mappings.
   Set gain, pan and mute per chain. Identical signals add; leave headroom.
2. In Synth layers choose a voice, inclusive key (0–127) and velocity (1–127)
   ranges. A note needs both matches. Gaps are silent. Transpose by up to two
   octaves after matching; notes transposed outside 0–127 are dropped.
3. Use **+ Serial FX** to insert up to eight native stages per chain. Process
   top to bottom, reorder with arrows and audition bypass with **On**. Open a
   stage to edit its parameter values. The project controls delay tempo.
4. Change **Direct** to M1–M8 on as many parameters as desired. Set the start
   and end in the parameter's own units. Reversed ranges work. Mapping uses
   the control's native taper, including log frequency and discrete choices.
   Each target has one source; switching back to Direct holds its current value.
   The mapping moves with its stage. Rename the eight macros above the chains.
5. For movement, set Auto-pan depth (negative reverses direction) and period
   in beats. Triangle balance follows project time from tick zero, holding the
   last position after 1,024 half-cycle points. Native chorus, phaser, flanger,
   delay and synth modulation remain available. Macro positions are static
   until applied; there is no recorded macro lane.

## Compatibility and limits

This is a **track** extension `org.rizzdaw.music-rack` version 1, distinct from
the drum clip recipe. Presets are bounded JSON (128 KiB), native-only and
contain no project identities, external binaries or media paths. Unknown rack
versions remain opaque and inactive. Use an unfrozen native track; bypass the
rack before freezing the original instrument. Adding a hosted plugin or changing
the track to a bus disables rack processing. Other tracks can still host plugins.

During playback and export, compilation builds temporary tracks feeding a
group with the original track's identity, devices, mixer and routing. The
arrangement stays editable with no duplicated clips on disk. The output pan
uses group balance. Crossfades apply within each source path; avoid crossfading
synth against ordinary audio in layer mode. The plan exposes temporary IDs in
addition to document IDs. Limits per plan: 64 additional strips including dry
audio paths, 128 rack stages and 16,384 layer clips, plus engine limits. If
an expanded project exceeds the synth budget, compilation fails instead of
playing an unsplit backing WAV. Reduce layers or simultaneous notes.
