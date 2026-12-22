# From a blank project to an editable Forge sketch

> Give me eight bars at 120 BPM. Start with a legato bass riff, slow chords
> and a glassy lead. Thin out the answer in bars 5–7, leave bar 8 for the
> tails, and send the lead and chords to one shared reverb.

Run from the repository root with Python 3 and a `rizzdaw-cli` that supports
`blank` and the `live_forge` action. If the CLI is on `PATH`, omit the prefix.

```sh
RIZZDAW_CLI=/path/to/rizzdaw-cli python3 examples/agent-forge/run.py
```

The [runner](../../examples/agent-forge/run.py) prints a fresh session folder.
Open `Sketch.rizz` in Rune to edit the notes, or compare `Sketch.wav` with
`Dark.wav`. Keep the generated `Forge-*` media folder beside the projects.
Each render lasts 24 seconds: eight bars of arrangement plus four for decay.

## What changes

1. **Sketch.** [sketch.json](../../examples/agent-forge/sketch.json) creates
   Bass, Chords and Lead with empty v1 patches. The following `forge` actions
   supply the complete original sounds without inheriting factory settings.
   The recipe writes 37, 24 and 20 notes respectively, sweeps the Chords
   cutoff and creates **one** `Verb` return. Lead sends at −14 dB and Chords
   at −18 dB, both post-fader. Apply this recipe only to the blank project.
2. **Make the bass darker and tighter.** [dark-bass.json](../../examples/agent-forge/dark-bass.json)
   edits `Sketch.rizz`: cutoff 185 → 140 Hz, release 90 → 70 ms, and LFO-to-cutoff
   depth 0.07 → 0.03. The JSON stores normalized values. Compare the bass in
   bars 1–4; the notes, sends and other instruments stay fixed.
3. **Undo the sound change.** [restore-bass.json](../../examples/agent-forge/restore-bass.json)
   applies the three original values to `Dark.rizz`. For further note edits,
   use the matching track and clip names, e.g. `"track":"Lead","clip":"Lead"`.

**Exit 0** means all three plans, applies, validations and inspections passed
without inspection warnings; the sketch has 81 notes and one return; only the
three intended settings changed; the two 48 kHz renders differ, each with
1,152,000 frames and a sample peak between zero and full scale; and
`Restored.rizz` matches `Sketch.rizz` byte for byte. On failure, stop at the
reported step. The runner forwards CLI exit codes (64 invalid recipe or usage,
2 invalid project or stale revision, 3 missing media, 4 I/O or render failure)
and exits 1 for a failed example check. Each rerun uses a new directory.

Adapted from Kyle Durepos’s FW111–120 musician input at `7e5fbfd3`, under
`experimental/forge-visual-model/song-sketch/`. The only changes to
`fw111-single-original-live-forge-draft.json` are the three empty starting
patches. The follow-ups are `fw97-embedded-dark-recipe.json` and
`fw103-quick-edit-reversal-recipe.json` from the same revision.
