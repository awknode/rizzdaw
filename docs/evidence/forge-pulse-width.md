# Forge DSP 03 — static Pulse Width and moving-width limits

**Keep experimental.** `f4763c1ceb7bf7aaf4bc631294a5eca3bdd485b4`, tree
`ba00f0166d84db82c3d1a29ce5855bc2e25b1b71`, based on `51573d65` without the
clock correction. The new worker API bakes fixed widths only. Select the
result with `Warp::None`. It removes DC even at amount zero. Neither consumer
selects it. Do not replace saved sounds or interpret this as approval to ship
the shared cache changes. Return to `51573d65` for the unmodified tables.

## Reproduction

Use the Rust probe at the pin above and the Python oracle beside it on this
branch, NumPy, pinned Rust 1.100.1, one job, Linux EPYC 7742 shared VPS:

```sh
CARGO_PROFILE_DEV_OPT_LEVEL=2 cargo run --locked --offline -p rizz-dsp --example forge_warp -- NEW_DIR
OPENBLAS_NUM_THREADS=1 python3 -B crates/rizz-dsp/examples/forge_pulse_reference.py NEW_DIR
cargo test --offline --locked -p rizz-dsp --lib -- forge::tables forge::osc --test-threads=1
cargo clippy --offline --locked --no-deps -p rizz-dsp --example forge_warp -- -D warnings
```

21 focused tests and Clippy passed. The oracle integrates the two half-sines
analytically, independent of Rust's sampled warp. It cross-checks legal bins
against an ideal low-pass projection at 64× for all 12 cases (coefficient
error <1e-8). Measured at 48 kHz, N=8192; bins 11, 73, 137, 293. Fold is
nonharmonic/harmonic energy in dB excluding DC; aliases landing on harmonics
escape this metric. Error is phase-aligned relative RMS after removing DC and
matching AC RMS to the analytic reference. Upper is amplitude deviation over
the upper half of legal harmonics in aggregate, **before** matching.

| 1% width, Hz | Fold legacy → baked (dB) | Error legacy → baked | Baked upper | Legal partials within 1 dB, baked |
|---:|---:|---:|---:|---:|
|64.45|−47.69 → −84.45|0.413 → 0.275%|−0.36 dB|302/372|
|427.73|−19.64 → −114.40|10.39 → 5.79%|−1.66 dB|45/56|
|802.73|−15.96 → −132.33|15.77 → 4.97%|−1.80 dB|22/29|
|1716.80|−14.20 → −146.84|19.23 → 3.45%|−1.06 dB|11/13|

Legacy retained every legal partial within 1 dB at the three upper pitches.
The baked fundamental stayed in the expected bin with <0.00001 dB error;
mean −0.623888 became effectively zero. But at 427.73 Hz the energy-weighted
centroid was 88.4% of ideal and maximum sample step was 79.1% of ideal. These
are brightness and edge proxies, not a musical verdict. At amount 0.5 (25.5%
width), 1716.80 Hz error improved only 0.737 → 0.560%; upper fell 0.34 dB.
At amount 0.875 and 802.73 Hz, improvement was only 1.649 → 1.643%. Keep the
old mode available. Further work should preserve more near-cutoff harmonics.

## Moving widths and resource limits

Full sinusoidal sweep, carrier 802.73 Hz. Compare against the varying-width
64× projection after subtracting the instantaneous analytic cycle mean. These
are total waveform errors; legitimate modulation sidebands are not aliases.

| Rate | Legacy | Nine baked amounts, linear interpolation | Ideal 2× / 4× decimation model |
|---:|---:|---:|---:|
|5.86 Hz|3.13%|5.65%|0.608 / 0.102%|
|169.92 Hz|2.97%|5.66%|0.519 / 0.069%|

Reject this interpolation grid. A 128× cross-check differed from 64× by
<0.0004%. Selective oversampling merits a bounded real-filter study, including
passband, transients, latency alignment, CPU and realistic width trajectories.
The ideal model uses exact intermediate amounts; it does not test a causal
filter or a real host's automation. No real-time performance claim.

