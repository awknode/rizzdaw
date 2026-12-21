# T-252 · M7 independent Linux review

**Request changes** on `8491449f1b2cbc19e25d4f21bda678519893367f`. Static review only. The following are hand-derived counterexamples, not executed tests. Line references are in `crates/rizz-dsp/src/motion/rate_pattern.rs`.

## Blocking findings

1. **A hold can freeze the wrong waveform value for its entire duration** (61–79, 163–174, 232–249). At unity fine and zero offset, use reset steps `(length 1/4, rate dotted 1/4)`, `(1/4, 1/4)`, then hold. The second step ends at exactly one cycle. Subtracting rounded prefixes `(2/3 + 1) - 2/3` gives `0.9999999999999999` in binary64. At tick 1920 and throughout hold, the cycle is 0 instead of 1 and bipolar square is −1 instead of +1. Continuous mode also fails: six 1/16T lengths at 1/4 rate then hold sum six rounded `160/960` increments to just below 1 at tick 960. Hold bypasses edge snapping. Derive reset hold directly from the preceding running division pair and retain exact rational cycle sums through continuous boundary selection. Test both modes, consecutive holds, signed wraps and the actual V4 output.
2. **Waveform Steps transitions are late** (178–185; `motion/lfo.rs` pattern branch and `step_value_fraction`). With a one-beat step at 1/4 rate, three distinct zero-glide waveform entries, unity fine and zero offset, entry 1 starts at tick 320. At 140 BPM/48 kHz that means frame 6857 per `docs/forge-design.md` (V4 grid). Its inverse tick is 319.9933…, so M7 returns a fraction below 1/3. V4 trusts the supplied phase and still selects entry 0, unlike its unpatterned grid path. Resolve internal Steps boundaries against absolute frames, preserving the selected fraction across cycle splitting. Compare frames 6856/6857 with and without the pattern, including nonzero cycle and signed-origin cases.

## Other checks and limits

- The gate periods 960/480/320/240 yield 1/2/3/4 cycles per beat. At tick 2000 the third step is 80/320 through its cycle (reset 0, continuous 3). Absolute lookup has no seek history. Floor-based signed wrapping and the integer half-away frame comparison agree with §3.1 at ordinary grid positions. Extreme finite inputs are bounded, not necessarily phase-accurate beyond binary64 tick precision.
- `new` defaults to reset; `compile` accepts 1–32 steps. First reset hold uses initial phase. Note/free anchors and fine/offset agree with V4; callers must keep fine fixed and pass the result via `Clock.pattern`. No new shared contracts or dependencies. Fixed arrays, private validated count, positive divisions, bounded scans and checked wide products: no apparent callback allocation, lock, I/O or reachable panic. Guard coverage is narrower than all shapes.
- Lines 410–423 subtract resolver outputs, not A3 detector readings. The tick-2000 check is a direct query/requery, not a sequential rendered comparison. Partition tests cover all five block sizes but only about 191 ticks at 48 kHz, not a full loop. Require actual A3 ±3% and sequential/seek parity at integration; persistence and dispatch are outside this lease.

## Evidence

Read AGENTS, SPEC §§0.2/2/3/4.1/10.5, STATUS, the task packet, relevant design sections, module and V4/division code. `git show --stat -1` showed only the owned source file; `git diff --check 58cfd6a 8491449` exited 0. `cat /tmp/opencode/nl1-8894eaf/T-252.log` showed five filtered M7 tests passed (132 filtered out), subsequent dev check finished, four unused workspace dependency warnings and `EXIT:0`. Builder evidence only. No reviewer builds, tests, Clippy, format or platform gates; static-only assignment.

I did not access forbidden sources (§0.2).

## Re-review · `543cd2c` — approve both fixes

Both blockers are closed. Integer phase units preserve the reset and continuous hold endpoints across signed loops. Steps now selects the new entry at frame 6857 and retains its fraction independently of the cycle. Static inspection found no new RT or API blocker. `git diff --check 0c0b3e7 543cd2c` passed. Builder `T-252-fix.log` reports eight tests passed, including both regressions and sequential/seek parity, and a completed dev check. No reviewer builds or tests. A3 remains lead-owned.
