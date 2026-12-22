# Northbound Static

Rebuild Kyle Durepos’s 32-bar A minor production at 124 BPM, then try an
independent lead variation. The eleven `recipes/fw*.json` files are unmodified
from `experimental/forge-visual-model/song-sketch` at
`f4354db306f6b132f69308050e889b0ed813ed51`. They are the positive production
chain documented in FW157–168, including FW150 automation and FW151 mix/FX.
`recipes/lead-answer.json` is an additional example for this runner.

## Run

From the repository root, use Python 3.10+ (standard library) and a CLI with
`midi_clip.copy_from`, `note_edit` and signed Matrix depth automation, as in
`52764fc5`. Set `RIZZDAW_CLI` to the executable or put `rizzdaw-cli` on PATH.
Choose a **new directory** with an existing parent:

```sh
TMPDIR=/home/mojo python3 examples/agent-northbound/run.py /home/mojo/northbound --render
```

Allow **110 MiB** without `--render` or **150 MiB** with it. The 25 silent
stereo backing files take about 96.4 MiB, and the optional WAV adds 22.7 MiB.
Keep the generated `Forge-*` folders alongside the projects. Use another new
directory to repeat the run. Generated IDs, paths and revisions vary.

## Listen and edit

Open **Northbound Static.rizz** for the full mix: Bass, Drums, Pad and Lead
feed the master, with Verb and Echo returns. The opening clips take their
track names; the rest use names such as `Lead Chorus A`.

| Bars | Start | Section | Bass | Drums | Pad | Lead |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| 1–2 | 0.000 s | Intro pickup | 0 | 5 | 3 | 9 |
| 3–8 | 3.871 s | Verse | 42 | 76 | 24 | 15 |
| 9–16 | 15.484 s | Chorus A | 64 | 169 | 64 | 32 |
| 17–20 | 30.968 s | Breakdown | 6 | 24 | 8 | 6 |
| 21–28 | 38.710 s | Chorus B | 64 | 185 | 64 | 42 |
| 29–32 | 54.194 s | Outro | 8 | 10 | 16 | 9 |

The runner starts from `Blank.rizz`. It groups clip creation into two batches
under the 64 MiB per-recipe audio limit, saving `Foundation.rizz` and
`Sections.rizz`. Compare `Sections.rizz` with `Reprise.rizz` to hear FW161:
only `Lead Chorus B` changes. The final mix adds five signed Matrix lanes
and four physical control lanes. The sectional score retains the contributor’s
five key-36 kick pickups shifted two ticks forward onto bars 3, 9, 17, 21
and 29 so their tails fit inside the new clips.

**Answer.rizz** copies `Lead Chorus A` to bar 33. `note_edit` lowers the first
eight attacks by an octave and reduces their velocities by 12. The selection
`[0, 3840)` is local to the new clip. The other 24 copied notes are unchanged.

Each stage runs `plan` and `apply` against the same source revision and checks
`inspect` on reopen. Checks cover section boundaries, 945 notes, patch settings,
automation points and bindings, sends, returns and the independent 977-note
variation. The runner also calls `validate` on the master. `--render` measures
the original 32-bar mix at 48 kHz (2,972,903 stereo float frames), reports peak
and RMS by section, and rejects silence, nonfinite samples and peaks at or above
full scale. A failed check stops the run and leaves earlier stages for inspection.

## Compare two masters

Use Python 3.10+ to compare existing files read-only. The JSON report goes to
stdout; exit **0** means identical audio bytes, **1** means different audio
bytes, and **2** means invalid input or a failed command.

```sh
python3 examples/agent-northbound/compare.py debug.wav release.wav > comparison.json
```

By default both inputs must contain the full 2,972,903 frames. `--prefix`
accepts equal-length shorter renders starting at project frame zero. The
reader checks RIFF lengths, stereo 48 kHz float32 format (standard or
extensible), a single frame-aligned data chunk and finite samples. It reads
at most 64 KiB at a time and caps file size at full audio plus 1 MiB.

To compare builds, point both CLIs at **one** saved `Northbound Static.rizz`
with its backing folders intact. Use executable paths and a new output
directory. This renders `a.wav` and `b.wav` sequentially with `--rate 48000
--range 32` and the same `--block` (default 512). To test block sensitivity,
repeat with `--block 127` and a different output directory.

```sh
python3 examples/agent-northbound/compare.py \
  --render "/home/mojo/northbound/Northbound Static.rizz" \
  --cli-a /path/to/debug/rizzdaw-cli --cli-b /path/to/release/rizzdaw-cli \
  --block 512 --out /home/mojo/compare-512 > comparison-512.json
```

- Check `same_file_bytes` and `same_audio_bytes` separately. The report
  includes SHA-256 for each file and its data chunk, plus the comparison
  host and Python version. Render mode adds executable hashes, exact commands
  and a project hash checked after each run. Keep external media unchanged.
- `first_difference` gives the zero-based interleaved sample and stereo frame,
  channel, time, section and both values. `changed` counts different sample
  bit patterns, including signed zero. The section map assumes this 124 BPM
  arrangement. For example, frames 46,452–58,160 cover the first Drums attack
  and its Verb send before Lead enters.
- Overall and section peak and RMS measure **A minus B** across both channels,
  including unchanged samples. dBFS is `20 log10(level)`; `null` denotes zero
  level. `nonzero_error_counts` bins absolute errors below the first dBFS edge,
  then between successive edges (lower inclusive), then at or above the last.
  These counts plus `zero_error` (including signed-zero changes) equal `samples`.
