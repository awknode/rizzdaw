# Lantern Sound | Forge

Play `Lantern Sound.mp3` or the stereo float WAV. Extract the folder before
opening `Lantern Sound.rizz`. Keep `Stems` beside it. Each of the seven
aligned audio tracks is editable. Track gain compensates for the engine's
center pan law. The stems themselves already include the mix balance.

| Time | Bar | Musical cue |
| --- | --- | --- |
| 0:00 | 1 | Embers: Beacon chimes over an opening chord, then the bass enters. |
| 0:09.6 | 5 | Crossing: Arcwire states the A–C–D–E call over the syncopated bass. |
| 0:28.8 | 13 | Undertow: drop the drums, move the answer down and open the voicings. |
| 0:43.2 | 19 | Lift: reverse the call, tighten the rhythm, climb through A7. |
| 0:52.8 | 23 | Lanterns: high A, doubled flicks, stronger chord velocities. |
| 1:07.2 | 29 | Shore: stretch the opening call and settle on D with a ninth. |

`Lantern Sound.mid` is a type 1 score for note editing. Its seven note
tracks use the same order as the stems. Load the corresponding Forge
recipes separately; MIDI does not carry their sound or mix. The exact
performance is in `Score`: each score JSON contains `[end_tick, notes]`,
each note `[on_tick, off_tick, key, velocity, lane]`, at 960 PPQ and 100 BPM.
Keep notes in chronological order; no overlapping notes on one lane.
`mix.json` specifies active RMS target, stereo balance and pre-pan peak cap.
The thirty-third bar gives the releases space to finish. No pressure lane,
external samples, new oscillator mode or experimental engine is required.

For a note editor that combines MIDI tracks on import, set the project to
**100 BPM** first. Generate seven separate type 0 files with `--parts`
and import each at bar 1 on its own track. Files `01.mid` through `07.mid`
correspond to Keel, Haze, Arcwire, Beacon, Thump, Brush and Fleck. Each
includes all six markers, 4/4, 960 PPQ, and a 600,000 µs beat. The host may
use its own tempo. Neither note import nor a new note-on reconstructs a
part's previous voice history. To rehearse the exact mix over bars 23–26,
run `lab --bars 23:26 Stems Lanterns.rizz` in the extracted project folder.

## Reproduce or edit

Use a complete checkout of the `task/forge-dsp-warp` revision in `Revision.txt`
and the stock engine commit `6196e56ed10f8f8e0c94943e51b98c876b12ab3f` in its Git
history. Requirements: repository Rust toolchain and cached dependencies,
Python with NumPy/SciPy and ffmpeg with libmp3lame. From the checkout on
the Lab host, use a **fresh output folder per run**:

```bash
export PYTHONPATH="$PWD/crates/rizz-engine/examples"
export SONG="/absolute/path/to/extracted/folder"
export WORK="/absolute/path/to/fresh/work/folder"
mkdir -p "$WORK"
slot() { python3 -B ../nl1/docs/next-level/build_slot.py --quick "$@"; }
slot python3 -B -c 'import os; from forge_lab_build import build,Path; build(Path(os.environ["WORK"])/"worker",phrase=True,song=True)'
slot python3 -B "$PYTHONPATH/forge_lab_lantern.py" "$WORK/worker" "$SONG/Score" "$WORK/mix"
python3 -B "$PYTHONPATH/forge_lab_midi.py" "$SONG/Score" "$WORK/mix/Lantern Sound.mid"
python3 -B "$PYTHONPATH/forge_lab_midi.py" "$SONG/Score" "$WORK/mix/Parts" --parts
slot cargo run --locked --offline -p rizz-engine --example lab -- "$WORK/mix/Stems" "$WORK/mix/Lantern Sound.rizz"
slot ffmpeg -n -i "$WORK/mix/Lantern Sound.wav" -c:a libmp3lame -b:a 320k -compression_level 0 -ar 48000 -ac 2 "$WORK/mix/Lantern Sound.mp3"
```

Passing an absent score directory generates the original score instead.
The worker expands only the fixture duration bound to 126,720 ticks. It
uses the archived engine's ordinary `render` path. Fresh project IDs and
timestamps change on export. Use the lossless mix and stem hashes for audio
comparisons on equivalent builds; timing measurements vary by system.

## Rehearsal and interchange checks

To keep the closing release, use `lab --bars 31:33 Stems Shore.rizz`.
Stopping after bar 32 cuts 31,780 more frames of audio (0.662 s, remaining
peak 0.05812). Both ranges started at frame 3,456,000 and matched the
corresponding full-project PCM exactly at 48 kHz; `31:33` ends with 83,420
silent frames. The range projects reference the same seven original stems.

Adjacent `--bars 23:24` and `25:26` exports rendered with 127 and 511
frames per block joined exactly to `23:26` at 48 and 44.1 kHz. The latter
used a 256-frame reference: 423,360 stereo frames, seam at 211,680, peak
error zero. The three resampled CLI renders took 395, 400 and 400 seconds
on this machine, so use a timeout longer than two minutes.

For the note editor check, generate `ensemble.mid` and `Parts/` under one
directory. Run `RUSTUP_TOOLCHAIN=1.100.1 slot python3 -B "$PYTHONPATH/forge_lab_smf.py" "$SONG/Score" <directory> <fresh-output>`.
The harness isolates the unmodified codec functions and size limit from
`e0045cf365cb2fd4ed608a96919b8f95aba7fe9c` (Rust ≥1.95). All 821 notes
matched key, velocity, start and duration after import and another export
and import, both separately and together. Each file retained 33 bars and
failed decoding when shortened by three bytes. This checks note data,
not GUI operation, marker retention or synthesis.

The optional Thump edit moves only five G1 kick bodies four ticks earlier.
Run `forge_lab_kick.py` with the same worker and extracted project, a fresh
output directory and `--trial` pointing to the original kick comparison.
The 48 kHz check reconstructed all five original measurements. Worst
100 ms cancellation below 140 Hz relative to incoherent addition improved
from 3.83 to 0.73 dB at 44.1 kHz, 3.82 to 0.71 at 48 and 3.83 to 0.72 at
96. The six new renders used 65,148 guarded callbacks, no allocations and
two elapsed overruns. The delivered arrangement keeps its original timing.
