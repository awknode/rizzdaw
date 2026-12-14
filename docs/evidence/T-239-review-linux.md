# T-239 · Astra V2 Linux review · 9425809..f2f54fc

**Request changes — ladder self-oscillation exceeds ±10 cents.**

`crates/rizz-dsp/src/zdf/mod.rs:87–103` correctly solves the clipped feedback
equation: the last pole is `history + a⁴u`, so the linear solution can be
clipped once. The four prewarped poles give −180° and gain 1/4 at cutoff.
That establishes the small-signal threshold, not the pitch of the saturated
limit cycle. At maximum resonance the oscillator locks near simple fractions
of the sample rate. The three fixtures in `tests.rs:71–90` miss this.

Standalone Linux probe: `rustc --edition 2021 -O -o "$d/probe" -` importing
`#[path="crates/rizz-dsp/src/zdf/mod.rs"] mod zdf;` succeeded (unused items
warnings). `"$d/probe"` used the exact impulse, two seconds of silence,
second-second rising crossing count and peak from `ladder_sustains_in_tune_after_impulse`,
substituting these tuples. Scratch removed. Independent `python3 -B -`
recurrence probes (double and rounded f32) agreed on crossing counts.

| Rate | Cutoff Hz | Crossings | Peak | Error cents |
|---:|---:|---:|---:|---:|
| 48000 | 1000 | 1000 | 0.26962 | 0.00 |
| 48000 | 12100 | 12000 | 0.26322 | −14.37 |
| 48000 | 16100 | 16000 | 0.27140 | −10.79 |

Add both failing tuples before changing the feedback saturation or loop gain.
Retain the amplitude floor and tolerance; sweep around rate/4 and rate/3
at other supported rates. One crossing of uncertainty here is <0.15 cents.

## Remaining review

- SVF midpoint equations and updates agree with trapezoidal integration.
  At zero resonance Q=1/√2; LP/HP at cutoff give −3.01 dB per section.
  Positive damping dissipates unforced state energy at every step even when
  cutoff changes. Formants interpolate three cited bands with bounded indices.
- Drive precedes saturation. Finite clamps bound warp below Nyquist and keep
  denominators positive. Memories and outputs flush tiny/nonfinite samples.
  Comb interpolation is convex with feedback magnitude ≤0.98 before tanh.
  Delay length covers floor(rate/20)+1; valid history prevents stale reads
  after reset. Write wraps in a nonempty buffer.
- No apparent RT allocation, release, locking, I/O or panic path in process
  or reset. Prepare and drop the boxed delay off-thread. Smoothing belongs
  upstream. Guarded tests cover all modes, extreme controls, hard jumps,
  reset and five chunk sizes. The ±16 assertion matches the output clamp;
  a post-stress recovery check would better detect persistent overload.
- `git diff --check 9425809..f2f54fc` passed. No Cargo reruns per assignment;
  five passing tests reported by builder only. Engine gates deferred to lead.

I did not access forbidden sources (§0.2).
