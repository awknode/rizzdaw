# T-248 · V6 independent Linux review

Reviewed `ed2b90bb6aa8819de59c40df408db0818aeec658` on `task/T-248-nl-v6`.
**Verdict: request changes.** One reproducible FM gain blocker. Resolve the
oscillator-2 source interpretation before acceptance. References below are to
`crates/rizz-dsp/src/forge/osc_extras.rs` at the reviewed commit.

## Blocker: legal non-through-zero ratios amplify the entire FM signal

Lines 220–230 cap the index to `abs(fc/fm)` in f64, so even integer knob
settings can hit a zero of J0. Lines 136–154 divide two nearly vanishing
estimates of J0 to normalize every sideband. With index 10, through-zero off,
ring 0, `fm=1/1024`, `fc=8.653727912911013/1024`, all computed sidebands fit
below Nyquist. The recurrence gives **J1 = 34.73185**, impossible for a unit
sine (correct value about 0.27145). The ±300 output guard cannot prevent this
gain spike. This is numerical evidence from a translation, not a Rust render.

Reviewer command `python3 -B -` with this stdin (exit 0):

```python
import math
for x in [2.404825557695773,5.520078110286311,8.653727912911013]:
 fm=1/1024; fc=fm*x
 a,b=0.,1.
 for k in range(math.ceil(x)+24,0,-1): a,b=b,2*k/x*b-a
 j=t=1.
 for k in range(1,33):
  t*=-(x*.5)**2/(k*k);j+=t
 print(fc,fm,x,j,b,'J1',a*(j/b) if b else None)
```

J1 values in order: `0.9111483612815864`, `-14.747928300093406`,
`34.731847371048914`. Normalize the backward sequence with the identity
`J0 + 2*(J2 + J4 + …) = 1` rather than a single coefficient. Add low-rate
sample comparisons against `sin(2πfc·i + x sin(2πfm·i))` at and around these
ratios, with the cap active. The existing extreme test at ±0.5 caps at 1.

## FM semantics and alias evidence

- The signed lower sidebands and strict Nyquist cutoff implement sine FM for
  stationary steps and index. The uncapped phase derivative can reverse;
  the cap prevents that for positive steady rates. Lines 417–457 compare
  through-zero against an independent low-rate waveform, but only check that
  disabling it changes the result. Varying index adds a phase derivative term:
  the static cap alone does not guarantee forward motion under automation.
- Lines 255–295: only oscillator 2's base step drives the independent seeded
  sine modulator. Its table, phase randomization, warp and unison do not drive
  FM. The test even uses silent tables. If V6 requires the actual oscillator 2
  signal, this fails that requirement; otherwise document the sine-only tap.
  Crossing index zero switches from table 1 to an unrelated seeded mono sine,
  risking clicks even for a sine table with randomization off.
- Lines 374–414 meet the narrow V1-style **−80 dBc per off-grid bin** gate:
  4,800 samples, coherent 10 Hz bins at 48 kHz, index 3, 111 points at 1:1
  through-zero and 27 at 4:1 capped mode (cap inactive), peak >500. Both
  reach 10 kHz carrier. At k=1000, the 1:1 upper order 2 would fold from
  bin 3000 to 1800, which is checked. This is a meaningful alias test, not
  proof of correct sideband levels: DC and all multiples of k are excluded,
  folds can coincide with those bins, and a plain carrier can pass this FFT
  test alone. Add non-integer ratios and compare retained complex bins to an
  independently low-passed reference, including a seeded reset. No measured
  worst-bin margin in the log. Ring multiplication is outside this guarantee.

## Other findings

- Reset restores both V1 oscillators, phases, signed-tick/key seed, counter
  and noise histories. Per-sample state and wrapping streams have no block
  input. Guarded 8,192-frame comparisons cover 64/256/480/512/4096 including
  tails, with absolute-index control changes. `PartialEq` ignores signed zero;
  use `to_bits` for strict bit identity. Repeat-reset test uses white only;
  no engine seek/chase proof. Replay from note origin must include histories.
- RT inspection: fixed storage, bounded recurrence (limit ≤26, start ≤34,
  41 slots), bounded channel indices, borrowed tables, no apparent allocation,
  free, lock, I/O or panic path in reset/next. Guard exercises all shapes.
  Per-sample recurrence plus both table reads needs later performance measurement.
  Nonfinite steps return silence without advancing state; invalid amounts
  become zero, finite extremes clamp, outputs sanitize. Tests inject bad first
  step only; add second-step and post-error continuation checks. Finite output
  alone does not catch the blocker.
- Ring correctly blends dry and per-channel product, preserving oscillator 2;
  endpoints tested, intermediate value only exercised. Sub rates are half and
  quarter, with crossings and shape checks. White uses distinct channel streams,
  pink stable one-poles, crackle sparse signed impulses with decay. Tests check
  bounds, relative high-frequency energy and sparsity, not a pink spectral slope.
  `noise_filtered` forwards routing metadata; downstream routing unverified.

## Verification and handoff

Read AGENTS, SPEC §§0.2, 2, 3, 4.1, 10.5, STATUS, packet, relevant Forge
design and V1 source. `git show --stat -1` confirmed the single implementation
file; `git status -sb` initially clean; `git diff --check ed2b90b^ ed2b90b`
exited 0. Search helper failed extracting ripgrep; used shell grep instead.
Builder evidence only: `/tmp/opencode/nl1-8894eaf/T-248.log` lines 77–88,
150–157 report five tests passed, zero failed, 104 filtered, dev check
finished, `EXIT:0` (workspace dependency warnings). No reviewer builds,
tests, lint, Windows gate or performance runs per review scope. No contract
or dependency requests. Next: repair normalization, clarify FM source, rerun
packet verification and re-review. I did not access forbidden sources (§0.2).

## Independent static re-review · ef4d9d6

**Accept the corrected sine FM kernel.** Miller normalization now uses
`J0 + 2*(J2 + J4 + …) = 1`; `cur` is order k when the even terms are
added. No division by a vanishing carrier remains. The direct phase oracle
includes the first three J0 roots and ±1e−12 neighbors. Even order 26 at
the test's upper retained sideband is only (3+26)/128 cycles/sample, so
comparison to an unfiltered sine is meaningful. Fixed storage and bounded
recurrence; no new RT issue observed.

Scope: positive index selects a dedicated sine at oscillator 2's **pitch**;
wavetable changes affect ring, not the FM modulator. This is now explicit.
Lead should retain this distinction in control descriptions. `nl1-audio-a0e19bafc6.log`
records six V6 passes including the index-3 alias gate; the subsequent
`nl1-modulation-7d65a22337.log` records clean DSP/engine Clippy. No rerun
or host integration assessment by this reviewer.
