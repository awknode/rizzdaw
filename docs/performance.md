# Performance · from a groove to a finished take

Development preview for the 0.4 Rhythm and 0.5 Performance milestones. It
includes [Compose](compose.md). These workflows ship in the v0.7.0 Windows release.

## Make a four-bar beat

1. Set the tempo to **110 BPM**. Press **Alt+2**, choose **Import JSON…**
   and open [Glass Ferry](../examples/glass-ferry.json). Press **Preview**.
2. Listen for a high percussion note that shifts against the snare. Select
   pad 4 and open **Rhythm**. Its **Cycle** repeats every five sixteenths.
   Set Cycle to 0 to hear just the written hits, then choose **Undo beat**.
3. Use the pad bank and bar controls to reach pad 6, bar 4. The descending
   fill ends with three strikes on one step. Right-click the step and open
   **Expression…**. Try changing its ratchets, pitch or pan. **Chance** is
   rolled once for the whole group. **Shift** moves the hit by a percentage
   of a sixteenth. With the same seed, preview and print use the same draws.
4. Choose **Print stems** for a separate track and fader per active pad.
   One arrangement Undo removes the group. **Print audio** creates a single
   stereo clip instead. Click a printed drum clip to edit its recipe.

![Rhythm controls above the Drums grid in the Linux app](screenshots/performance-rhythm.png)

**Rhythm** offers 4–16 pads and 16, 32 or 64 steps. Lengthening repeats
existing pages. Shortening trims them. **Fill lane** changes the end of
the selected cycle; **Variation** keeps quarter-note anchors. **Undo beat**
restores the previous draft. Mute and solo determine which pads print.
Stem printing is limited to 24 million frames across the active pads.

### Bring your own sounds

Drop a short WAV on the step grid for a pad. It occupies a free slice in
the session bank. One hit can use up to 131,071 frames at the engine rate
(about 2.73 s at 48 kHz). **Undo beat** restores both the previous bank
and the pad assignment. **Load slice audio…** replaces the whole bank.

Use **Save bank…** for a new WAV and **Export JSON…** for the pattern.
Printed clips play from rendered audio. When reopening a recipe to edit
its slices, use **Load slice audio…** to select the matching bank again.
Recipes never open a sample path on their own.

## Record a passage

1. Set a timeline loop range over the phrase. Stop playback. Press **Alt+4**
   for a new track, **R** in a track header to arm that track, or right-click
   the timeline and choose **Overdub here**. Opening the panel leaves the
   microphone closed. Arming selects one destination for the next recording.
2. Choose the input, channel and mono/stereo mode. **Meter input** opens
   the input for a level check. The armed header and Record panel show the
   peaks. Input choices per track last for this session.
3. Enable **Punch loop range**. The loop edges override the cursor for punch
   in and out, even with transport looping off. Set **Passes** to 1 for one
   punch or 2–8 for repeated takes, up to 128 bars total.
4. Try a one-bar count-in. With **Play along**, the count-in includes the
   preceding arrangement where available. The guide repeats at each pass.
   Use headphones. Leave software monitoring off if you hear your input
   directly through the interface.
5. Choose **Record**. The timeline shows the incoming take. Let the run
   finish or press **Space** to stop. Each pass has its own WAV.

![Punch range, input, meter, count-in and pass controls](screenshots/performance-punch.png)

The guide is rendered before recording, with built-in processing and CLAP
bypassed. It is limited to 24 million frames for one traversal including
pre-roll. A guide output interruption can leave the input recording running.
Check the recording and timing before a second run. These are audio controls;
the [MIDI recording limits](compose.md) still apply.

## Pick the best phrases

Complete passes from a successful run share one track. Close Studio for
more room. The top row shows what plays; the last pass fills unedited gaps.
Click a lane to audition from that point or use **Listen** for a dry preview
of up to 30 seconds. Drag over the phrase you want, in either direction.
Hold **Alt** to bypass snap. Each drag is one Undo. **Use all** picks an
entire pass. **Revert** returns to the last pass.

![The first half comes from Take 1 and the second half from Take 2](screenshots/performance-comp.png)

Equal-start, equal-length plain audio clips form take lanes automatically.
Unrelated overlaps can prevent grouping. The selected regions are ordinary
audio clips referencing the original recordings, with `org.rizzdaw.comp.v1`
metadata. Save the project to keep the decisions. Use **Collect and Save**
to move the media with the project. Keep the originals when cleaning up.

After an interruption, look in **Session takes**. **Recover takes…** scans
the Takes folder for compatible interrupted recorder WAVs. It reconstructs
complete frames in a separate copy. Preview before adding it to the song.

## Measure a fixed delay

Select a named input. Turn down the speakers and disable software and
direct monitoring. Route the output back to the input with a wired or
digital loopback. Choose **Check timing → Set up automatic loopback test**,
confirm the route and levels, then choose **Play cues and measure**.
The test compares two returns and rejects clipped or ambiguous readings.
Review the result before choosing **Use correction**. Check a new take after
changing buffer size or devices. This adjusts fixed delay, not clock drift.
You can also [compare two WAVs](studio.md#check-the-timing-of-a-recording).

## Render the same pattern from the CLI

From the repository root, with `rizzdaw-cli` on PATH and fresh output names:

```sh
rizzdaw-cli beat examples/glass-ferry.json ferry.wav --bpm 110
rizzdaw-cli beat examples/glass-ferry.json fill.wav --bpm 110 --pad 6
```

`--pad` counts from 1. Supply `--sample pad-bank.wav` for a slice bank.
The JSON response includes the rendered rack. Use that rack in the
[agent `audio` operation](agent-guide.md#action-map) to attach an editable
recipe, or `rack` to set the Studio draft. `actions` describes both versions.
V2 stores the first page in `steps` and three more in `extra`. Optional
`expression` has four pages of 16 values per field. Use zeros for rests and
leave pages outside the pattern length at their defaults.
