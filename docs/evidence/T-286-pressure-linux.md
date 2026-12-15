# Pressure Lock · native drop and offline operator evidence

## Seed 7 · first passing native mix · 2026-12-15

This measures the [G1 song at `602643d6`](https://github.com/mojomast/rizzdaw/tree/602643d6ec2ba382f27d1a00813c30ff1b31047c/examples/styles/dubstep)
and [A6 harness at `49771c7a`](https://github.com/mojomast/rizzdaw/tree/49771c7ab1124abc7796376b8c5dd6e5f98c49c2/tools/agent-eval),
combined tree `586dd5bc096729d3f42b0c7d6d9b4dbc74d468d1`. This predates the
lower sub and generated build changes. The published `068d7811` preview
does not include these cards.

From that combined tree with `OUT` an absolute, private directory and no
export overrides, use a different pair of unused output names each time:

```sh
cargo build --release --locked -p rizzdaw-cli
CLI="${CARGO_TARGET_DIR:-$PWD/target}/release/rizzdaw-cli"
python3 -B examples/styles/dubstep/check_j2.py "$CLI" "$OUT/j2"
python3 -B tools/agent-eval/check_j3.py "$CLI" "$OUT/j3"
```

### J2 · complete 64-bar project

The check generates the plan twice, creates the song and reopens it, renders
the whole timeline to PCM24 at 48 kHz, and measures both absolute ranges
using `listen` on the master and the processed bass. Snare readings come
from the master. Rate readings come from the bass; for a changing bar all
four beat rates must match. Each scheduled kick must match one unique master
onset within 30 ms; the bass dip window is 60 ms. No unmatched onsets.

| One-based bars | Sample interval | BPM | Snares | Rate bars | Kicks with dips | Minimum dip | LUFS | Estimated dBTP |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 25–40 | [1974857,3291429) | 139.54 | 16/16 | 14/16 | 36/36 | 5.651 dB | −10.169 | −1.576 |
| 57–64 | [4608000,5266286) | 139.54 | 8/8 | 7/8 | 18/18 | 5.822 dB | −10.070 | −1.576 |

Both drops passed all nine automated checks. Sub correlation was above
0.99999999 and there were zero clipped samples. A second fresh project
with the same seed rendered identically. Creating a song in the original
directory was refused, all files matched their prior digests, and the
final inspected source revision matched the initial inspection.

| Private artifact | SHA-256 |
|---|---|
| CLI | `c69ac112d147d3586d8b4f506f829630b4a737c40d5971a0b4fb3cae8607ce1a` |
| Master and repeat WAVs | `29d1e38af0ca1a397302f3f6252945e5695e5158bb0be2b491c39048dba44db9` |
| `j2/drop-25.wav` | `f2d4bbe7feb063312b763b7bbf9a1854b1b1bcf30dafc5c9bc76bf2348f6f8a3` |
| `j2/drop-57.wav` | `6584c59a56d136b4eadd086bf1c91c40b9f9825f9c1e1c646c218005936dec5f` |
| `j2/metrics.json` | `e6efd4970d151dd1eb7233b6e82e1cb899536edf169dca0b303bce889d84d2bd` |

### J3 · seven scripted calls from empty

Two revision-linked plan/apply pairs created the beat, Bass and limiter,
then Sub and its kick route. Render, listen and critique covered bars 1–32.
Independent remeasurement found all 72 kicks, a weakest dip of 5.651 dB,
32/32 beat-three snares, 27/32 rate bars and four detected divisions. The
master measured 139.54 BPM, −10.165 LUFS, −1.576 dBTP estimated, zero
clipped samples. Technical and musical checks passed; `model_gate` was
null. Flash and Astra trials are outstanding.

### Verification scope

`nl1-pressure-973e65aa7c` ran `batch.py pressure`. Rust: 69 test executions
passed and three ignored entries were reported, including the separate
standalone Drop case subsequently run explicitly. Formatting, strict
Clippy, six style checks and seven J2 scoring regressions passed. The
overall job failed because its reduced archive omitted `docs/agent-guide.md`.
Restoring the guide from the exact same Git tree and rerunning
`python3 -B -m unittest discover -s tools/agent-eval` passed all 25 tests.
The retained artifact directory is `pressure-602643d6ec2b-49771c7ab112`.

Independent review identified the sub crossing 100 Hz in G minor and
the need to use K8 and A7 generators in both builds. Verify the revised
song separately. Human listening, editability and Windows playback remain
open.