Basic recipe, nine frames, moving position, four-note chord × five detuned
lanes, amount 0.5: legacy → baked peak 0.604 → 0.723, RMS 0.269 → 0.148,
mean −0.244 → 0.00016, stereo correlation 0.777 → 0.607. This is a material
change; preserve headroom. One observation 290 → 242 ns/voice/frame including
fixture overhead. Single-lane timings overlapped. Preparation 9.59 ms for one
sine frame, 40.75 ms for nine Basic frames. Persistent sample payload 328 KiB
per frame (2.88 MiB for nine), plus 2 MiB temporary complex cycle and FFT
workspace. Worker only. Before adoption compare legacy raw hashes and callback
timing against the parent, including cache misses and program switches; run
shared native/Plugin parity once on the proposed integration.

### Finite filter follow-up

`OPENBLAS_NUM_THREADS=1 python3 -B crates/rizz-dsp/examples/forge_pulse_decimator.py NEW_DIR`
uses SciPy `upfirdn` with float32 Kaiser FIRs, linear interpolation of the
48 kHz width knots and an analytic sine. It checks the causal impulse peak,
then compares steady-state periods with delay compensated for analysis.
These are simulations, not measurements of the Rust oscillator or callback.

| Rate | Taps | Delay (48 kHz frames) | Minimum through 20 kHz | Maximum from 28 kHz | Slow / fast sweep error |
|---|---:|---:|---:|---:|---:|
|2×|33|8|−0.586 dB|−23.7 dB|0.862 / 0.829%|
|2×|65|16|−0.001 dB|−80.8 dB|0.747 / 0.689%|
|4×|129|16|>−0.001 dB|−81.4 dB|0.474 / 0.469%|
|4×|257|32|>−0.001 dB|−87.4 dB|0.361 / 0.335%|

Prefer testing 2×/65 and 4×/129 at equal delay before considering longer
filters. The extra 16 frames for 257 taps buy only ~0.13 percentage points
on the fast sweep. At 1716.8 Hz and 1% static width, the 4×/129 model retains
upper energy to −0.10 dB but fold is −28.34 dB and error 3.84%, slightly worse
than the baked 3.45%. 2×/65 error here is 11.23%. Avoid switching techniques
mid-note without matching delay, phase and DC. Check onset and release tails,
multiframe source harmonics, real CPU and partition invariance before adoption.

### Streaming fixture

Use the same NEW_DIR that contains the coherent legacy waveforms. Prepare
the FIRs once. Tap verification used NumPy 2.4.2 and SciPy 1.15.3.

```sh
python3 -B crates/rizz-dsp/examples/forge_pulse_stream.py NEW_DIR/stream --prepare
CARGO_PROFILE_DEV_OPT_LEVEL=2 cargo run --offline --locked -p rizz-dsp --example forge_pulse_stream -- NEW_DIR/stream
OPENBLAS_NUM_THREADS=1 python3 -B crates/rizz-dsp/examples/forge_pulse_stream.py NEW_DIR/stream
```

The example calls `Osc::next` with the canonical sine frame on each substep.
Sine-specific mean removal is invalid for arbitrary frames. The worker supplies
65 or 129 float32 taps. A single lane uses 258 floats of mirrored history
(1,032 bytes) for contiguous reads. Only one symmetric dot product is required
per host frame. The first three periods warm the filter; the fourth period is
checked against the independent decimator, then against the 64× projection.

The initial negative control advanced the carrier before it had both width
knots. This shifted the width by one frame relative to the carrier and drove
fast sweep errors to 2.258% (2×) and 2.198% (4×). The observed waveforms agreed
with the corresponding deliberately skewed model within 1.6e-6 peak. The
corrected experiment waits for the second knot before advancing the oscillator.
Total delay is 17 samples (16 FIR + 1 interpolation), 0.354 ms at 48 kHz.

The aligned Rust stream agreed with the finite model within 9.54e-7 peak.
Both legacy periods matched the original probe exactly. For each mode and
sweep speed, the warmed period was bit-identical across chunks of 32, 64,
127, 256, 511, 1024 and 2048 frames. Example Clippy and rustfmt passed.

| Single sine lane | Slow error | Fast error | Slow / fast median ns per sample |
|---|---:|---:|---:|
| Legacy | 3.129% | 2.966% | 53.51 / 49.02 |
| 2×, 65 taps | 0.747% | 0.689% | 121.58 / 133.39 |
| 4×, 129 taps | 0.474% | 0.469% | 269.59 / 331.97 |

