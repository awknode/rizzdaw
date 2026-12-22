# Forge musical qualification (lab only)

These are three independent tests. Use a Git worktree containing Studio
`0baab77e` (catalog via `git show`), Python 3.10+, fresh private scratch and
trusted binaries under a job timeout. No DAW session or musician media needed.

## Common schedule, replacement and routed controls

```sh
cargo build --release --locked -p rizz-engine --example renderer_reference
LAB=tools/renderer_lab
python3 -B "$LAB/forge_suite.py" plan > "$OUT/plan.json"
python3 -B "$LAB/forge_suite.py" capture "$REF" "$REF_REV" "$OUT/A"
python3 -B "$LAB/forge_suite.py" capture "$REF" "$REF_REV" "$OUT/B"
python3 -B "$LAB/forge_suite.py" compare "$OUT/A" "$OUT/B"
# Once supported, use the same capture command with --backend manifold-level-3-5
# and the candidate executable/revision, then compare A vs candidate.
```

Plan SHA-256 `5d00c61d1074daa7cd0e9f18a32c7abbf1d6bf3a9a1d2f0d7390727d42e8a594`.
The 389 cases use the [live driver](live.md) argv and stdout protocol. Emit
observations from the running engine, including the same normalized state
fields as `examples/renderer_reference/forge.rs` and `routing.rs`. Preserve
signed lane IDs, empty sentinels, actual gate order, block-end values, adjacent
control samples and initial patch BLAKE3. Emit explicit gaps if unsupported.
The per-process binary hash is taken before and after the entire suite; keep
the build receipt tying it to the supplied revision and dependencies.

* All 128 `Preset::patch_json()` outputs receive the same note IDs, pitches,
  exact velocities and absolute event times. For each compare uninterrupted
  256-frame blocks vs 127/1/31/353 and vs node transfers at 4096 and 16384.
  The reference retains adapter lanes around the transferred Forge node. Check
  **all** samples, including sustain, pedal release and the observed tail.
  Pressure, wheel and bend are global. Control indices 0–6 are normalized
  step edits with a hold point one frame earlier to prevent interpolation.
* The 33rd onset steals lane 0. Its victim's stale off must do nothing. Resolve
  all notes before panic. This checks adapter stealing; the patch may have
  fewer synthesis voices. For the recall case, adopt a fresh prepared program
  at 4096 before controls and onset. This is a generation boundary, not a
  seamless same-patch transfer or a test of concurrent host publication.
* The nested cases use typed live MIDI instead of the dry impulse, the same
  delayed key, post send, compressor, limiter and compensated stems as live v1.
  Require actual recompile installation and original-plan retirement at 6144.
  Removing only the key signal must affect master and outer stem, leaving dry
  and return identical. The delay inserts are fixture processors. Captures end
  at the requested frame, not necessarily after complete tail extinction.

Any PCM/state mismatch, instrumentation gap, deadline miss or heap event
fails comparison. Keep the JSON and all raw evidence even on failure. A 1-frame
block has a 20.83 µs budget. Investigate such misses separately from ordinary
buffer sizes. Same-binary repeatability does not prove candidate parity.

## Per-note capability

`python3 -B tools/renderer_lab/forge_isolation.py` emits canonical plan
`74bd51dffc512e101f950420d23924a1b3b33cd1add28b1d62b5c4383e8386ce`.
The current global-only adapter cannot supply this. Run with a directory argument
to validate external evidence. Provide `receipt.json` with `revision` (40 hex),
`binary_sha256`, `plan_sha256`, `status`, `cases`. Status `unsupported` with
`reason: "global-only"` and empty `cases` exits 77. For `captured`, supply each
case's actual delivered events as `observed` and `outputs` mapping a/b/master
to SHA-256 of `<case>.<tap>.f32le` (interleaved LR). Use two overlapping voices
of one instance; tap each voice before summation. Route pressure as specified.
Express one occurrence in each treatment. Only its tap and master should change,
beginning no earlier than frame 1023 with a difference observable before and
after the swap. The sibling must be bit-identical. These sensitivity checks
do not certify expression depth or prove migration compatibility.

## Cost attribution

`python3 -B tools/renderer_lab/forge_cost.py "$REF" "$REF_REV" "$OUT/cost" --repeats 4`
in an isolated release slot, no concurrent compilation. Retain host, affinity,
power policy and flags. Matrix `b20dd484e49e5aad30f7d78aed26bb322ba8b69def114e9385cb3370eb579b36`
has 36 conditions: 1/4/8 notes × 1/3/7/16 unison × static/pressure/bend.
Each uses Pine Resin with explicit unison and 18-cent detune, 320 blocks of
128 frames. Alternate forward and reverse order across fresh processes. The
two moving inputs use one endpoint per block with native interpolation.
Pressure has no added destination, isolating control overhead. Bend changes
pitch after glide. `forge_node.rs` caches cycles per slot until pitch changes;
`forge/osc.rs` caches detune ratios independently. The worst tested held
configuration requests up to 384,000 pitch conversions and 6,144,000 first
oscillator lane advances per second. This is work accounting, not a speedup.

Inspect means, nearest-rank p95/p99, maxima and misses by held, pedal-only
and release intervals and for all blocks. Release includes possible idle time.
Reject unstable PCM, dropped events or allocator traffic. Report deadline
counts even though this diagnostic returns success with misses. This measures
one live adapter at a time, excluding preparation, JSON, graph mixing and I/O.
Use [seeded pairs](seed-suite.md) and [custodian gates](qualification.md)
separately for document and song acceptance.
