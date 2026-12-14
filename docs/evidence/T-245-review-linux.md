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
