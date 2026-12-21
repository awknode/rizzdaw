# T-245 independent Linux review — request changes

Reviewed `59a31e4..19c0bda` against M0 source conventions and SPEC §4.1.
`git diff --check 59a31e4..19c0bda` exited 0. Static inspection and inline
Python numerical probes only. The 31 tests and Clippy are builder reports;
this review did not run Cargo or execute Rust.

## Finding: maximum swing can miss the exact odd start

In `motion/steps.rs`, `steps` widens the already rounded f32 swing before
computing `odd_start`. Python `480 * (1 + ctypes.c_float(.6).value)` gives
768.0000114440918. With `pair(0.0)`, division 480 and swing 60%, both tick
768 and tick −192 have remainder 768. The comparison selects −1 instead
of +1. At 48 kHz and 120 BPM, tick 768 is exactly sample 19200, so the
transition is one sample late. The existing 50% test uses an exactly
representable fraction. Enforce the 0.6 cap in f64 and test just before
and exactly at both boundaries. Check other decimal swing settings too.

## Other checks

- Floor-based pairs keep even starts fixed. Euclidean table indexing handles
  negative steps; probability uses strict comparison on the absolute draw.
  Glide uses the final fraction of each swung interval and targets the next
  effective value, including zero on misses.
- Random floors signed phase, holds or interpolates with `t²(3−2t)`. Wrapping
  SplitMix64 and top-24-bit scaling match M0. Independent Python reference
  for seed `0x123456789abcdef0`, indices −2, −1, 0: `380a35`, `9629f5`,
  `161922` (hex). Pin these and a quarter-phase weight of 5/32 in tests;
  midpoint alone cannot distinguish smoothstep from linear interpolation.
  UUID/slot seed construction is upstream of `Position`.
- Separate persistent V2 band sections precede stereo absolute max and dB
  gain. Resonance gives damping 1; center is capped at 0.45 times rate and
  V2 also limits to 20 kHz. Keep both channel histories and envelope together.
  Nonfinite inputs are silenced and tiny states flushed.
- With L = 10^(−3/20), per-frame residuals are (1−L)^(1/N) on attack and
  L^(1/N) on release. Python f32-rounded recurrence crossed at 481/4800
  frames for 10/100 ms at 48 kHz and 96002/383903 for 500/2000 ms at
  192 kHz, within 5%.
- No allocation, frees, locks, I/O or unbounded iteration found in sample
  paths. Empty tables and zero divisions are guarded. All three sources
  have allocation-guard tests. Focused construction allocates two boxed
  delay buffers via `Zdf::prepare`; construct and retire off the callback.

## Follow-up `6201757..be4bb0f` — request changes

`git diff --check 6201757..be4bb0f` exited 0. Static review and Python
f32-to-f64 probe only; no builds. **Closed:** 60% now starts exactly at
768 and −192 for division 480, with adjacent-tick and glide regressions.
The seeded counter and quarter-weight fixtures match the references above.
Follower docs correctly require off-RT construction and retirement. `push`
does not replace or free buffers; engine plan retirement remains an integration check.

**Open:** probing 54–60% across cycles −1, 0, 1 against integer hundredths
revealed cancellation at negative ticks. At 59%, `-960 + (480 + 480*0.59)`
is −196.79999999999995, later than −196.8 (sample −4920 at 48 kHz,
120 BPM). The previous step still wins at that sample. At 54% the same
occurs at −220.8. The new negative test derives its expected tick by
subtracting the pair from the positive tick, reproducing the rounding.
Use independently rounded signed boundaries and their predecessors;
compute the signed boundary in scaled integer units before dividing once.

## Follow-up `3e36ce1..1a3828f` — approve

Closed the signed timing finding. Adding whole ticks to the signed origin
before the fractional remainder avoids cancellation. The scaled delay is
bounded by `u32::MAX * 6_000_000`, safely within u64. The corrected 58%
fixture is stricter: Python confirmed `758.4 - 960` equals `nextafter(-201.6,
-inf)` (−201.60000000000002). That predecessor must still select the even
step; the independently rounded −201.6 must select the odd one.

The new sample-based Rust fixture checks all integer percentages at division
480 across six cycles. An independent Python probe compared the revised
arithmetic to `float(Fraction(division * (200*cycle + 100 + percent), 100))`
and its predecessor across all 21 grid divisions, 0–60%, cycles −10⁹, −2,
−1, 0, 1, 10⁹. All 15,372 comparisons agreed, including 54% and 59%.
`git diff --check 3e36ce1..1a3828f` exited 0. Rust tests left to the lead.
