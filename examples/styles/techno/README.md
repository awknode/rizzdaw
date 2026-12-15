# Ferrite Loop · techno · 131 BPM · D minor

Loop **Rotor** (1–4). The two ticks walk in cycles of five and seven
sixteenths, resetting every four bars. Mute `fx` to hear just the dry kick
under them. The same kick grid feeds a fully wet mono Reverb, Squash and a
205 Hz low-pass on `fx`. The dry kick ducks that tail by up to 10 dB.
Copy any kick edits to both racks. The bass rolls in eighths under a
dotted whole-note table sweep.

## Add the K7 hook

Style v1 accepts `arp`, `bass` and `chords`. The starter uses `arp` on
`lead`. Finish the seed 7 arrangement with the separate `hook` recipe
on its three editable synth clips. From the repository root, with `CLI`
set as in the [style workflow](../README.md), use a new folder:

```sh
python3 -B examples/styles/generate.py "$CLI" examples/styles/techno Ferrite --seed 7
"$CLI" plan Ferrite/Song.rizz.json examples/styles/techno/hook.json
"$CLI" apply Ferrite/Song.rizz.json examples/styles/techno/hook.json Ferrite/Hook.rizz
```

Listen for six attacks a bar in **Motor**. **Air Gap** echoes the first
half of the figure an octave up. **Return** puts degree II first. For a
native full-song take the clip names are `Motor 5`, `Air Gap 9` and
`Return 13` instead of `Part 2` through `Part 4`. Match the progression
rotations to the bass if you change the seed. Mix targets are provisional.
