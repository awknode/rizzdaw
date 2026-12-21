# T-242 A2 independent Linux review · a16baf0..f9e6866

**Request changes — grid alignment uses a sixteenth-note grid instead of the beat grid.**

## Blocking finding

`crates/rizz-engine/src/analysis/rhythm.rs:335–349` computes
`let beat = 60. * f64::from(rate) / bpm; let quarter = beat / 4.;` and tests
onsets against multiples of `quarter` within 30 ms. A1 defines grid alignment as
the fraction of onsets within 30 ms of a **quarter beat** (`listen-design.md:109`,
and `a-agent.md` calls it beat-grid alignment); the quarter-note beat spacing is
`beat = 60 F / BPM`, not `beat / 4`. Dividing by four turns the metric into a
sixteenth-note grid.

At 44.1 kHz the ±30 ms tolerance is 1323 samples. Code spacing at 140 BPM is
4725 samples, so 56% of the timeline counts as aligned (80% at 200 BPM) versus
14%/20% for the beat grid. A 16th-note onset 107.14 ms after a beat at 140 BPM
is accepted by this code with distance 0, although it is 107 ms from the nearest
quarter-note beat. No existing test asserts `grid_alignment_ratio`; add beat-on
and 16th-offbeat cases at 140 BPM.

## Remaining review

- Spectral frame grid, periodic Hann scaling, one-sided power, band edges and
  floors match A1. Centroid/rolloff exclude DC and include Nyquist; flux uses
  ungated positive-bin sqrt differences and is selection-local. Tilt averages
  linear bin powers, fits 100–10000 Hz inclusive and requires two bins.
- Public frame spectra zero outside the selection. Event analysis reads real
  source audio both sides and zero-pads only outside the source; the 35-frame
  shoulder covers ±4 merge, ±10 all-candidate suppression, ±20 threshold and
  the preceding spectrum, with edges clipped and outside neighbours zero.
- Snare [1500,6000) and kick [35,120) fluxes are computed within the band and
  gated before candidates/threshold; spectra stay ungated. Peak conditions,
  median + 3·MAD + 0.05, lower-BPM ties, merge order and selection emission
  match A1. High-rate sub/kicks become null with no kick bins.
- Tempo smoothing, fractional-lag zero-extended interpolation, total-energy
  normalization, grid bias and the <3-hit/zero-score nulls match A1. Half-time
  beat-3 detection, denominator null and per-complete-bar `snare_on_three` match.
- `Report` exposes both `kicks` and `kick_samples`; this is a harmless redundant
  alias, not a schema producer by itself.

## Checks actually run

- `git diff --check a30324b..f9e6866` → clean (exit 0).
- `rustfmt --edition 2024 --check crates/rizz-engine/src/analysis/spectral.rs crates/rizz-engine/src/analysis/rhythm.rs` → clean (exit 0).
- Independent `python3 -B -` static probes → `frame_bounds` and `bin_range`
  agreed with exact centre-frequency membership across 8–384 kHz sample rates
  and small selections; alignment geometry above reproduced numerically.
- Did not run Cargo tests, clippy or builds (review scope forbids builds). Read
  builder logs only: `/tmp/opencode/nl1-8894eaf/T-242.log` reports 7 passed;
  `T-242-kick.log` reports 1 passed. Those were not independently re-executed.

I did not access forbidden sources (§0.2).

## Astra independent re-review · a30324b..72c2a71

**Request changes — round absolute beat samples before applying the inclusive
30 ms test.** The sixteenth-note spacing finding is resolved. The corrected
grid stays anchored at zero across cuts, and the new 140 BPM tests cover
integer beat positions. But `rhythm.rs:187–207` compares both summary ratios
against fractional `k * beat`, while `bar_flags` uses the rounded absolute
tick conversion required by SPEC §3.1 and `5ec7b4a:docs/listen-design.md`.

Regression fixture: 100,000 mono samples at 44,100 Hz, all zero except a unit
impulse at sample 49,360, full selection, 112.15 BPM. Frame 219 sees no
impulse (offset 1070); frame 220 at 48,510 sees offset 850. Its snare power
is `209 * 2 * w[1874]^2 / (2048 * 768) ≈ 1.286e−6`, about 20.4% of positive
power. Both broadband and snare flux reach 1, giving a single flagged hit.
Tick 1920 falls at 47,186.803388… → 47,187. Distance is **1323 samples**,
exactly 30 ms. Both ratios should be 1; the fractional comparison predicts
0 for both despite `snare_on_three == [true]`. Share `ticks_to_sample` for
the nearest beat and compare integer distances (`1000 * delta <= 30 * rate`)
across all three metrics. Add this fractional-position regression.

Separate API hardening: `spectral.rs:186` accepts any positive finite BPM.
At `1e30`, even saturated ticks round to sample zero, so the `bar_flags`
loop at `rhythm.rs:226` cannot advance past the start. Match the CLI/schema
20..=999 guard at the engine entry point. The CLI already excludes this case.

No other blocking DSP finding. Rechecked the periodic Hann, one-sided RMS
normalization, positive-bin summaries and tilt, half-open frame membership,
and distinct selection-local A3 histories. The 35-frame event shoulders
cover prior spectrum, threshold, all-candidate suppression and merge before
emission. Band gates preserve prior spectra. A4 can use absolute master kick
centres (null when unavailable) and recompute selected-tap dip powers with
real shoulders; public low-mid dB frames would be wrong at cuts.

Checks: `git diff --check a30324b..72c2a71` → exit 0. `python3 -B -` numeric
probes reproduced the boundary and impulse power above, not Rust execution.
Builder log `/tmp/opencode/nl1-8894eaf/T-242-grid.log` reports 8 passed,
including the grid test. No independent builds or tests per review scope.
I did not access forbidden sources (§0.2).

## Astra follow-up · 8f0a933

**Approve.** Both findings from `91ff50a` are resolved. `grid_ratios` checks
adjacent absolute 960-tick beats via `ConstantTempoMap`. It shares the
inclusive integer sample tolerance with `bar_flags`. The new impulse test
checks both ratios and bar coverage on either side of the boundary.
`TempoBpm::new` rejects nonfinite and out-of-range values before analysis,
including selections without frame centres. Bar iteration is bounded.
No changes to the reviewed spectral, gating or A3/A4 event paths.

`git diff --check a30324b..8f0a933` → exit 0. Independent `python3 -B -`
rational arithmetic confirmed distances from sample 48,510 at 44.1 kHz:
112.15 BPM → 1323 (included); 112.152 BPM → 1324 (excluded). Rust tests
reviewed statically only; no Cargo runs per scope.