These are medians across seven chunk sizes in rotating order, including
control interpolation and filtering. Shared VPS timing varied substantially
(fast 4× range 259–567 ns). Retain 2× as the first cost-sensitive experiment;
test 4× against it. Neither is ready for consumers. Quantify time on real
unison chords and generalize the mean correction before deciding whether
delaying the instrument, reporting latency and draining the FIR are worthwhile.

### Rich source frames: static width

```sh
CARGO_PROFILE_DEV_OPT_LEVEL=2 cargo run --offline --locked -p rizz-dsp --example forge_pulse_frames -- NEW_FRAMES
OPENBLAS_NUM_THREADS=1 python3 -B crates/rizz-dsp/examples/forge_pulse_frames.py NEW_FRAMES
cargo clippy --offline --locked --no-deps -p rizz-dsp --example forge_pulse_frames -- -D warnings
```

Exported 196 arrays: Basic frames 4 and 8, Underpass Choir frame 3 and
Needle Flag frame 5 (zero-based), plus four renders per case. Each source
uses amounts 0.5/0.875/1 and bins 11/73/137/293. The 2× and 4× paths run the
actual oscillator at higher rates, followed by the finite SciPy filter above.
This comparison uses steady-state samples, with DC removed for error analysis.
The reference integrates each signed Fourier partial across both half-cycles
of the warped source before removing illegal harmonics. Dense single-period
projection agreed within 1e-6 per complex coefficient. Known sine, phase,
mean and high-harmonic controls passed, as did example rustfmt and Clippy.

| Method | Median / worst error | Median upper deviation | Median fold | Lowest error of 48 |
|---|---:|---:|---:|---:|
| Legacy | 66.74 / 163.12% | −7.36 dB | −35.76 dB | 0 |
| Static bake | 5.99 / 32.40% | −1.10 dB | −120.31 dB | 41 |
| 2× | 49.63 / 163.39% | −6.22 dB | −38.14 dB | 0 |
| 4× | 30.63 / 163.50% | −2.05 dB | −42.88 dB | 7 |

Error measures the difference of two unit-energy signals; it can exceed
100% when harmonic content or phase differs substantially. Extreme widths
are deliberately overrepresented. All seven 4× wins were at amount 0.5.
For the highest Underpass Choir note at 1% width, 4× still lost 32.04 dB
of upper energy. The carrier reader selects its source mip for the peak
50× phase slope even on the long, slow segment. Oversampling alone does
not recover the partials discarded there. The baked result lost only 0.096 dB
on this probe. Across all cases its highest sample magnitude was 1.843;
legacy reached 1.084. Budget headroom before any consumer trial.

A model varying only the harmonic limits and crossfade reproduced the
four-bands/octave median and worst error within 0.001 percentage points.
Eight, twelve and sixteen bands/octave predict median errors of 3.50%,
2.38% and 1.42%, respectively. Sixteen still predicts a 14.06% worst case
and would require 161 levels per frame if stored naively. Test a more
selective high-harmonic fade before increasing every bank's footprint.
Moving-width results above apply to the sine only.

Local `analysis.json` SHA-256:
`8ecdd8cdd400fd22919cb07a980ad1be3cf6831ea161c303a3d59b6a6d5d9eee`.

### Keeping the same 41 levels

`OPENBLAS_NUM_THREADS=1 python3 -B crates/rizz-dsp/examples/forge_pulse_grid.py NEW_FRAMES`
models 4,008 cases using the same four source frames and three widths, now
at whole MIDI notes 21–108 and 44.1/48/88.2/96 kHz. Exclude ratios ≥1024
where the 2048-point cycle itself limits bandwidth. Compare analytic complex
spectra before interpolation, using cumulative partial power. Direct vector
comparison at 285 ratios including exact cutoffs confirmed the calculation.

| Layout | Median error | 95th percentile | Maximum | 5th percentile AC gain |
|---|---:|---:|---:|---:|
| Quarter-octave | 4.058% | 25.664% | 48.477% | −0.438 dB |
| Exact 1–16, geometric above, full fade | 3.257% | 15.689% | 38.330% | −0.198 dB |
| Same, half fade | 2.431% | 13.002% | 36.138% | −0.109 dB |
| Same, quarter fade | 1.902% | 12.073% | 33.612% | −0.079 dB |
| Exact 1–20, geometric above, quarter fade | 1.801% | 11.444% | 35.172% | −0.080 dB |

