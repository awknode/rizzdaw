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
