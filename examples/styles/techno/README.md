# Ferrite Loop · techno · 131 BPM · D minor

Loop **Rotor** (1–4). The two ticks walk in cycles of five and seven
sixteenths, resetting every four bars. Mute `fx` to hear just the dry kick
under them. The same kick grid feeds a fully wet mono Reverb, Squash and a
205 Hz low-pass on `fx`. The dry kick ducks that tail by up to 10 dB.
Copy any kick edits to both racks. The bass rolls in eighths under a
dotted whole-note table sweep.

## Follow the K7 hook

The starter writes the hook straight into three editable lead clips.
From the repository root, with `CLI`
set as in the [style workflow](../README.md), use a new folder:

```sh
python3 -B examples/styles/generate.py "$CLI" examples/styles/techno Ferrite --seed 7
```

Listen for six attacks a bar in **Motor**. **Air Gap** echoes the first
half of the figure an octave up. **Return** puts degree II first at seed 7.
Try seed 8 to rotate the lead and bass together. The hook seeds (7, 19,
31) control accents independently. Remove `"section":"intro"` from the
Air Gap hook to bring back the low six-note figure. Mix targets are provisional.