The new spacing spends previously repeated levels on distinct partial limits.
When the next band is legal, fade it in over the specified fraction of the
gap to the following threshold. Shorter fades can change timbre more abruptly
on pitch sweeps. Compare the 16-partial half fade with the quarter fade on
glides before adoption. This model excludes aliasing from motion, CPU cost,
and interpolation errors. It predicts equal sample storage, 328 KiB per frame.

### Pitch glide tradeoff

`OPENBLAS_NUM_THREADS=1 python3 -B crates/rizz-dsp/examples/forge_pulse_glide.py NEW_FRAMES`
models phase-continuous sweeps from 205 to 2,432 Hz and back at 48 kHz,
with 1 or 7 excursions per 16,384 frames. Same four recipe frames and three
static widths. Project the complete waveform including sidebands at 128×;
on the phased frame at extreme width, a 256× cross-check differed by less
than 0.000004% RMS at both speeds. The table model uses 2,048-point cubic
reads. To isolate the change caused by the moving crossfade, evaluate the
current and previous weights at the same carrier phase and take the largest
absolute difference over all frames and cases. This is a transition metric,
not a click detector or a listening verdict.

| Same 41 levels | Median error slow / fast | Largest weight-induced step slow / fast |
|---|---:|---:|
| Quarter-octave | 11.168 / 11.183% | 0.00064 / 0.00438 |
| Exact 1–16, full fade | 7.637 / 7.671% | 0.00067 / 0.00471 |
| Exact 1–16, half fade | 6.254 / 6.289% | 0.00126 / 0.00882 |
| Exact 1–16, quarter fade | 5.343 / 5.438% | 0.00238 / 0.01666 |
| Exact 1–20, quarter fade | 4.996 / 5.181% | 0.00250 / 0.01749 |

Prefer 1–16 full fade for the first Rust trial: fast-sweep median error is
31% lower at a 7.5% larger worst step. Keep the half fade as a comparison;
the shortest transitions trade better harmonic retention for a much steeper
change. These are numerical models with constant width and time-varying
pitch, not evidence for continuously moving pulse width.

### Equal-storage Rust trial

`Tables::build_static_pulse_dense` prepares exact limits 1–16 followed by
25 geometric limits up to 1024. Each limit has its own fully faded interval.
The grid has a distinct mip-cache tag and shares the earlier 41-level stride.
Use `forge_pulse_frames` above to generate a fresh directory; run both
`forge_pulse_frames.py` and `forge_pulse_glide.py` on that same directory.

| Rust comparison | Quarter-octave | Exact 1–16 + geometric |
|---|---:|---:|
| Static oscillator median error (48 cases) | 5.986% | 2.494% |
| Static worst error | 32.403% | 30.344% |
| Median upper deviation | −1.102 dB | −0.899 dB |
| Median fold | −120.31 dB | −120.29 dB |
| Maximum absolute sample | 1.843 | 1.884 |
| Slow sweep median error | 11.168% | 7.637% |
| Fast sweep median error | 11.183% | 7.671% |

The dense grid had the lowest error in 36/48 static cases across all five
paths. Some cases slightly worsened, e.g. the extreme square at 64.45 Hz
went from 3.87% to 4.23%. Sweeps use `TableBank::sample` at an analytic phase;
they check Rust lookup rather than the oscillator's phase accumulator. Maximum
absolute difference between dense Rust reads and the model was 0.000160.
The 196 existing frame exports were byte-identical to the previous probe.
These include four sources and 192 rendered arrays, separate from the VST3
parity corpus. An independent source review found no cache or realtime blocker.

`CARGO_PROFILE_DEV_OPT_LEVEL=2 cargo run --offline --locked -p rizz-dsp --example forge_pulse_cost`
times `Osc::next` over 16,384 frames, moving through the same phase curve via
integrated increments. Basic at position 0.4375 and PW amount 0.875; 8 alternating
pairs following one warm-up per bank, repeated PCM checked within each bank.
The numbers below are medians in ns per output frame on the shared VPS.

