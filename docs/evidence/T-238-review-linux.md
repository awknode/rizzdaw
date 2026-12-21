# T-238 Astra V1 review — changes requested

Reviewed `9425809..d9236ae`, `crates/rizz-dsp/src/forge/{osc,tables}.rs`.

**Blocking: discontinuous gain under modulation** (`osc.rs:78–83,117–125`).
Randomness sets phases only at note start but controls normalization every
sample. With 16 aligned voices, zero detune/spread, blend 0.5, start random
at zero. At a sine peak change random to any positive value: the divisor
switches from 8 to 2, so the same signal jumps from 1 to 4 (+12.04 dB).
Even a 5 ms parameter ramp triggers the jump. Tiny positive detune does
likewise; returning to zero does not realign phases. Latch initial scatter
and use continuous gain compensation. Test both crossings on a held note.

**Level coverage** (`osc.rs:199–211`). The ±1 dB assertion covers all counts
but only at 880 Hz. Independently summing ideal sine energy analytically
(`python3 -B -`, finite cosine sums of pairwise sum/difference frequencies,
same 96,000 samples, stereo gains and default tuning, 16 voices) predicts
+4.56/+1.64/−1.26/+0.43 dB at 110/220/440/880 Hz respectively. These are
model predictions, not Rust measurements. Repeat the fixture at lower notes
and define a representative averaging window for correlated voices.

**Alias and warp** (`osc.rs:44–59,177–196`). Correct amplitude ratio and
≤−80 dBc per nonharmonic bin, 111 coherent pitches including 100 Hz and
10 kHz at 48 kHz. Static unwarped tones cannot distinguish aliases landing
on harmonics. All five modes are exercised but not checked against expected
phases. Add fractional sync reset and intermediate mirror checks. Mip selection
cannot suppress reset discontinuities or rates above Nyquist (e.g. 8× sync
at 4 kHz retains a 32 kHz sine folding to 16 kHz); document or mitigate.

**RT and determinism:** worker FFT and immutable Arc, bounded phase array,
borrowed playback, no apparent allocation, frees, locks, I/O or panic path.
Per-sample frame/mip interpolation follows Forge's absolute-sample rule.
Guard covers reset, modulation and seeded equality across 64/256/480/512/4096.
The infinite-step case exits before testing NaN position. No engine-level
claim. `git diff --check 9425809..d9236ae` exited 0. Builder reported five
passing tests; Cargo not rerun per review instructions.

## Recheck f2abfc6 — approved; prior blocker closed

The gain divisor now follows measured stereo versus isolated energy, not
zero crossings of detune or random. Scatter remains latched at onset. The
guarded held-note regression compares random ramps against fixed controls
for both starting values and checks adjacent samples through detune ramps
in both directions. Two scalar histories reset with the seed and update
per sample without allocation, locks, I/O or block-dependent state.

The unchanged ±1 dB assertion now spans 1–16 voices at five pitches.
Independent `python3 -B -` ideal-sine simulation (16 voices, default
controls, 96,000 samples from onset at 48 kHz, new energy recurrence)
gave −0.4001, −0.2742, −0.4260, −0.7072 and −0.4709 dB at 55, 110, 220,
440 and 880 Hz respectively. These are model results, not Rust runs.

Fractional sync reset and intermediate mirror have phase assertions; NaN
position now reaches playback. Warp alias limits are documented; the
unwarped −80 dBc test is unchanged. `git diff --check 86a9407..f2abfc6`
exited 0. Cargo excluded by review scope.
