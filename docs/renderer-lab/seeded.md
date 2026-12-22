# Seeded project graphs and failure reduction

Use these public synthetic cases to drive independent renderers with the same
project, callback sizes and edits. Run at the repository root with Python 3.10+
(standard library only). Use a fresh scratch directory for `$OUT`.

```sh
export PATH="$HOME/.cargo/bin:$PATH"
LAB=tools/renderer_lab/seeded.py
python3 -B tools/renderer_lab/test_seeded.py -v
python3 -B "$LAB" generate 42 > "$OUT/full.json"
python3 -B "$LAB" replay "$OUT/full.json" > "$OUT/replay.json"
python3 -B "$LAB" materialize "$OUT/full.json" "$OUT/project"
```

`generate` accepts one unsigned 32-bit integer. The `rizz-seeded-graph/v1`
plan contains an ordinary schema-v1 **`document`** and separate driver data.
`materialize` creates a **new** directory containing `session.rizz.json` and
its relative `pulses.wav`. The file is stereo PCM16 at 48 kHz, 32,768 frames:
from silence, write `(16384,-8192)` every 997 frames starting at zero and
`(-4096,12288)` 31 frames after each hit. The native media record pins the
whole-file BLAKE3; the generator checks the exact RIFF bytes against SHA-256.
Resolve the relative file in the new directory. Never substitute machine media.

## Reproducibility and validation

The generator hashes `rizz-seeded-graph/v1/<decimal seed>/<label>` as ASCII
with SHA-256. Choices use the first four bytes big-endian modulo option count;
UUIDs use `id/` labels and the first 16 bytes with v4/version and variant bits.
An unrelated deletion cannot change a surviving draw. Retain the tool revision,
seed, plan and digest with evidence. Hash compact sorted-key UTF-8 JSON **without**
the CLI's final LF (`fixtures.canonical`). Seed 42 full plan SHA-256:
`cca6257b14092b48ff8ca4a192d6b16570c1635e637c752b1055c7fda525120e`.

`replay` regenerates from the seed and ordered `keep` list, including after
reduction. It requires exact canonical equality, rejecting unknown fields,
edited media, dangling targets, wrong types, drift and reordered ties. File
input is limited to 32 KiB with duplicate keys rejected; selections have at
most 64 labels. This validates a **closed fixture grammar**, not arbitrary
project files. Full plans have 2–4 Forge slots, one PCM source, two groups,
one or two returns, ≤16 written notes and 17 driver events. The static graph
checks combined routing/key dependencies for cycles. All plans retain at least
one source. Generated IDs are fixture-local.

Native fields follow `rizz-persist/src/{dto,mapping/native}.rs`,
`rizz-engine/src/{forge_score,synth,mix,automation}.rs` and
`apps/rizzdaw-cli/src/render/tests/live_midi.rs`. A marked Forge track has
`org.rizzdaw.live-midi:1`, a self-contained v1 patch and editable synth pattern.
The media ID supplies source geometry; only the PCM track plays the WAV.
Use the native Forge-aware codec. Reject warnings, fallback, skipped automation,
missing media and unsupported live operations explicitly. The Python tests
exercise construction, wire invariants, selection, reduction and synthetic
observations. Actual native load, render, callbacks and parity need external
drivers; a project-only CLI render cannot establish script coverage.

## Two runs per plan

Start each run fresh. Render 32,771 stereo frames at 48 kHz, cycling `blocks`
and truncating only the last call. Each pattern totals 512. Keep the complete
timeline including latency and the three-frame last call. No implicit tail.

