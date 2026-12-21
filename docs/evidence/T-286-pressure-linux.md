# Pressure Lock · native drop and offline operator evidence

## Desktop edits and Save As · `adcffbc0` · 2026-12-16

Linux `nl1-edit-adcffbc0e4` used the release CLI from `7607e14c` (SHA-256
`c5189c34bba9885f5c93f653c71b8811504eeec63e3c0b7b10caffe81e64e376`).
The two files added or changed since that preview contain only tests. With
`RIZZ_TEST_CLI` set to the absolute companion path and release debug info off:

```sh
cargo fmt --all -- --check
cargo clippy --locked --release -p rizzdaw --lib --tests -- -D warnings
cargo test --release --locked -p rizzdaw --lib -- studio::tests::pressure_lock::pressure_lock_native_edits_survive_save_as --exact --ignored --test-threads=1
```

All three commands passed. The [regression](../../apps/rizzdaw/src/studio/tests/pressure_lock.rs)
ran once in 16.59 s under Xvfb with null audio. It generated the 64-bar
starter, changed snare velocity 48 → 72 and lead velocity 104 → 83, rotated the
24-step bass pattern by four steps, set wavetable position to 0.25 and matrix
depth to +0.5, then moved the bass fader to −3 dB. The patch edit created a
different print and occupied one undo step. Undo and redo restored the exact
document instances. Save As left the original project bytes intact.

Ordinary reopen loaded the new bass media ID and its file matched the edited
hash. Trusted reopen restored all three native instruments, the same bass
slot, score, edited patch, fader, drum and MIDI edits and the `fx` cutoff lane.
The prior `fb7cff5f` run stopped before generation: the fixture had not created
the output parent. Reproduced CLI exit 4 without it and exit 0 with it.
Corrected results SHA-256 `f16408573ae2ffd8f60161a319ee0b9bbb970a3919828d71b986e10806b775b5`.
[Windows reproduced the edit and reopen check](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7785933472)
at `5cb2f0dc` with the matching release CLI. The reported native edit test
passed in 49.18 s; the Welcome browser drop and staging cleanup test passed
in 6.96 s. The CLI used release mode; the posted test commands used the
default test profile. These automated checks leave the interactive playback
and retained-project checks on the Windows worksheet open. The owner's genre
approval for both drops is already recorded.

## Reading the project length · `7607e14c` · 2026-12-16

`nl1-milestone-7607e14c52` generated the F minor starter and the E minor
variation with the verified release companion. Both reopened at 140 BPM
with eight tracks and zero `inspect` warnings. To reproduce in new folders:

```sh
"$CLI" new-song --style dubstep --key Fm --bars 64 --seed 7 --out "$OUT/Pressure"
"$CLI" inspect "$OUT/Pressure/Song.rizz"
"$CLI" style dubstep --out "$OUT/Take" --key Em --seed 8
"$CLI" inspect "$OUT/Take/Song.rizz"
```

The seed 7 song has 64 arranged bars. `inspect` reports 312,576 ticks,
or 82 bars rounded up, because [overview](../../apps/rizzdaw-cli/src/agent/overview.rs)
counts the full span of every clip. [Forge prints](../../crates/rizz-engine/src/forge_print.rs)
reserve 30 seconds after the last note-off, rounding up to a tick. Release
audio occupies part of that time. At 48 kHz the last nonzero stereo frame
of each dry compatibility WAV was measured by scanning back from its end:

| F minor part | Total frames | End of nonzero audio (exclusive) | Trailing zero seconds |
|---|---:|---:|---:|
| `sub` | 6,698,057 | 5,522,990 | 24.481 |
| `bass` | 6,698,057 | 5,404,299 | 26.953 |
| `fx` | 6,039,771 | 4,622,048 | 29.536 |

The [J2 export](../../examples/styles/dubstep/check_j2.py) uses
`--range 64 --rate 48000 --block 512 --pcm24` (5,266,286 frames).
For manual edits and reopen checks see the [Windows worksheet](../handoff/next-level-nl1-windows.md).