| Input | Unison lanes | Quarter-octave | Dense | Median paired ratio |
|---|---:|---:|---:|---:|
| 440 Hz | 1 | 31.89 | 31.57 | 1.010 |
| 440 Hz | 16 | 551.09 | 549.32 | 0.997 |
| Fast glide | 1 | 52.36 | 84.04 | 1.621 |
| Fast glide | 16 | 848.50 | 1344.26 | 1.584 |

The new grid incurs a substantial per-lane search cost on changing pitch.
Keep it experimental. A follow-up should check the previous interval before
searching and compare against this exact implementation for bit parity.
These are oscillator costs, not DAW callback budgets or target guarantees.

Checks under the serialized quick slot (dev and test opt-level 2):

```sh
cargo test --offline --locked -p rizz-dsp --lib -- forge::tables forge::osc --test-threads=1
cargo clippy --locked --offline -p rizz-dsp --no-deps --example forge_pulse_frames --example forge_pulse_cost -- -D warnings
cargo test --locked --offline -p rizz-dsp --lib -- forge::tables --test-threads=1
```

22 focused tests passed. After replacing a range-indexed worker loop flagged
by Clippy, both examples linted cleanly, all 292 exported arrays matched the
pre-refactor outputs byte-for-byte, and the five table tests passed again.
`rustfmt --edition 2024 --check` passed on the three changed Rust files.
Windows PowerShell gate unavailable on Linux; no native consumer adoption.

### Removing the dense interval search

Compared with `48f83c9db88b134a9785a9e2e9dad3c89c845133`, replace only the
experimental dense grid's binary search with a compile-time 1,025-byte count
table. For any integer cutoff `k` and nonnegative harmonic budget `h`,
`k <= h` iff `k <= floor(h)`. Saturating the index at 1024 also handles
zero rate; keep the original floating-point `h` for the final fade through
1209. No additional mutable cache state, preparation or per-voice storage.

Build `forge_pulse_cost` at each revision with its **own** empty target
directory, `CARGO_PROFILE_DEV_OPT_LEVEL=2 cargo build --locked --offline
-p rizz-dsp --example forge_pulse_cost`. An initial shared-target run was
discarded because Cargo reused the same executable. Alternate execution order
for six pairs of the distinct binaries. Below are medians of the six run
medians (eight observations per case per run), in ns per stereo output frame.
The ratio is the median of the six paired dense ratios.

| Input | Lanes | Dense search | Dense index | Index/search | Quarter-octave control before → after |
|---|---:|---:|---:|---:|---:|
| 440 Hz | 1 | 31.73 | 31.53 | 0.985 | 32.03 → 31.83 |
| 440 Hz | 16 | 568.49 | 557.19 | 0.997 | 562.94 → 554.47 |
| Fast glide | 1 | 82.51 | 41.62 | 0.500 | 50.92 → 51.30 |
| Fast glide | 16 | 1402.04 | 713.68 | 0.516 | 893.66 → 858.58 |

All six fast-glide pairs favored the index (ratios 0.447–0.516 for one
lane and 0.440–0.542 for 16). The held-rate results do not establish a
speedup. The same focused test and Clippy commands above passed (23 tests,
including a bitwise coordinate comparison with the former search at 4,104
inputs). `forge_pulse_frames` regenerated all 292 `.f32` arrays byte-identical
to the search baseline. This comparison covers the frame corpus; the timing
fixture checks repeatability within each binary. The grid remains opt-in:
the higher peaks, altered harmonics, static-only width and unmeasured host
callback costs still matter. Reverting the index alone restores the search.

### Chord workload and partition checks

Copy `crates/rizz-dsp/examples/forge_pulse_chords.rs` unchanged to a clean
`48f83c9d` baseline and an indexed `b80347d6` tree. Use separate Cargo targets
or clean the package between builds. Run this in each, substituting `before`
and `after` for `TAG`:

```sh
CARGO_PROFILE_DEV_OPT_LEVEL=2 cargo run --locked --offline -p rizz-dsp --example forge_pulse_chords -- TAG > TAG.csv
```

Then compare the two output directories and CSVs:

