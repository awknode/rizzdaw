# T-244 · V5 independent Linux review

**Accept for integration** (`59a31e4..06c134f`). No blocking defect found in
the two V5 modules under the validated-input, synchronous renderer contract.
Existing tests and trait signatures remain intact. This is not engine signoff.

## Adversarial checks

- `matrix.rs:107–141`: each changing pass marks at least one of eight macros
  or sixteen depths, so at most 25 scans including convergence. A shared LFO →
  macro 8 → depth 1 → shared LFO cycle is legal until a local input (even
  pressure via at zero depth) reaches macro 8. Reverse slot order delays but
  cannot hide that path. Nonshared LFOs, wheel, bend, velocity, key, random
  and envelopes are local. V9 must classify every global LFO control and
  reject invalid indices; V8 supplies one transport sample per shared LFO.
- `matrix.rs:16–63`: C3 = MIDI 48 gives zero; 0 and 127 give −48/79 and 1.
  Gate velocity is finite and clamped. Note updates reseed from tick/key
  without overwriting controller state. Missing controllers default to zero;
  reset the source bank on fresh starts, refresh note data on retarget.
- `matrix.rs:255–311`: ascending matching slots widen before both products.
  An independent `python3 -B` stdin probe gave `(1 + 2^-54) - 1 = 0` versus
  `(1 - 1) + 2^-54 = 5.551115123125783e-17` in binary64. The former takes
  the exact base-bit path. Decimal arithmetic gave `200 × 1000^0.25 =
  1124.68265038069816…` Hz; sixteen wheel-scaled contributions give 0.5.
  Step 120/240 gives 1100 Hz at frame 4209. New targets restart from the
  last output, unchanged targets finish exactly, fresh/default and N=0 snap.
  V8 must snapshot depths and controls before any evaluations and retain
  matrices across compatible swaps; the sample field does not enforce this.
- `voice.rs:105–250`: a non-top off removes only that binding; top recall
  starts from current fractional pitch, preserves ID and retriggers only in
  mono. Independent two-octave calculation after successive 24k-frame runs
  at 48 kHz: 1 then 0.5 s/octave gives 54 then 66; zero snaps to 72.
  Free precedes oldest release then lowest absolute level, first slot on ties.
  Stealing a released note cannot clear a newer binding on its lane. Both
  glide and feedback check generation. `prepare` restarts serials: discard
  buffered IDs/reports at reset, never forward them to a replacement manager.
- `voice.rs:252–280,442–571`: 44.1 kHz requires 45 frames; +1 to −1 gives
  43/45 on step one. Recapture uses the emitted mix, not the initial victim.
  V8 must tick residuals with zero input after early completion. Fixed arrays,
  bounded scans, checked external indices and value-only state; no RT owner
  drops, locks or I/O found. Guard counts frees too. The fixture prebuilds
  storage and runs 32 real 16-unison stacks, stealing at 4090 and 4096 across
  64/256/480/512/4096 blocks. Equality is numeric, not signed-zero bitwise.

## Evidence and remaining coverage

`git diff --check 59a31e4..06c134f` clean. Reviewed builder log
`/tmp/opencode/nl1-8894eaf/T-244.log`: 55 passed, zero failures; Clippy dev
profile finished; four unused workspace dependency warnings. No Cargo builds
or platform gates rerun per review instructions. The guarded ramp uses empty
slots; the wheel test substitutes a closure and the stack reads only random.
Add a guarded populated log route using actual `Sources` and an order-sensitive
cancellation vector at integration. Verify renderer reset, nonfinite handling,
denormal flushing and swap continuity there. No CPU or engine claims.

I did not access forbidden sources (§0.2).
