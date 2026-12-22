# Lantern Current

An original six-bar D Dorian duet at 120 BPM. Keel plays the bass; Beacon
answers off the beat and sends to the Cove reverb at −14 dB post-fader.

From the repository root, use Python 3.12+ and a `rizzdaw-cli` on `PATH` with
`blank`, `live_forge`, `midi_clip` and signed Matrix lane support (8d761fd3).
Set `RIZZDAW_CLI` to select a specific executable. Choose a **new** directory:

```sh
TMPDIR=/home/mojo python3 examples/agent-sections/run.py /home/mojo/lantern-current --render
```

The runner writes a reusable `score.json`, creates `Blank.rizz`, then plans
and applies the same revision-guarded recipe. It reopens `Lantern.rizz` and
checks the six clips, all 34 notes, both patches, lane points, Matrix binding
and return routing. Keep the generated backing folder beside the project.
The score is deterministic; project IDs and revisions vary.

| Bars | Clip on each track | Beacon velocity → oscillator position (Matrix 3) |
| --- | --- | --- |
| 1–2 | Track name | Soft pickup, depth −0.25 |
| 3–4 | Flare | Accented run, depth +0.375, cutoff climbs to 6,200 Hz |
| 5–6 | Embers | Longer notes, depth −0.125, falling level and cutoff |

To change just the high run, edit the `notes` action with `track: Beacon`
and `clip: Flare`. Note starts are local ticks; the three automation lanes
use project ticks. The signed depth lane uses −1…+1. Clear it with `points: []`
before replacing the route.

Omit `--render` to skip `Lantern.wav`. Rendering adds two bars for tails
(16 seconds total, stereo 48 kHz PCM24). The runner checks duration and
each section's mix peak; it does not measure individual stems.
