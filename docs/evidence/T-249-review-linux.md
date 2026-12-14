# T-249 · NL2 V7 independent Astra review (Linux)

**Request changes before integration** — `67eaf8c..1986f73` only. The
four-slot serial path preserves dry samples and compatible tails, but an
incompatible swap can install the wrong processor configuration and the
output scrub hides faults from the engine. Paths below are relative to
`crates/rizz-dsp/src` unless noted.

## V7 findings

1. **High — guard transfer before swapping any slot** (`forge/fx.rs:158–160,
   172–196,271–282`; `docs/forge-design.md:34–37`). Only position and kind
   are checked. Moving a 48 kHz Delay into a 96 kHz plan replaces the newly
   prepared processor. A free 12 ms tap still uses 576 frames instead of
   1152, even after reset (`delay.rs:277–300`). A changed upstream topology
   can likewise carry an old downstream tail. Retain preparation metadata,
   require compatible rate, block capacity and topology, and report failure
   without mutating either plan so V8 can chase. Keep owner identity in V8.
   Guard a mismatched swap and compare the destination impulse and silence
   against a fresh plan. Also test a compatible swap with changed targets
   and enable flags.
2. **Medium — report invalid output and flush subnormals** (`forge/fx.rs:162–168,
   205–212`; R-RT-03, `docs/forge-design.md:31–34`). Each enabled slot
   silently zeroes NaN/Inf. An outer engine counter cannot observe those
   replacements. Return per-slot counts in fixed storage or accumulate them
   locally for V8. `is_finite()` also passes subnormals; neither
   `MIN_POSITIVE` nor `1e-30` in the extremes test is subnormal. Exercise
   NaN/Inf and `f32::from_bits(1)` through a zero-mix enabled Delay under
   the guard. Count only nonfinites, flush subnormals and preserve all dry
   bits when bypassed.

## Shared processor follow-up (outside V7 ownership)

- `FxChain::reset` visits disabled slots too. Delay, Chorus and Reverb
  logically invalidate their lines, but `compressor.rs:297–305,338–349`
  fills its entire 10 ms RMS window even in peak mode. Four compressors at
  192 kHz clear 7,680 floats per wrap. This allocates nothing but conflicts
  with the live-chase rule against history-sized resets (Forge design,
  lines 53–62). Track valid entries and subtract zero until overwritten;
  compare repeated short wraps with fresh instances under the guard.
- `compressor.rs:309–323,383–406`: in RMS mode, a finite `2^64` input
  overflows `d * d` in f32. Gain becomes negative infinity and recovers at
  a **block boundary**. At 48 kHz use this first sample, then 511 samples
  of 0.01, otherwise defaults. When the old square leaves at frame 480,
  `Inf - Inf` poisons the sum and `max(0.0)` selects zero. An independent
  `python3 -B` arithmetic probe (binary32 rounding via `ctypes.c_float`)
  predicts sample 480 ≈ 0.01 for block 480 vs 0 for 512; this is a derived
  counterexample, not an executed Rust test. Keep detector energy finite
  before storage, preserve normal-input arithmetic, and add a partition
  regression. The V7 extremes fixture uses peak detection and checks only
  finiteness before reset.

## What checks out by inspection

- `forge/fx.rs:171–229`, `latency.rs:108–142,209–234`: all seven kinds use
  the track factory and report zero latency. The sum includes disabled slots
  (R-DSP-04). Empty and disabled slots leave bits untouched. Disabled wet
  processors pause, so re-enabling can resume an old echo. Pin that behavior
  with a toggled impulse test. Continue feeding silence after note-off for
  active tails; a zero-frame call advances nothing.
- Setup allocates off-thread. Processing bounds both slices, borrows blocks
  and visits at most four slots in order. Compatible transfer swaps complete
  bypass histories, keeps the new parameters and restores the new enable
  flag. No callback heap traffic, locks, logging, I/O or panic path found
  under the prepared processor contract. Retire both replaced storage and
  parameter owners off-thread. Guard coverage includes all seven wet paths,
  populated reset and same-config transfer, not the toggle test itself.
- `forge/fx.rs:41–79,109–148`: exact `ParamDesc` copies retain defaults,
  units, scales, choices and smoothing. Qualified keys are one-based; live
  indices are zero-based and `with_values` takes bare keys. V8/V9 must bind
  the selected kind, supply help, avoid second smoothing and populate Delay
  `bpm` from the project (sync defaults on at 120), excluding host tempo
  from automation as in `rizz-engine/src/{plan.rs:1392–1399,automation.rs:225}`.

## Evidence

`git diff --check 67eaf8c 1986f73` exited 0. Builder log
`/tmp/opencode/nl1-8894eaf/T-249.log:77–89,158–159` records seven tests
passing (including 64/256/480/512/4096 and repeat), 104 filtered, dev check
finished, exit 0; four unused workspace dependency warnings. No builds,
engine runs or full gate by reviewer per assignment. No contract or dependency
requests. I did not access forbidden sources (§0.2).

## Independent re-review · `5f20030`

**Approve V7 on its base. Both V7 findings are closed.** `transfer_from`
checks rate, capacity and all four positions/kinds before any swap. Refusal
tests compare both chains with controls. Success moves bypass histories but
keeps each plan's targets and enable flags. Latency still includes disabled
slots (zero for all seven kinds). Enabled outputs zero and count NaN/±Inf
per slot, flush signed subnormals without counting them, and leave bypassed
bits untouched. Fixed arrays, borrowed slices and swaps introduce no callback
allocation or free. V8 must match owners, chase on refusal and forward call
deltas: cumulative counters survive reset but stay with each chain. The shared
compressor follow-ups above remain separate.

**Lead integration blocker:** CR-016's `create_builtin` returns `Result`.
At `forge/fx.rs:211` pass `create_builtin(slot.kind).map_err(|_| FxError::UnsupportedKind(slot.kind))?`
to `Bypass::new`; at :497 unwrap the supported fixture before `.params()`.
Recheck FX tests and Clippy on the merged API. `git diff --check 67eaf8c 5f20030`
exited 0. Builder `T-249-fix.log:81–93,162–163` records 11 passed, 104 filtered,
dev check finished, exit 0 (four unused workspace dependencies). Static review
only; no reviewer build or gate. I did not access forbidden sources (§0.2).
