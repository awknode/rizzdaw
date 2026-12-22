# Tidemarks

An original F♯ minor instrumental in 4/4 at 96 BPM. A four-note question
(F♯–G♯–C♯–A) passes between a sustained bed and short struck notes, disappears
for a half-time break, then comes back in three registers. **56 bars, 2:20,
1,039 notes, five live Forge instruments, two effects returns.**

## Run from the repository root

Use Python 3.10+ and an existing `rizzdaw-cli` on PATH, or set `RIZZDAW_CLI`
to its executable. Choose a **new** directory on a filesystem supporting hard
links. The parent must exist. These are separate runs:

```sh
python3 -B examples/agent-tidemarks/run.py --dry-run
python3 -B examples/agent-tidemarks/run.py /home/mojo/tidemarks --sparse --measure
```

- `--dry-run` checks timing, note bounds, overlap by key, tail space and
  batch limits without invoking the CLI. Give it an output path to also write
  the portable recipes and `manifest.json` (under 1 MiB).
- With just an output path, open **Tidemarks.rizz** after the build. Keep
  the `Forge-*` folders beside it. `Tidemarks.rizz.json` is the initial blank;
  using that name gives the binary master the correct project title.
- `--render` adds `Tidemarks.wav`, a 6,720,000-frame 48 kHz stereo float
  export. `--measure` includes rendering and runs `listen` on the **WAV**
  once per section (the full song exceeds the 4.8M-frame selection limit).
  It checks sample boundaries, rejects missing peaks, peaks ≤ −80 or ≥ 0 dBFS
  and clipped samples, prints peak and LUFS, and saves the native section
  summaries in `measurements.json`.
- `--sparse` requires Linux `fallocate --dig-holes` and a filesystem with
  hole punching. After each apply it deallocates zero blocks in just the new
  MIDI backing WAVs and compares SHA-256 before/after. Allow **64 MiB** for
  project creation or **80 MiB** with rendering if sparse allocation works.
  Omit the flag on other systems; allow **210 MiB** or **270 MiB** respectively.
  These are output-space estimates, excluding builds, GUI caches and stems.

## Arrangement and edits

Times are project positions. Counts are attacks in the final clips. A dash
is a genuine gap: the first live clip is moved to the entry bar as needed,
and no silent section clip is generated.

| Bars | Time | Section | Drift | Plumb | Shingle | Skiff | Flint | Cue |
|---|---|---|---:|---:|---:|---:|---:|---|
| 1–4 | 0:00 | Sounding | 16 | – | – | – | 6 | Rolled pad chords, first statement and a pause |
| 5–12 | 0:10 | Channels | 32 | 27 | 76 | – | 22 | Bass enters under a low verse; offbeats lean late |
| 13–20 | 0:30 | Crest | 32 | 31 | 108 | 24 | 25 | Hook over Dmaj7, plucked replies on the right |
| 21–28 | 0:50 | Undertow | – | 27 | 60 | 48 | – | Pad and lead drop out; Skiff takes over against a half-time rim |
| 29–36 | 1:10 | Slipstream | 32 | 27 | 76 | – | 21 | Shorter pad stabs leave holes for the rising second verse |
| 37–44 | 1:30 | Stillwater | 32 | – | – | 24 | 8 | Bass and percussion disappear; the lead filter closes then opens |
| 45–52 | 1:50 | Highwater | 32 | 39 | 120 | 48 | 25 | Denser accents, octave dip and lifted dominant answer |
| 53–56 | 2:10 | Strand | 12 | 3 | – | – | 6 | Descending reply, F♯m(add9) landing in bar 55, bar 56 for decay |

`score.py` holds the harmony, melody, performance rules, normalized v1
patches and mix. Each clip is named `<instrument> <section>`. Notes use
clip-local ticks at 960 PPQ. Timing offsets, lengths and velocities shape
articulation; velocity also changes timbre through Matrix slot 1. Five
project-time lanes sweep three cutoffs in Hz, Skiff's oscillator level and
Flint's signed velocity-to-table-position depth. Grotto (reverb) and Ripple
(delay) receive independent post-fader sends. Plumb stays dry and centered.

`run.py` emits numbered v1 recipes. Batches 01–05 each create one instrument
and its sections. The CLI charges `frames × 8 + 4096` per backing even on
sparse storage: 194.21 MiB total budget, at most 46,108,672 bytes per batch
against 64 MiB. The render adds 51.27 MiB. Each batch also stays under
128 actions and 1 MiB of JSON including the revision guard.

Compare **Flint.rizz** and **Lift.rizz**. Batch 05 copies `Flint Crest` with
`midi_clip.copy_from`. Batch 06 uses two `note_edit` selections in the new
clip, lowering bars 47–48 by an octave and six velocity units and lifting
bars 51–52 by an octave and nine units. The runner checks that only `Flint
Highwater` changes and that its media stays put. Batch 07 adds movement and
mix. Every stage pins `plan` and `apply` to the same revision, then checks
`inspect` on reopen. Final checks cover independent identities, boundaries,
every note, patches, automation, Matrix binding, returns and sends, followed
by `validate`. A failure leaves earlier stages available for inspection.

The manifest hashes the portable recipes and expanded final note lists;
it excludes project IDs, paths, timestamps, revisions and audio. For this
score its SHA-256 is `6c4d7e9cea31f9e47a688cd1923ac0c080fe0c08154b88f1155d72e4c937d3b9`.

## Gaps

Sections are identified by clip names and boundaries. Shingle is pitched
synth percussion, and performance uses note edits and modulation rather
than a separate per-note controller stream. The silent backing WAVs support
editable MIDI; they are **not stems**. The runner exports a stereo master.
Section meters cannot assess musical balance or prove an audible tail has
fully decayed. Audition the handoff at bar 21 and the final release before
delivery. Dry checks alone do not establish successful playback or rendering.
