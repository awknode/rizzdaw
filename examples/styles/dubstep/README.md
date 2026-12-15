# Pressure Lock · 140 BPM · F minor

The upper arpeggio is the warning signal. It drops out during both builds;
listen for its return above the bass in the final eight bars. The `perc`
rack plays an eight-bar snare roll in two editable four-bar clips. The last
three sixteenths are rests. The `fx` part combines the Steam Tunnel noise
table, per-note envelope movement and a cutoff sweep from 160 Hz to 14 kHz.
Both sweeps appear on one `forge.filter1.cutoff` automation lane.

| Bars (one-based) | Section | Cue |
| --- | --- | --- |
| 1–16 | Intro | Count beat three against the shuffled hats. |
| 17–24 | Build | Listen for the roll and opening noise filter. |
| 25–40 | Drop | Listen for the short gated kick on the first upbeat and the bass duck beneath it. |
| 41–48 | Break | Follow the exposed signal. |
| 49–56 | Build 2 | The hats rest; check the space before the downbeat. |
| 57–64 | Drop 2 | Check the returning signal against the mid bass. |

## Make another take

Compare seeds 7 and 8. Each section selects a rotation by `(seed + section
index) mod variation count` using zero-based indices. Both bass layers rotate
together. Keep the build rotation at zero for the ascending noise part.
Use `rizzdaw-cli style dubstep --out Take --key Em --seed 7` with a new
folder for E minor, or choose `Fm` or `Gm`. The native writer transposes
the compose roots. When editing the pack itself, changing the list of keys
alone does not transpose the notes.

The hats mark beats one, two and four, leaving beat three open for the snare.
The mid bass comes in on the downbeat. A fully wet eighth-note delay brings
in the mono sub with the first kick. Both layers duck from the kick. The
mono voice takes the last note of each chord. In F minor the sub alternates
between C2 and D♭2, two octaves below the mid bass.

The mid bass starts from **Crosswalk**. Read each line below as four beats;
each token is the denominator of a sync division. `8T` means `1/8T`.
The six-bar transport loop starts on song bar 1, so Drop enters on line 1
and Drop 2 on line 3. Each beat resets LFO phase.

```text
 4   4   4   4
 8   8   8   8
8T  8T  8T  8T
16  16  16  16
8T  16  8T  16
16  8T  16  8T
```

For a rate variation swap two lines in `lfo1.pattern.steps`. Factory macro
M1 selects a single rate and replaces the pattern. Save a copy first.
For the equivalent of M2, adjust slot 1 depth (start at 0.30); for M3,
try a small change to `filter1.drive` and match the Shaper drive by ear.
For M4, move `osc1.pos` around 0.54. The local triangle and slot 2 also move
that position. Preset recall can replace the authored routes and overrides.

## Listening targets · provisional

Measure both drops. Aim for 140 ±0.5 BPM, beat-three snares in ≥90% of bars,
programmed wobble within ±3% in ≥75% of bass bars, and correlation ≥0.95
below 120 Hz. Check for ≥3 dB bass reduction within 60 ms of each kick.
Target −9 ±2 LUFS integrated, estimated true peak ≤−1 dBTP and no clipped
samples. Run `python3 -B check_j2.py ABS_CLI ABS_NEW_DIRECTORY` from this
folder for the two drop excerpts and the matching `metrics.json`.
For the default F minor seed 7, `sub_print` measures the dry mono sine
from 0.5 to 1.0 seconds into each drop bar, before the delay and ducking.
Expect about 65.41 Hz or 69.30 Hz. The check also compares each roll page,
both cutoff ramps and the 14 dB mid bass and 5 dB sub duck settings.

A single agent apply at 48 kHz cannot hold
all three origin-aligned Forge compatibility WAVs under its 64 MiB budget.
Publish the instruments separately when using that path.
