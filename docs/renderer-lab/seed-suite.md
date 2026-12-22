# Execute seeded renderer pairs

Use Python 3.10+ and two trusted, already-built executables. From the root,
set the CLI paths, their full lowercase source revisions and a fresh scratch
path outside the tree:

```sh
SUITE=tools/renderer_lab/seed_suite.py
python3 -B tools/renderer_lab/test_seed_suite.py -v
python3 -B "$SUITE" --mode studio --seed 42 --seed 11 \
  --left "$CLI_A" --left-revision "$REV_A" --right "$CLI_B" --right-revision "$REV_B" \
  --timeout 30 --reduce-budget 64 --output "$OUT/studio"
```

`studio` materializes independent copies of the [synthetic project](seeded.md)
and runs each CLI with `validate PROJECT` (expects `valid`), then
`render PROJECT WAV --range 0.25 --rate 48000 --block 512`. A quarter bar
is 960 ticks, or `round(2880000 / tempo_bpm)` frames. `capture.unpack`
checks the RIFF, stereo float32 format and exact length. This exercises the
saved arrangement only. It cannot verify the callback script, live input,
edit installation, tap alignment, RT properties or even whether a feature was
silently ignored. No plugin cache, opt-ins or private projects are supplied.

## External producers

### Native reference (static)

Build `cargo build --release --locked -p rizzdaw-cli --example seed_reference`.
Copy the artifact to an isolated scratch folder alongside `seed_reference.py`,
`seed_suite.py`, `seeded.py`, `seeded_graph.py`, `fixtures.py` and the remaining
`tools/renderer_lab/*.py` support files. Use the **absolute** scratch path to
`seed_reference.py` as `--left` and the Manifold `seed_producer` executable
as `--right`. Run `--mode static --seed 42 --seed 11` first without reduction.
The reference validates the generated document and PCM, loads the native
Forge codec, runs one full graph with the exact block schedule, then delays
source taps using the actual plan. Preserve `native.json` and `native.sha256`
alongside each fixture's receipt. Only the wrapper is hashed by the suite.
The reference refuses `live` with 77; its static pass cannot establish MIDI
event delivery, graph swap continuity or installed transport state.

Replace `studio` with `static` or `live` and both executable paths and revisions
with the corresponding producer paths and revisions. Run each mode separately
in a new output directory. A producer is invoked without a shell as:

```text
PRODUCER MODE ABS_PLAN_JSON ABS_SESSION_RIZZ_JSON ABS_DIRECTORY
```

The last argument is also the working directory. It already contains the two
inputs and relative `pulses.wav`; leave them unchanged. `.py` paths run under
the suite's interpreter with `-B`. Return 77 for missing support (explain on
stderr), 0 with empty stderr for success. Other exits, diagnostics on success,
short files and malformed receipts invalidate the case. No stdout protocol.

Follow [the two runs](seeded.md#two-runs-per-plan) including final truncation.
Write `receipt.json` (UTF-8, ≤64 KiB, unique keys, no extra fields):

| Key | Required value |
| --- | --- |
| `schema`, `mode` | `rizz-seed-capture/v1`, `static` or `live` as invoked |
| `plan_sha256` | Lowercase SHA-256 of supplied canonical plan bytes |
| `frames`, `rate` | 32771, 48000 |
| `spans` | Actual `[output_frame, frame_count]` pairs covering the cyclic plan blocks |
| `outputs` | Object mapping each required basename without `.f32le` to lowercase whole-file SHA-256 |
| `gaps`, `warnings` | Empty arrays; report missing support rather than emulating it |
| `applied` (live only) | Actual delivered events and successfully installed operations in plan row format, including stable ties |
| `state` (live only) | Final `position_ticks` and `latency_frames` (nonnegative integers), `playing` (boolean), no other fields |

Static writes `plan.sha256`, master, post and stem files per `seeded.py
reconcile`. Each side is checked independently for alignment and master sum;
all taps are also compared byte-for-byte by digest. Live writes only
`master.f32le` and the receipt. Compare final state by field. Both modes require
interleaved little-endian stereo float32. In every mode masters must be finite
and non-silent; `compare.stream` reports first differing frame/channel, peak
and RMS error, preserving signed-zero differences. Producer claims are trusted
observations; agreement cannot detect shared bugs. The test drivers are
synthetic protocol controls, not renderer implementations.

## Evidence and replay

Exit 0 = all requested cases agree, 1 = discrepancy, 2 = invalid, unsupported
or unstable run (takes precedence). `report.json` records producer and tool
hashes, supplied revisions, host, scope, per-seed plan and output hashes,
comparisons and failure classes. Revisions are assertions; wrapper hashes do
not identify transitive dependencies. Identical binaries test repeatability.
Keep the report with the seed directories. Use up to 256 distinct `--seed`
values, or replace them with `--replay "$OUT/studio/42/reduced/plan.json"`
using the same mode and producers and a fresh destination. Replay accepts
only dependency-closed plans reconstructed from the seed.

Optional `--reduce-budget 2..512` calls `seeded.minimize` only for measured
failures. Each trial rebuilds dependent features and runs both sides. It must
retain the entire failure list (mode, output or state field, and side for
reconciliation). Repeated plans must reproduce both sides' evidence including
receipt bytes. Driver faults abort reduction. The budget includes initial and
final predicate checks; one additional replay retains the reduced evidence.
Only trust a reduction with a successful `reduction.replay` entry. Check
`stats.one_minimal` before claiming single-deletion minimality.

`--timeout` (default 30 seconds, maximum 600) is shared across both producers
per trial. POSIX timeout kills the process group; elsewhere only the direct
child is terminated. Each process gets an isolated working directory and home
with a restricted environment. This is not a sandbox or a disk quota.