```sh
OPENBLAS_NUM_THREADS=1 python3 -B crates/rizz-dsp/examples/forge_pulse_chords.py before before.csv after after.csv
```

The example drives a seeded chord through the canonical oscillator, one
oscillator per voice, Basic position 0→1→0 and ±6 semitones at 8 Hz with
fixed PW amount 0.875. The render lasts `floor(rate / 8)` frames. Gain is
`0.25 / sqrt(voices)` per voice. It times the voice loop and stereo sum,
including evolving morph and pitch, excluding preparation and file output.
The cases cover 44.1/48/88.2/96 kHz × 1/4/8/16/32 voices × 1/5 detuned
lanes × legacy/quarter/dense. Each full render is compared byte-for-byte to
32/64/127/256/511/1024/2048-frame partitions, with rotating bank order.

All 840 partition comparisons passed per build. All 120 full PCM hashes
matched across the two builds. SHA-256 of the sorted `sha256sum` list
(basenames, LF) is `87362c5b83a60710bd31ac9a7020febb12a83d3745dab1b47deb57b1412a6f9b`.
The local replay used this manifest in place of the first directory after
comparing both sets of hashes. The analyzer also rejected missing, duplicate
and non-finite timing rows and a mismatched manifest on synthetic data.

| Across the 40 cases per mode | Legacy | Quarter | Dense |
|---|---:|---:|---:|
| Largest absolute sample | 1.2362 | 0.5214 | 0.5232 |
| Median raw RMS | 0.4193 | 0.1000 | 0.1000 |
| Largest absolute channel mean | 0.8783 | 0.00156 | 0.00156 |
| Largest adjacent sample change | 0.1843 | 0.3140 | 0.3164 |

The channel mean is over a short changing chord. It includes finite-window
effects. The median paired change in RMS from legacy to dense was −12.54 dB
raw, but −1.34 dB after subtracting each channel's mean (range −4.79 to
+4.58 dB). After also matching stereo AC RMS, the median relative waveform
difference was 81.16% versus legacy and 1.61% versus quarter. These are
differences between modes, not errors against a reference or listening
judgments. Keep the original mode for existing sessions.

### Controlled chord timings

The first sequential comparison suggested a 36.8% legacy five-lane slowdown.
To check it, I used the same chord probe from `2fe787fa` with three versions
of `tables.rs`: search (`48f83c9d`), inline index (`b80347d6`) and a temporary
split variant changing only `dense_coordinates` to `#[inline(never)]` plus a
comment. I cleaned `rizz-dsp` in the temporary target between builds, checked
the three source and executable digests, and ran all six permutations of
`(search, inline, split)` in Python `itertools.permutations` order. Each run
wrote a separate CSV (`search-0.csv` through `split-5.csv`) and matched the
same 120-file PCM manifest. All 15,120 partition checks passed. Split also
passed 23 focused oscillator/table tests and the scoped chord example Clippy
check. The inline source remains the selected experimental implementation.

`python3 -B crates/rizz-dsp/examples/forge_pulse_chords.py --rotation CSV_DIR`
computes per-cell medians over the six orders. For each workload below, take
the median of 140 ratios to search (4 rates × 5 voice counts × 7 chunks).
Smaller means less time. These are shared-VPS measurements.

| Mode | Lanes | Inline/search | Split/search | Inline cells faster |
|---|---:|---:|---:|---:|
| Legacy | 1 | 0.9996 | 1.0046 | 72/140 |
| Legacy | 5 | 1.0003 | 0.9918 | 70/140 |
| Quarter | 1 | 1.0197 | 0.9965 | 32/140 |
| Quarter | 5 | 0.9857 | 0.9848 | 97/140 |
| Dense | 1 | 0.5235 | 0.5375 | 140/140 |
| Dense | 5 | 0.5632 | 0.5765 | 140/140 |

The legacy slowdown did not reproduce. Dense improved consistently and the
inline version was faster in aggregate. At 32 voices × 5 lanes the inline
dense medians over the seven per-chunk medians were 8.78, 8.86, 8.63 and
8.56 µs per stereo frame at ascending rates. At 96 kHz this alone consumes
about 82% of a frame's 10.42 µs on this machine, before filters, modulation,
effects and the rest of the host. Keep the feature experimental pending
whole-instrument callback measurements and musical compatibility review.