## Revised sub and generated builds · 2026-12-15

`nl1-pressure-b5569fcea2` tested [G1 `a2388d9f`](https://github.com/mojomast/rizzdaw/tree/a2388d9fd70a18d9c0aedaaf2def73870d913d11/examples/styles/dubstep)
and [A6 `fca3150b`](https://github.com/mojomast/rizzdaw/tree/fca3150b0b648f0ed38778081297ea2f20025734/tools/agent-eval)
on Git tree `7b9e96f12a2d918073994585cdb544ce3530b840`. `batch.py pressure`
passed: 72 Rust executions, zero failures, three ignored entries; seven
style, seven J2 and 25 offline harness tests. Formatting and strict Clippy
passed. Reproduction commands follow in the first-run section below.

### J2 · both complete drops passed

| Bars | BPM | Snares | Rate bars | Kicks with dips | Minimum dip | LUFS | Estimated dBTP |
|---|---:|---:|---:|---:|---:|---:|---:|
| 25–40 | 139.54 | 16/16 | 14/16 | 36/36 | 5.875 dB | −9.844 | −1.578 |
| 57–64 | 139.54 | 8/8 | 7/8 | 18/18 | 5.905 dB | −9.770 | −1.577 |

Each drop passed all nine checks independently. Zero extra onsets, zero
clipped samples and sub correlation above 0.999999998 in each range. The
second 64-bar song produced the same PCM24 WAV. Creating a third song in
the original folder was refused without changing the files or revision.

After the run, `validate_song` and `measure_sub` from `8c35eb27` checked
both retained `inspect` responses against the plan and their own WAVs.
Both passed: distinct four-bar halves of each K8 roll, final three-step
rest, both 160–14,000 Hz A7 sweeps on one lane, 14/5 dB duck settings and
mono last-note priority in the F minor plan. All 24 dry sub windows per
song measured **65.4064–69.2957 Hz** with identical stereo channels. The
E and G minor regressions check scheduled notes, not rendered frequencies.
This additional audit postdates the archived `metrics.json`. Nine synthetic
tests passed with the expanded scorer. In `nl1-studioexpand-0609c77301`,
`cargo test --locked --release -p rizzdaw-cli --test critique --test workshop_report --test style --no-fail-fast`
passed the subsequent `6628edd9` budget boundary regression. This checks
128 versus 129 expanded actions and charges repeated builds for one shared
cutoff lane. The [workshop report](T-288-review-linux.md) lists the other
results. `python3 -B examples/styles/check.py "$CLI"` passed all seven tests.

### J3 · revised standalone Drop

The seven-call offline bootstrap passed technical and musical checks from
an empty project: all 72 kicks, minimum dip 5.890 dB, 32/32 beat-three
snares, 27/32 rate bars, four divisions, 139.54 BPM, −9.839 LUFS and
estimated −1.578 dBTP. `model_gate` is null. Native desktop audition and
authorized model trials remain open.

| `pressure-a2388d9fd70a-fca3150b0b64` artifact | SHA-256 |
|---|---|
| Style | `e2eb1c033f44a5fdc9e399de8faabcf4db9260e7ca041f9859531a30481cca4c` |
| Release CLI | `5149c9032c809adf61f01ac3ed1c179f772755e1e1134d73a38614856bd34c23` |
| `j2/master.wav` and `j2/second.wav` | `2912c7679eb3d5efaad7c4b30a65bd4d2930f0299a90b432d4a37568b2749f4e` |
| `j2/drop-25.wav` | `eff2e3bd7f1f36a65fd466ad64ee7804605d2bf53f7665989eb41f663632864d` |
| `j2/drop-57.wav` | `b4bb709778df4a81360e9288e0b75adec6a54da2e6f9976c35605710ddb0f830` |
| `j2/metrics.json` | `adb413dcb20f68214725721f9abb354e4a2ffc1d08cdae1185b70771d2617cc5` |
| `j3/bootstrap.json` | `fcbda2782acade89693c70e883686b29f01d57e76193f6eadf4b33d5554eb66b` |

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
