# Low Lantern miniature · Forge FW229–240

Rebuild Kyle Durepos’s 12-bar D natural-minor ensemble at 100 BPM. The six
original FW217–228 voices share a reverb return. The full arrangement has
308 notes. Open **Low Lantern.rizz** for the transformed reprise, or compare
it with **Control.rizz** and two independent variations.

## Run

From the repository root, with Python 3.10+ (standard library):

```sh
python3 -B examples/agent-ensemble/run.py --dry-run
python3 -B examples/agent-ensemble/run.py /home/mojo/low-lantern --render
```

`--dry-run` checks source hashes, action and note counts, rests and the
contributor’s inverse evidence without invoking the CLI or writing files.
For the second command, put `rizzdaw-cli` on PATH or set `RIZZDAW_CLI` to
the executable. Use a **new** output directory with an existing parent on
a filesystem supporting hard links. Allow **75 MiB** without `--render` or
**135 MiB** with it. FW229’s six 12-bar stereo backings cost 66,379,776
bytes including the CLI’s per-file allowance, just under its 64 MiB limit.
Keep the `Forge-*` directory beside the projects.

## Source and verification

The seven JSON files in `source/` are byte-for-byte copies from Kyle
Durepos’s commit `4615a2afa60a0f825f0175a7cbce98169dd4f561`, directory
`experimental/forge-visual-model/song-sketch/`. See `FW229-240-MINIATURE.md`
there for the original command chain. The runner pins the SHA-256 of
[`fw229-240-evidence.json`](source/fw229-240-evidence.json), then uses its
`recipes` entries to verify all six original filenames, hashes and action
counts. The historical command results, revisions and audio measurements
in that file belong to the contributor’s CLI at
`b69ce251d5c3d65bd0e4a32b2345f06934e41803`.

The runner starts with `blank Low Lantern.rizz.json`, so the project title
survives the subsequent binary saves. It supplies each recipe’s actions in
their original order, adding only the source revision to the in-memory
recipe envelope for `plan` and `apply`. Each output is reopened with
`inspect`. The four mixes also go through `validate` and checks of every
note, patch, send, Matrix binding and automation curve.

| Recipe | Input | Output | What to compare |
|---|---|---|---|
| FW229 | blank | Foundation.rizz | Keys, Pad, Bass, Mallet, Lead, Percussion |
| FW230–235 | Foundation | Notes.rizz | Six editable 12-bar patterns |
| FW237–238 | Notes | Control.rizz | Five static sends, Miniature Air volume and three Matrix depth curves |
| FW236 | Control | Low Lantern.rizz | Two successive `note_edit` operations on the Lead reprise |
| FW239 | Low Lantern | Alternate.rizz | Reharmonized Pad and Keys; other four parts retained |
| FW240 | Low Lantern | Sparse.rizz | Nine Lead and 21 Bass notes; four emptied patterns |

## Listening map and inverse check

Pad and Keys open bar 1; Bass waits half a bar. A occupies bars 2–5.
Mallet and Percussion answer alone in the second half of bar 6. B builds
through bars 7–9. Listen from **21.6 s** for the reprise (bars 10–11), then
the quieter coda in bar 12. The export adds bar 13 for releases and reverb.

FW236 moves eight attacks up two D natural-minor scale steps, halves the
rhythm, scales the resulting lengths by 3/4 and humanizes with seed 229.
The narrower inverse selection moves them down two steps. The expected
ordered keys are `74 72 70 69 67 65 67 69`. Timing, lengths and velocities
remain transformed. The first onset moves from tick 34560 to **34558**;
the runner uses the original row indices and the contributor’s `finalRows`
to check the saved result, including the early attack. It compares all
other rows against the original notes, including the untouched coda.

`--render` uses the original `--rate 48000 --range 13 --block 512` flags.
It writes `control.wav`, `final.wav`, `final-repeat.wav`, `alternate.wav`
and `sparse.wav` (31.2 seconds each). It reports local SHA-256 digests and
final section RMS, checks the final repeat for byte equality and requires
four distinct mixes. Historical WAV hashes can vary across builds. These
offline checks do not cover GUI reopen, realtime performance or listening.
