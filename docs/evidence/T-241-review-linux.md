# T-241 V4 independent Linux review — request changes

Reviewed `9425809..e1f9ed4`, `crates/rizz-dsp/src/motion/lfo.rs` against
SPEC §§0.2, 2–3, 4.1 and the Forge V4/M7 handoff. Two reproducible timing
defects block approval. Both use 48 kHz, bipolar, phase 0°, fine 1, no delay
or fade, no pattern and `tick = absolute * bpm / 3000`.

1. **Step changes can arrive one frame late** (196–210, 245–275, 281–285).
   Transport 1/4, three zero-glide steps `[-1,+1,0]`. At 150 BPM tick 1280
   (frame 25600) and 140 BPM tick 5120 (rounded frame 109714), frames
   `[edge-1,edge,edge+1]` gave `[-1,-1,+1]` instead of `[-1,+1,+1]`.
   Even exact tick 1280 yields `(4/3 - 1) * 3 = 0.9999999999999998` in
   binary64. Flooring recovers the previous index after a correct boundary
   selection. Preserve the selected integer step through evaluation; test
   later cycles, both clock modes and adjacent frames without a broad epsilon.
2. **Note retrigger is muted on a rounded-down onset** (114–123, 159–170).
   Note-origin 1/8T square, note tick 320, 140 BPM, frame 6857: observed 0,
   expected +1. Snapping advances phase to zero but depth still compares
   inverse tick 319.9933… against 320. Use the rounded absolute onset for
   the gate, including zero-fade delay edges; retain fractional fade timing.

## Clock scope and RT

- Absolute square edges and shared-seed S&H agree across independently
  remapped 140/150 BPM clocks (below). Global use requires the caller to
  supply the same transport clock and seed once per sample; note tick and
  key affect random output. M7 supplies cycle/fraction directly. V9 owns
  rejecting free origin with sync. No renderer wiring tested.
- Only constant project tempo is supported. Recomputing all past frames
  at current BPM (213–218, 254–257) is unsafe for a future segmented map.
  For example, changing 140→150 at tick 3360/frame 72000 would promote a
  square to tick 3520 because the extrapolated frame is 70400, instead of
  the true 75200. Use project-map boundaries before supporting such clocks.
  Core also uses exact rational integer-tick rounding; verify tie parity
  in V8 rather than assuming f64 reconstruction is equivalent.
- No visible RT allocation, frees, locks, logging, I/O or panic path.
  Fixed storage, bounded indices and wrapping hash arithmetic; no mutable
  history to reset. The step scan costs up to 32 boundary checks per sample.
  Guard and five-block-size test exercise square only. Extend guard coverage
  to all shapes. Finite output checks do not explicitly flush subnormals;
  verify renderer handling and measure CPU at integration.

## Checks performed

- `git diff --check 9425809..e1f9ed4`: clean. `python3 -B -` arithmetic
  probes confirmed fractional step loss and modeled square crossings.
- Standalone `rustc` 1.100.1 `--edition=2024 -Awarnings -o "$s/check" -`
  then `"$s/check"`: exit 0. Temporary stdin harness imported actual motion
  and LFO sources with a two-field Seed stand-in. Assertions passed for
  10,000 descending 1/8T half-cycle boundaries at each of 140→150→140 BPM,
  querying rounded frame +1, −1, then edge against integer parity, and 999
  S&H cycle starts compared across tempos (seed tick 0/key 60). Diagnostic
  prints exposed both failures above; a mixed-clock probe at tick 960/frame
  20571 with BPM 150 gave +1. Scratch removed.
- No Cargo runs per review scope. The 13 passing tests are builder-reported,
  not independently rerun. No engine, allocation-guard or performance run.

## Re-review `fed3b3e` — request changes

Both original probes now pass at 48 kHz. The three-step table returned
`[-1,+1,+1]` around frames 25600 and 109714 and +1 at both exact ticks.
The note gate returned `[0,+1,+1]` around frame 6857 and, with 0.2 bars
delay, around 23314. The descending square sweep and 999 shared-seed S&H
comparisons above passed again. The new bounded four-iteration correction
replaces the table scan; no new RT hazard apparent on inspection.

**Remaining blocker: half-frame ties switch one sample early at 44.1 kHz.**
For transport, fine 1, zero phase, bipolar, no glide/delay/fade, set the
previous step to −1 and the new step to +1 (indices zero-based):

| BPM | Division | Count | New index | Exact frame | Expected first +1 | Actual |
| --- | --- | --- | --- | --- | --- | --- |
| 140 | 1/8T | 24 | 1 | 262.5 | 263 | 262 |
| 150 | 1/8D | 28 | 13 | 6142.5 | 6143 | 6142 |

`step_value_at_tick` takes a reciprocal of a rounded rate. Reconstructing
the boundary before `tick_to_frame` yields 262.49999999999994 and
6142.499999999999. Preserve the synced division numerator through frame
conversion and test both ties against the half-away rule in SPEC §3.1.

`git diff --check eda9a69..fed3b3e` clean. `python3 -B -` rational comparison
identified the ties. Repeated the standalone `rustc` command above and ran
`"$s/check"` (exit 0): original cases asserted, tie diagnostics printed
`[-1,+1,+1]` at expected frame −2, −1, 0 instead of `[-1,-1,+1]` for both.
Scratch removed. No Cargo runs per scope.

## Re-review `22525e0` — approve V4 for constant-tempo integration

Both remaining 44.1 kHz ties now switch on frames 263 and 6143. At each
adjacent lower binary64 BPM the frame stays unchanged; at the adjacent
higher BPM it moves one frame earlier. All six before/on/after assertions
passed, as did signed onset ties (−368 and +63), earlier onset, delay and
three-step probes, descending square sweeps and shared-seed S&H comparisons.

`reached_frame` uses strict comparison for nonnegative frames and includes
equality for negative frames. The unchecked factors fit i128: sample rate
times 2^48 is below 2^80, scaled BPM times 8 times denominator (≤64) below
2^67, and doubled signed frame plus one fits 65 signed bits. Both larger
products use checked multiplication. Overflow or nonintegral grid operands
use bounded floating-point rounding, without an exact-rational guarantee.
Step correction still takes at most four iterations. No new RT blocker.

`git diff --check 483dbf5..22525e0` clean. Standalone `rustc --edition=2024
-Awarnings -C overflow-checks=yes -o "$s/check" -` and `"$s/check"` exited 0,
including finite-output probes at signed frame and seed extremes, maximum
sample rate, 999 BPM, 32 steps and fine 2. Scratch removed. All-shape guard
coverage is now present by inspection; no Cargo, allocator or CPU run here.
