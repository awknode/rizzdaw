# T-253 · A4 independent Flash review · 9549c7b..e3b8772

**Verdict: changes requested before integration.** Static review plus independent
Python/numpy probes only; no builds, tests, network, pushes or nested agents run
by the reviewer. Reviewed HEAD `e3b8772010b61c0ba4d5e5224241d06c659c6f63`
(`task/T-253-nl-a4`), clean status. `git diff --check 9549c7b..e3b8772` exited 0.
Builder log `/tmp/opencode/nl1-8894eaf/T-253.log`: 6 tests passed, clippy exited 0.

## Findings

1. **Medium — sub polarity omits positive bins below 20 Hz**
   (`crates/rizz-engine/src/analysis/lowend.rs:209`). A4 requires separate
   L/R transforms **below 120 Hz excluding DC**, but `bin_range(rate, 20., 120.)`
   additionally drops all positive bins with centre <20 Hz. This affects every
   supported rate below 40,960 Hz: at 8 kHz it uses bins 6–30 (23.4–117.2 Hz)
   instead of spec bins 1–30 (3.9–117.2 Hz); 32 kHz loses bin 1 (15.625 Hz).
   Independent probe, 8 kHz, L = 0.5 sin(2π10t) + 0.5 sin(2π70t),
   R = −0.5 sin(2π10t) + 0.5 sin(2π70t), 1 s selection: spec bins 1–30 give
   correlation +0.0004 and side/mid 0.9996; code's bins 6–30 give +0.9989 and
   0.0238. Use `bin_range(rate, 0., 120.)` (`bin_range` still starts at k=1,
   excluding DC) and add a low-rate polarity test. The F ≥ 245760 empty-bin
   condition is unchanged.

2. **Medium — chroma uses a 4× zero-padded bin grid, not the shared 2048-bin
   spectrum** (`crates/rizz-engine/src/analysis/key.rs:16-17, 140, 169`). A4's
   chroma inherits the A2 2048-sample Hann frame/bin grid, takes local power
   maxima on that grid, then parabolically refines three log powers. With
   `PAD = N * 4` the maxima, parabolic offsets and accumulated amplitudes are
   selected on 8192-point bins. Independent one-frame probe, unit-amplitude
   440 Hz sine: the 2048-bin grid has one local maximum (refined 440.2 Hz,
   accumulated magnitude ≈0.511), while the padded grid exposes 86 local maxima
   including Hann sidelobe peaks with total chroma amplitude ≈0.627; low-voiced
   chords also change chroma/key. Use the N-point spectrum for chroma rather than
   the oversampled FFT, and assert chroma values or bin peak counts in tests.

## Checks that appear correct

- Polarity weights/normalization, mono duplication, anti-phase −1 and zero
  denominator nulls; missing-sub early return gives null ratios, kicks and dip
  at F ≥ 245760; supported `Some(&[])` stays `Some([])` with null summary.
- Sidechain dip uses the real source for shoulders (`0..mono.len()`), 120–500
  Hz band, pre i−10…i−1, post i…i+12, real-audio window-edge rejection and
  pre-power floor; A2 kick-sample-to-frame inversion matched exactly across
  sampled rates. Eight-kick/shoulder semantics align with the oracle.
- Crest (`lowend.rs:54`) matches peak dBFS − RMS dBFS and silence null. Profile
  constants match published Krumhansl–Kessler major/minor values; rotation and
  flat/empty null handling are sound.

Clean-room attestation: I did not access forbidden sources (§0.2).

## Independent re-review · 08fddc80a5b34994a61e47cedc0d710918a2cc31

**Verdict: both original findings resolved. Accept the blended-peak rule
subject to lead approval and documentation in A1.** The written interpolation
rule and executable A-minor expectation conflict. No low-end blocker.

* `key.rs` now uses A2's periodic Hann and 2048-point FFT. Independent
  `python3 -`/NumPy calculations on the design's eight-beat PCM16 triads
  (44.1 kHz, 686 frames) gave C major under either rule. For MIDI 57/60/64,
  literal refinement gave C/B magnitudes 1.851/16.029 and A **major**
  (Pearson 0.83356). Keeping the bin pitch when a stronger bin lies within
  two bins gave 17.878/0.001 and A **minor** (0.81976). This changes pitch
  assignment, not the peak grid or weights. It applies to any stronger
  neighbor at distance two, not just another detected peak. Specify that
  exception in `listen-design.md` before claiming literal conformance.
* `lowend.rs` now includes every positive bin below 120 Hz. Recomputing
  the 8 kHz probe above with bins 1–30 gave correlation 0.000422 and
  side/mid 0.999578. Static inspection confirms no bins from 245760 Hz
  upward (null ratios, hits and summary); supported silence with `Some(&[])`
  preserves `[]` and null ratios/summary. Incomplete real-source windows
  and pre-power ≤1e−12 retain hits with null dips, excluded from the median.
* Independent PCM16 `pump(.5)` gated kick-flux maxima at frames 43, 128,
  214, 300, 385, 471, 557, 643 were within 157 samples of nominal. Using
  bins 6–23 and the specified −10…−1 mean and 0…12 minimum yielded dips
  5.875, 5.949, 5.931, 5.897, 5.957, 5.941, 5.918, 5.875 dB; median
  5.925 dB. All meet the design's ±5 ms and ±0.5 dB limits, though the
  Rust timing assertion allows ±10 ms.
* Minor edge case in `key::estimate`: `[0.1; 12]` can produce a nonzero
  variance because the sequential mean rounds to 0.09999999999999999.
  Explicit equality before centering would guarantee null for flat input;
  the existing `[5.; 12]` test only covers an exactly representable mean.

`git diff --check e3b8772..08fddc8` exited 0. Builder evidence only:
`/tmp/opencode/nl1-8894eaf/T-253-fix.log` records 9 passed, 0 failed,
85 filtered, then a finished dev profile with four unused workspace
dependency warnings. No reviewer Cargo, CLI or Windows verification.
I did not access forbidden sources (§0.2).