1. **Live.** Start Play at zero with the document loop. Deliver `events` as
   `[absolute_output_frame, operation, ...]`, stable in list order at ties.
   Never retime this script on a loop, tempo edit or seek. Capture the master
   and installed edit/transport outcomes for differential comparison.
   `on` carries Forge slot UUID, zero-based channel, MIDI key, occurrence ID,
   normalized velocity; `off` carries the same identity without velocity.
   `cc64`, `pitch14` and `pressure` take slot, channel, raw value. Deliver at
   sample offsets to the named live input alongside written notes. Preserve
   overlapping same-pitch occurrences, pedal holds and expression precision.
   These controls are a driver requirement; flag any unsupported translation.
   All other operations occur before a callback at an exact boundary:

   | Operation | Meaning, cumulative on the last installed snapshot |
   | --- | --- |
   | `same-identity` | Replace the graph with a fresh compilation of unchanged intent. |
   | `append track device` | Append the supplied native slot to the track chain and install. |
   | `replace-key device source tap` | Replace the compressor's existing key edge and install; keep its device ID. |
   | `enabled device bool` | Install bypass (`false`) or re-entry (`true`), preserving the route. |
   | `tempo bpm` | Install the new constant tempo, retaining the tick range and remapping transport. |
   | `seek-tick tick` | Ordinary rolling seek in the installed map, no history replay. |

2. **Linear reconciliation.** Start offline at zero, unity transport gain,
   with looping disabled and no script. Keep all lanes, routing, gain, pan and
   inserts. Capture the whole graph once without solo rewrites. The initial
   detector reads PCM pre-fader, aligned against the inner group. Each native
   limiter reports 128 frames (`latency_frames` by device ID); all other
   fixture inserts report zero. `remaining_frames` gives output latency minus
   each track's departure, accounting for sends and detector waits. These
   values apply only to the **initial** graph. See [tap semantics](render-graph.md).

For run 2, provide a capture directory with `plan.sha256` (lowercase digest,
optional LF) and the following interleaved LR IEEE-f32 little-endian files,
exactly 262,168 bytes each. Track names are unique and generated locally.

* `post-<name>.f32le` for the union of `stems` and `master_inputs`, raw
  post-fader, before the final compensation delay.
* `stem-<name>.f32le` for each source in `stems`, as delivered. Check byte for
  byte against its post tap shifted by the remaining frames, zero prefix, same end.
* `master.f32le` delivered. Only `master_inputs` enter this unity, insert-free
  master directly. Sum their aligned taps once, clamp to ±1 and allow ≤1e-6
  absolute error per channel sample for rounding. **Do not sum source stems**:
  they exclude downstream group processing and parallel return contributions.

```sh
python3 -B "$LAB" reconcile "$OUT/full.json" "$CAPTURE"
```

Exit 0 means internal agreement; 1 reports mismatches including unexpectedly
silent stems/master; 2 means invalid evidence, including nonfinite samples.
This checks delivery, not independent DSP correctness or producer provenance.

## Shrinking a discrepancy

```sh
python3 -B "$LAB" reduce --budget 128 "$OUT/full.json" -- python3 -B "$PREDICATE" > "$OUT/small.json"
python3 -B "$LAB" replay "$OUT/small.json"
```

Supply a trusted deterministic predicate command (argv, no shell). It gets one
canonical plan on stdin per process. Exit **42** only for the same targeted
failure; exit **0** if absent. Other exits and a 10-second timeout abort. Keep
driver faults, unsupported inputs and different discrepancies distinct from
the target. The test suite includes a process-only demonstration using CC64
presence as the predicate; it requires no renderer.

The reducer checks the original, tries deleting chunks then individual labels,
and rechecks the final failure. Budget 2–512 calls includes both checks. It
rebuilds after each deletion: group removal redirects main paths to master,
missing sends/keys and dependent edits disappear, compressor removal drops
its lanes, slot removal drops its notes and controllers, paired edges remain
paired, and taps and delays are recomputed. Absolute event times stay fixed.
Only reproducing candidates replace the current case. Stdout is the reduced
plan; stderr includes counts, digest and `one_minimal` (no single remaining
label can be deleted with its dependent closure while retaining the failure).
Budget exhaustion can leave a larger case. No global minimum is promised.
