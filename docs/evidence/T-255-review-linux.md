# T-255 · X2 Shaper · independent Astra review (Linux)

**Request changes** on `cfcc675..f629628` (`crates/rizz-dsp/src/shaper.rs`
only). The six logged passes miss a failing alias case, a channel mute that
persists until reset and a gain dip on interrupted mode changes.

## Blocking findings

1. **J4 is not exercised** (424–472). [J4](../next-level/acceptance.md#j4--make-it-pump-make-it-scream-nl2)
   requires a sweep to 18 kHz at 48 kHz with alias energy ≤ −70 dBFS. This
   test takes the largest of eight folded odd bins at just 17 kHz. It neither
   sums their power nor encounters the outer FIR transition near Nyquist.
   At 8.1 kHz, Fold's third harmonic at 24.3 kHz sees an amplitude response
   of 0.31947 and folds to **23.7 kHz at −30.18 dBFS**. Add a guarded sweep
   with a power metric and a positive control, retaining the threshold. Also
   verify Fold raises in-band harmonics 3–7; the 1× alias check cannot show it.
2. **Rectify can corrupt filter state** (217–230, 322–326). With full or
   positive half rectification, +6 dB drive and one `f32::MAX` sample, 1×
   stores `+Inf`. At frame 120 even the default 4× selection computes
   `0 * Inf = NaN`; `hp_y` then stays NaN and the final fallback mutes that
   channel, including dry, until reset. Separately, 1× full, 0 dB drive,
   100% wet, +12 dB output and `MAX/2` produce finite `f64` ≈ 1.988 × MAX
   that narrows to `f32::INFINITY`. Guard narrowing before storage and after
   gain. Verify finite output **and recovery** beyond the delays. Lines
   565–588 run only six Fold frames before reset and check only the replay.
3. **Interrupted fades lose unity** (276–278, 311–320; `smoother.rs:56–68`).
   At 48 kHz, start settled at 1×, select 2× for 120 frames, then 4× for
   120. Weights go from `(0.5,0.5,0)` to `(0,0.25,0.5)`: the first ramp
   keeps its old deadline because its target is still zero. Identical paths
   lose 2.50 dB before the HP. Restart all weights together from the current
   blend on each selection change. Test live parameter writes; engine lanes
   currently exclude discrete choices (`automation.rs:225`).

## State and coverage

- The seven choices cover the six families. All 63 reference values agree
  with the documented formulas (max error `4.52e-10`). Stair's row equals
  Hard's: add off-grid ±0.2 → ±0.25. The 10 Hz pole and 20 ms continuous
  ramps are present. The biased DC test checks only the last 100 ms at 1×.
- **Silence transient:** zeroed histories plus Asymmetric bias +1 inject a
  step on reset or a direct switch from Soft on silence (132, 197–230, 303).
  At 48 kHz, unity output, fully wet, predicted peaks after reset are 0.761
  at frame 120 (1×) and 0.824 at frame 61 (4×). Account for the zero-input
  offset and test silent starts and curve changes. Flush the HP tail: with
  gradual underflow a unity 1× Hard impulse leaves `hp_y` stuck near
  `-1.89e-321` after 11.65 s.
- Independent stereo histories stay warm; dry/1×/2×/4× delays are
  120/120/(80+40)/120. Reset clears filters, delays and ramps. No apparent
  allocation, free, lock, I/O or panic path in process/reset. Audio peaks
  align, but current drive/bias/curve act on input centred 0/40/60 frames
  earlier respectively across modes; check control timing during switches.
- Guarded 44.1 kHz Fold renders (501–531) compare only left bits at
  64/256/480/512 against 4096, resetting before each fixed mode. Bias is
  inactive there. Compare both channels across identical timed ramps, rapid
  switches and reset/replay. The bypass assertion checks only left peak
  position; add delayed dry nulls for bypass and zero mix. `ParamBlock`
  recall is not project reopening; CR-016 dispatch remains integrator work.

## Evidence boundary

`git diff --check cfcc675 f629628` exited 0. Independent `python3 -B -`
stdin calculations above are models, not Rust executions. For aliasing I
mirrored `oversample.rs` ODD taps around unity, used periodic zero-insertion
and FIR interpolation twice, shaped, then filtered at half gain and decimated
twice. With the test settings (0.5 peak, +6 dB, 4×), 100 Hz steps from 100
to 18,000 Hz, one coherent period each, I applied the 10 Hz HP response to
DFT bins and summed one-sided power excluding DC, Nyquist and integer
multiples of the input. Equal-weight mean residual power: **Fold −51.42,
Soft −59.52 dBFS**; worst tone 8.1 kHz for both.

Builder `/tmp/opencode/nl1-8894eaf/T-255.log`: six passed, zero failed,
106 filtered; Clippy finished, four unused workspace dependency warnings,
`EXIT:0`. No builds, Rust tests or integration gates rerun per assignment.
I did not access forbidden sources (§0.2).

## Independent re-review · `0256877..faccebb`

**Approve X2 at `faccebb` for integration.** All three blockers above are
resolved for the packet cases. Only `shaper.rs` changed. `bf97494` adds
regressions before the fix; I did not verify a red run.

### Independent numerical checks

`python3 -B -` (NumPy, stdin, no Rust execution) compared the 63 literals
against the documented formulas: maximum error `4.516e-10`. The additional
±0.2 cases now distinguish Stair from Hard. At 1× the offset-corrected
Asymmetric step at frame 120 should be 0.15381842; over 1200 samples at
48 kHz its amplitude ratio is exp(−π/2), as tested in all modes.

For J4 I used periodic zero insertion, full symmetric windowed-sinc
convolutions rather than the split phase loops, an analytic HP frequency
response and direct one-sided FFT power summation outside DC and integer
harmonics. Same 180 tones (100 Hz steps to 18 kHz), 48 kHz, 0.5 peak,
+6 dB. Model results before output narrowing:

| Path | Worst residual dBFS | At 8.1 kHz |
|---|---:|---:|
| Fold 1× control | −20.26 | −20.26 |
| Fold 4× | −127.48 | −144.82 |
| Soft 4× | −114.37 | −152.48 |

Fold 4× at 1 kHz gives H3/H5/H7 powers `0.009399`, `9.84e-6`, `2.22e-9`.
The Rust test (436–493) instead cancels the HP startup across two settled
periods, subtracts legal projections from total power, checks fundamental
presence and gates the worst channel/tone at −70 dBFS. This covers the
former transition failure. Aliases coinciding with legal bins are invisible;
the result does not generalize to arbitrary drives, curves or 2×.

### Transfer, recovery and RT

- The integer centre is `3 + 4 × 80 = 323` after 40 input frames. All modes
  share that timeline. Restarting all three weights together yields
  `(0.25, 0.25, 0.5)` at the old failure point. The nonlinear fade test
  uses processor outputs as bases, so it checks blending, not independent
  path accuracy. The linear decay test supplies an independent reference.
- Offset subtraction preserves silent starts and switches. Wide histories,
  finite input handling and clamping before narrowing prevent the old
  permanent Rectify mute. The DC guard is not a general spike limiter:
  at 1× full Rectify, unity gains, a finite `2^63` impulse still enters
  the estimator (223) and leaves about `−6.17e15` after 512 more samples.
  This is finite normal pole decay, unlike the prior poisoned state.
- FIR indices stay within 0–320 and 3–643. No apparent callback allocation,
  free, lock, I/O or panic. Guarded stereo replay now includes timed edits,
  a boxed instance swap and all five partitions; delayed dry nulls cover
  both bypass and zero mix. The swap is not an engine integration test.
  Profile before broad deployment: even 1× rotates both histories and
  evaluates all phases. Dispatch, PDC and project reopening remain lead work.

`git diff --check 0256877 faccebb` exited 0. Builder evidence only:
`/tmp/opencode/nl1-8894eaf/T-255-fix.log` records 14 passed, 0 failed,
106 filtered, a finished dev check and four unused workspace dependencies.
No printed residuals or explicit exit marker. Static assignment: no builds,
tests, Clippy or platform gates rerun. I did not access forbidden sources (§0.2).