## Static phase and brightness check · 2026-12-19

`OPENBLAS_NUM_THREADS=1 python3 -B crates/rizz-dsp/examples/forge_pulse_frames.py DENSE_EXPORTS NEW_JSON`
now compares complex partials to the independent integral and reports the
power-weighted centroid of legal harmonics. Reused the stored float exports;
all previous metrics matched within 1e-7 across 48 cases and five methods.
Medians below cover four recipe frames × four coherent bins per amount.

| PW amount | Legacy → dense centroid error | Legacy → dense phase RMS | Peak maximum |
|---|---:|---:|---:|
| 0.50 | −28.52 → −2.22% | 17.02 → 0.0002° | 1.000 → 1.419 |
| 0.875 | −54.28 → −0.95% | 33.75 → 0.0003° | 1.084 → 1.884 |
| 1.00 | −66.49 → −1.74% | 70.98 → 0.0006° | 1.084 → 1.770 |

Phase is relative to the analytic source at the same sample origin. Only
partials above 1e−5 of the respective spectral norms on both sides enter
the angle metric; weight by reference power. Coverage falls as low as 91.54%
of legal power at extreme width. A low phase error does not imply all partials
survive. The higher peaks, DC removal and the difference from saved sounds
still rule out automatic replacement. This measures static widths only.

## Independent checkpoint recommendations

- **Voice tail:** evaluate `13571c6b9c706aad78ac80aa008b446c4233a173` alone first.
  [Existing evidence](forge-dsp-lab-01.md): 140 matching PCM hashes, 41% lower
  32→0 cost, 22% lower 32→1 cost. No intended sound change. After the integrated visual checkpoint, Plugin
  and native receivers compare exact same-history PCM for release, silent active
  fades, voice reuse and session recall against their unchanged parent, and
  check callback tails on the target. Revert this one commit on mismatch.
  I checked the two-file diff against parent `3471afc023a06195c4d9d2f488f83ba0b9244ff1`
  using a temporary Git index (`git read-tree`, `git apply --cached --check`,
  `git apply --cached`). On Plugin `c8b88ed83a71604961619f1eeb6da67dff935b6e`
  both resulting blobs matched the optimization exactly. On native
  `7336051e0a9ec8ea336675f841c773e2e9dce5b5` the patch applied but both
  resulting files differed: the native base lacks the Plugin pitch-bend and
  live control additions. This is source applicability only. Compare each
  consumer to its own exact parent, and resolve the common DSP baseline
  before integration. Do not replace either source tree wholesale.
- **Clock:** defer `deafaa25b51d6c51a5ed996eab7f62e14d090b65`. The 8000/24000
  sample errors became zero; constant control onsets stayed zero. Twelve Plugin
  tests cover offsets, a backward loop, block tempo changes, validity flags,
  partitions and offline/prefetch parity. Both paths use the same renderer.
  Real host seek, repeated looping across a tempo change, automation ramps,
  offline bounce and old-session recall remain adoption checks. Preserve
  `288ce141` and historical renders; gate changed recall on compatibility review.
- **Colors:** separate `f4e6da93af7c59ef793d763130f4ef6286e70945`, example only.
  Run `cargo run --offline --locked -p rizz-engine --example forge_colors -- NEW_DIR`
  and `python3 crates/rizz-engine/examples/forge_levels.py NEW_DIR LISTEN_DIR`.
  Built and rendered with dev opt-level 1; example Clippy passed. Twelve distinct
  v1 JSON patches, 47 routes, eight non-sine LFO1 settings. This demonstrates
  underused routing, not listener preference. 141.23 s of stereo studies,
  −20.01 to −20.00 LUFS, maximum −2.96 dBTP. Four stereo studies have positive
  correlation 0.481–0.881; audition mono before adoption. Explore displaying
  route depth via macros and live pressure/wheel feedback after A1.1. No new IDs.

Private listening pack 02 includes raw and matched takes, score metadata,
the earlier factory studies and clock ZIP, static A/B and analytic C, Colors
and a short guide. 141,440,548 bytes; SHA-256
`416060b2d32f8e17d6ade6aecaa4a0046ea2f9f163878e4b8112a0320481e23c`.
Local contents checked; receiver verification and auditions outstanding.
