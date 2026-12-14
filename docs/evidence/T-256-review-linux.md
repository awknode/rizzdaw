# T-256 · X3 Crush — independent Linux review

**Verdict: request changes** at `8d992839831a73e4ad48dadd6d784731f629d467`.
The three headline examples have test coverage, but full-wet output can violate
sample-and-hold and one numeric expectation reuses production code. Line
numbers below refer to `crates/rizz-dsp/src/crush.rs` at that revision.

## Findings

1. **Medium — full wet leaks a dependence on the current dry sample**
   (269–283). At 48 kHz, 6 kHz reduction, 8 bits, jitter and filter off,
   mix 100%, feed `[0.5, 1e30]`. Both frames should be 0.5. The second
   `dry + (wet - dry) * 1` loses 0.5 in f64 and returns zero. Both values
   are finite, so the existing extreme test misses this. Use the wet value
   directly at unity or weight dry and wet separately. Assert exact hold
   and wet bounds for alternating extreme inputs on both channels.
2. **Medium — fractional oracle is not independent** (377–388). Both
   checks inherit `quantize_int` errors, contrary to AGENTS. For 0.3 at
   8.5 bits use `(38/128 + 77/256)/2 = 153/512` directly. Test a live
   depth change too: first targets snap, so static settings never exercise
   smoothing. The 256-level ramp and eight-frame hold expectations are
   independent. The hold test checks only four groups on the left.
3. **Coverage — no anti-alias measurement** (250–258, 412–440). The
   one-pole runs before capture, even when deselected. Ignoring the switch
   would still pass. At 48→6 kHz, pole `p = exp(-2π·2700/48000)` gives
   `20 log10((1-p)/|1-p exp(-j2πf/48000)|)` of −0.145, −3.436 and
   −11.696 dB at 500, 3000 and 11000 Hz respectively. These are analytical
   predictions, not measured DSP results. Compare on/off steady-state
   1 kHz fold from an 11 kHz sine and a 500 Hz passband control at 24 bits,
   zero jitter, fully wet. No minimum attenuation is specified.

## Determinism, transfer and RT

- Separate stereo histories, shared capture clock, instance-local wrapping
  RNG; no global stream. The stereo 4096-frame comparison covers 64/256/
  480 (256-frame tail)/512/4096, repeated seed, different seed and zero
  jitter. Float equality misses signed-zero differences. Add bitwise replay
  with identical timed changes and an isolated-channel impulse. The bypass
  test already selects zero mix, so it cannot distinguish active from bypass.
- Reset clears phase, held/filter memories, RNG progress and ramp activity;
  next targets snap. Tests reset fresh instances or inspect dry/meter state,
  not wet replay after priming. `set_seed` alone does not reset phase.
  Compatible whole-processor swaps (`rizz-engine/src/render.rs:545`) carry
  the state and meter writer. Verify uninterrupted output and live meter
  reader across a swap at integration. Ordinary factories seed zero; the
  integrator must supply stable track seeds and verify reopen. Parameter
  block conversion alone is not project persistence evidence.
- No apparent RT blocker: sizes capped to both slices, fixed arrays,
  descriptor-clamped finite controls, shifts 0–23, positive sample rate,
  minimum one-frame interval, atomic meter, no visible allocation/free,
  lock, logging or I/O in reset/process. Guard wraps populated partitions,
  resets, disabled bypass and selected edge calls. Per-frame exponential
  cost is unmeasured. One-bit signed mid-tread gives only −1 and 0;
  document the DC bias and pin this endpoint if intentional.

## Evidence and limits

Read AGENTS, SPEC §§0.2/2/3/4.1/10.5, STATUS, packet, implementation and
relevant helpers. `git show --stat --oneline HEAD` showed only crush.rs;
`git diff --check 86a3a49 8d99283` exited 0. `grep -vE 'Checking|Compiling'
/tmp/opencode/nl1-8894eaf/T-256.log` showed **builder** results: 6 passed,
0 failed, 106 filtered, dev profile finished, four unused workspace
dependency warnings per phase. No red-first evidence in that log.
Independent arithmetic check (not compiled Rust):

```sh
python3 -B -c 'import math; a=math.exp(-2*math.pi*2700/48000); print([(f,20*math.log10((1-a)/math.sqrt(1+a*a-2*a*math.cos(2*math.pi*f/48000)))) for f in (500,3000,11000)]); print([x+(.5-x)*1.0 for x in (.5,1e30)])'
```

Returned the gains above and `[0.5, 0.0]`. A separate 48/7 countdown
spot check gave captures 0,7,14,21,28,35,42,48. No reviewer builds, tests,
Clippy, gate or audio renders per review scope. No CR or dependency request.
I did not access forbidden sources (§0.2).
