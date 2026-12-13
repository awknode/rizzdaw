# Inspire · Sampler

## Play a sound

1. Open **Sampler → Open sample…**. This starts a new instrument. To keep an existing instrument and add a source, use **Keys + layers → Add sample…** instead.
2. Drag the waveform handles to trim. **Start** and **End** in Cuts give exact native frames. Click a slice, then open **Keys + layers** and enable **Chromatic** to transpose it. With Chromatic off, consecutive keys play consecutive slices starting at Root.
3. For a steady single note choose **Detect pitch**. A successful estimate sets the nearest MIDI root, enables Chromatic and shows the measured frequency before tuning. Trim initial silence or a noisy attack first. Chords, drums and strong harmonics can give ambiguous estimates. Set Root manually if necessary.
4. Click the keyboard or change octaves with **Oct − / Oct +**. The root is aqua; an outline marks keys mapped in the selected layer at **Play velocity**. The keyboard covers MIDI 0–127. Each click auditions all matching sources once, up to ten seconds. For a phrase use **MIDI → Use sampler** and preview or print your notes.

**Keys + layers** toggles back to the slice editor. In a small dock, switch back to access Cuts, Sound, Timing and Grid. Each numbered layer keeps its own selection, trims, sound settings and pattern. Region renders only the selected layer. The active Beat loop sends its grid notes to the whole instrument at velocity 127. Unmapped notes are silent.

## Split and alternate sounds

For a soft and loud pair, set the first layer's velocity range to 1–70. Add the second source and set its range to 71–127. Match their roots to the recordings. Compare **Play velocity** 70 and 71. Key and velocity limits are inclusive. **Duplicate** also lets you assign different slices of a single file to different ranges.

**Round robin** 0 mixes every matching layer. Watch gain when stacking. For alternating hits, give two or more layers the same nonzero group (1–4) and overlapping ranges. Each group cycles in layer order, independently by key and set of matching layers. The first qualifying hit in a render always starts at the first match. Audition counters are separate from render and reset on patch edits.

**Loop gate** repeats until the next grid hit, bar end or MIDI note end. Adjust **Loop in / Loop out** as percentages of the slice in playback direction. The intro plays once, then the window repeats; **Ping-pong** alternates direction. In Sound, **Reverse** flips playback and **Fade in / Fade out** shape the beginning and end of the gated note, each limited to half its length. Region and keyboard auditions stay one-shot.

## Change time without changing pitch

Under Timing, choose **Stretch** for a percentage of the original region length (150% makes a one-second source last 1.5 seconds), or **Fit region** to follow project beats in quarter-beat increments. Change **Pitch** independently. Wait for **READY** before previewing or printing. These are region renders: keyboard, grid, MIDI and drum slots use natural transposition. Tuned input and target must each be 80 ms–24 s; target must be ¼–4× tuned length. The stereo overlap algorithm can soften sharp attacks at extreme ratios.

## From the timeline to a drum pattern

Keep Sampler visible. Hold **Ctrl** and drag a clip **body** onto its waveform. Release to add a pitched layer using the clip's native media offset and duration. The original clip stays in place. This copies a source range, without track processing, gain or fades. A missing, changed or undecoded source cannot be imported. Ctrl-click without dragging still splits a clip.

In Cuts, try **Detect transients** and adjust Sensitivity. The strongest stereo attacks at least 55 ms apart become boundaries inside the trim. Double-click to add cuts, drag to adjust, or choose Even cuts. Select **Slice to Drums** to replace the project drum draft and its session bank. Use Drums Undo to recover the prior rack and bank. Return a borrowed drum clip to its draft before this transfer.

Each slice occupies one slot, including pitch, gain, fades and direction. Shorter hits get silence at the end. The longest must fit 131,071 frames at the engine rate. A nonempty slice grid transfers its steps; otherwise the rack plays slices in order across a bar. Drum hits can ring over each other. **Print** to keep the sound in the arrangement. The rack recipe saves, but drum slot audio is session-only: send the slices again to rebuild the bank (this replaces drum edits).

## Recall and limits

The Studio draft stores controls and source identities, not PCM. Keep external files available at their original paths. All layers must verify before playback. Restore the original bytes and choose **Retry saved source** if any layer is offline. A failed additional load keeps the existing instrument. Single-source drafts retain the original patch format; multiple layers use an ordered version-2 bank with a selected layer index. Older apps may protect unfamiliar drafts.

Up to eight layers, 12 million native frames total (including duplicates), 16 slices per source. Each file: up to 32 MiB and six million decoded frames at 8–192 kHz. Render, audition, analysis and background loading are outside the real-time audio callback.
