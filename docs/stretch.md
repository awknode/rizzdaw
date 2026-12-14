# Stretch & pitch · 0.8.1

Select one loaded audio clip. **Print to clip** writes a new 32-bit float WAV
under the local `Prints` folder. The old file and its media entry stay intact.
Undo restores the previous clip; redo reuses the print. Save the project after
the import completes. Collect the media before moving a project to another
machine. The settings are a temporary draft: a second print starts from the
current audio, so undo first to try another variation from the original.

See [Shift a recording up a fifth](flow.md#shift-a-recording-up-a-fifth) for
the Glass tide settings and an example that keeps the original duration.

## Fit a loop

1. Enter its **Source BPM** or click **Estimate BPM & key**, check the
   suggestion and click **Use BPM**. These guesses describe the original
   trim. Silence or weak evidence can give no answer. Check for half/double
   time, relative major/minor confusion and changes of key or tempo.
2. **Match project** sets duration to source BPM divided by project BPM. A
   96 BPM loop at 120 BPM becomes 80% as long. You can set **Duration**
   directly (50–200%). The clip length rounds to a project tick. Neither
   action changes the project tempo or locks the print to future tempo edits.
3. Adjust pitch separately (±12 semitones plus ±99 cents). **Reverse** flips
   the trimmed audio, including any trailing silence, before pitch and warp.
4. Try **Beats** for short attacks, **Balanced** for mixed audio or **Tonal**
   for sustained notes. The modes use 8, 20 and 36 ms nominal overlap hops.
   Extreme shifts can change timbre, skip or repeat attacks, or sound grainy.
   There is no vocal formant correction.
5. **Warp markers** map source positions to output positions in percent,
   after reverse. To move a hit from halfway to the third quarter, add a
   marker at **50% → 75%**. The endpoints are fixed. Keep both columns
   increasing; at most eight interior points, in 0.1% steps. Very short
   segments may be rejected. Remove markers individually or **Reset** the
   draft.
6. **Preview** renders in memory and auditions the first 12 seconds dry on
   the default output. This bypasses gain, fades, track processing and the
   master. Check monitoring level first. Null audio disables playback. Stop
   cancels playback or discards a pending result; the computation can finish
   in the background. Preview and analysis create no files or undo entries.

## What a print keeps

The worker reads only the native trim and pads a short end with silence. Input
and output must each be 16–16,000,000 frames. The clip retains its identity,
start, name, color, gain, fade shape and opaque fields. Fade lengths scale
with duration. Later clips don't move; check for overlaps. Editable patterns,
racks, linked clips, frozen tracks, comp overlays and crossfade metadata are
guarded. A changed clip or tempo rejects the pending print. The existing
arrangement shortcut still offers the simpler duration/semitone edit.

See [implementation and verification notes](evidence/T-174-linux.md).
