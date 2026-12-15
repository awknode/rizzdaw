# T-277 · V13 live Forge baseline, Linux

Measured `13d6fde` on `c857268`, AMD EPYC 7742, 2026-12-15. The four-note
J1 case missed both targets: **6.342×** vs ≥40× offline and **16.684%**
vs ≤5% of one core (1.668400 ms vs 0.5 ms mean). The full eight-track
case exceeded the 10 ms callback deadline even on average.

| Case | Notes | Offline × real time | Mean ms | Max ms | One core % |
|---|---:|---:|---:|---:|---:|
| J1 Wobble 1/8T | 4 | 6.342 | 1.668400 | 9.242907 | 16.684 |
| Heavy | 48 | 0.287 | 35.756924 | 135.390354 | 357.569 |
| Heavy without inserts | 48 | 0.343 | 29.095475 | 71.920148 | 290.955 |
| Heavy with one saw copy | 48 | 0.414 | 24.591453 | 42.299195 | 245.915 |
| Heavy with four notes per track | 32 | 0.423 | 23.358533 | 36.392296 | 233.585 |

## What ran

`benches/perf/src/forge.rs` creates fixed-ID scores in memory, binds the
saved settings through `RecipeBanks`, and compiles live nodes. The synthetic
factory accepts only the fixture slot, patch digest and held-note workload.
No decoded audio is available. The run requires a clean compile, working
devices, no nonfinite counts, track meter activity, advancing transport,
finite active stereo blocks and matching offline and callback samples.

J1 uses the wide Basic saw sweep in `apps/rizzdaw-cli/tests/forge_j1.rs`,
keys 24/31/36/40, velocity 100, global sine routed to low-pass cutoff.
Heavy alternates four such tracks and four seven-copy supersaws with eight
notes each (add 43/48/52/55). Transpose by two semitones per zero-based
track, trim each by 24 dB, and run Shaper then Squash at production defaults.
All notes start at zero and last eight bars at 120 BPM (16 seconds).

Each path starts with a fresh plan at 48 kHz / 480 frames. After 32 warmup
blocks, time six seconds (600 blocks) of sustained notes. Offline speed is
audio duration divided by elapsed `OfflineRenderer::render_into` time.
Callback timings individually surround `Engine::process_block`; percent is
100 × mean wall time / 10 ms. This estimates serial deadline demand and can
exceed 100%. Scheduling delays affect it. Setup, printing, hardware, file I/O
and output checks are outside timing. One run per case; maxima are observed
values, not guarantees. Tests have no speed threshold.

## Production pass methodology

Repeat each release case three times within one command, with fresh plans.
Drain callback meters after warmup and before the last eight blocks; require
each track to report signal in that final 80 ms window. The baseline accepted
any peak, even from warmup. Scope data remains undrained in both runs. This
is back-to-back rendering; elapsed load includes scheduling delays. Voice
counts describe the scheduled score. Heavy schedules 16 single-copy and
32 seven-copy notes (240 oscillator-one components). Compare median runs
with the original single run; neither result isolates process CPU time.

## Production results · `fa2ff27` on `c857268`

Three passes in order, same settings as above. Means and load are medians
of the three runs; maximum is the worst individual block across all runs.

| Case | Offline × (runs 1 / 2 / 3) | Median × | Mean ms | Worst ms | One core % |
|---|---|---:|---:|---:|---:|
| J1 | 16.173 / 17.708 / 17.835 | 17.708 | 0.568728 | 2.064016 | 5.687 |
| Heavy | 0.644 / 0.610 / 0.632 | 0.632 | 15.986352 | 64.758530 | 159.864 |
| Dry | 1.003 / 0.958 / 0.960 | 0.960 | 9.950361 | 24.799224 | 99.504 |
| Single unison | 0.857 / 0.810 / 0.866 | 0.857 | 11.775134 | 48.116126 | 117.751 |
| Four per track | 0.849 / 0.828 / 0.849 | 0.849 | 11.737022 | 38.918006 | 117.370 |

J1 throughput rose 2.79× and mean callback time fell 65.9%. **Neither
budget passed** in any run. Six seconds of audio still take about 339 ms
against a 150 ms offline budget. Mean deadlines used 5.909%, 5.687% and
5.641%, above 5%. Heavy throughput rose 2.20× and mean time fell 55.3%,
still over the 10 ms deadline. Removing Shaper and Squash saved about
6.04 ms in median means, versus 4.21 ms for reducing unison and 4.25 ms
for reducing voices. Profile the inserts separately and measure the remaining
single-voice filter and control cost before further changes.

The renderer now shares instantaneous modulation targets where dependencies
permit, retaining independent voice smoothers. It skips unused modulation
sources, caches stable pitch, stack coefficients and mip selection, and
advances silent single-lane oscillators without reading tables. Muted unison
still runs its coherence estimator. No block-rate approximation was used.

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py forgefast` succeeded
once, log `nl1-forgefast-dd47f21b2f.log` (measurements 827–845). Both format
and strict Clippy stages passed, including the prior iterator correction.
187 test executions passed: perf 10, engine 73 and DSP 52 each in debug and
release. One unrelated release-only modulation profile was ignored. Checks
include fresh per-track peaks, chase with changing inputs and local via,
cached versus continuously rendered oscillator state, partitioning, allocation
guards, print verification and both saw and FM alias floors. V9 integration
was outside this run; update dependency classification if it adds new sources.

## Second production pass · `5912355b835e9b9730761d1d749a61a1cf051a0a`

Same fixture and three-pass protocol as `fa2ff27`. The four-note J1 case
met the **5% mean callback budget in all three passes** (4.074%, 4.301%,
4.211%). The **40× offline target remains open**: six seconds took about
259 ms at the median, versus a 150 ms budget. Individual callback maxima
exceeded 0.5 ms. Percentages estimate wall-time load on a 10 ms period.

| Case | Offline × (runs 1 / 2 / 3) | Median × | Median mean ms | Worst ms | Median load % |
|---|---|---:|---:|---:|---:|
| J1 | 24.132 / 23.142 / 21.700 | 23.142 | 0.421083 | 1.088058 | 4.211 |
| Heavy | 0.679 / 0.670 / 0.705 | 0.679 | 14.061230 | 41.050112 | 140.612 |
| Dry | 1.189 / 1.122 / 1.151 | 1.151 | 8.851157 | 40.043849 | 88.512 |
| Single unison | 1.032 / 0.995 / 0.970 | 0.995 | 10.146427 | 30.604328 | 101.464 |
| Four per track | 0.944 / 0.944 / 0.901 | 0.944 | 11.597109 | 62.835156 | 115.971 |

Versus `fa2ff27`, J1 throughput increased 30.7% and mean callback time fell
26.0%. Heavy mean time fell 12.0% but still exceeds the deadline. The dry
comparison suggests about 5.21 ms for both inserts across eight tracks;
single unison saved 3.91 ms. These comparisons don't isolate function costs.

Voice traversal ends at the last occupied slot. Shared destinations compare
current target bits after ordered offset accumulation. Each gate initializes
all targets and each voice continues its own unsettled ramps. Equal-rate
stereo SVFs share coefficients; identical input and active integrator bits
permit one transition because the scalar equations and operands are identical.
Only ticked sections are copied. Diverged histories retain independent ticks.

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py forgehot` passed once
on `c857268` with the above overlay. Log `nl1-forgehot-6e99d72cbf.log`,
measurements 917–935. Both formatting and strict Clippy stages passed. 201
test executions passed (perf 10, engine 73, Forge DSP 53 and Zdf 6 in each
of debug and release); one modulation profile ignored. Guarded regressions
compare independent asymmetric stereo buffers by bits across chase, release
and a swap at ramp step N−1, exercise 32-slot reuse, and compare stereo
filter outputs and section states to scalar processing through divergence.
The published-preview stereo comparison and V9 integration are separate.

## Third production pass · `b5a56c9fbb4495082c5647898956c0ad06a779c1`

Same 48 kHz / 480-frame fixture, 32 warmup and 600 measured blocks. Each
row gives the three consecutive release runs in order. Times are wall ms.

| Case | Offline × | Mean callback | Max callback | Load % |
|---|---|---|---|---|
| J1 | 25.403 / 24.362 / 26.763 | 0.386686 / 0.392727 / 0.391506 | 0.699736 / 1.342936 / 0.730814 | 3.867 / 3.927 / 3.915 |
| Heavy | 0.733 / 0.722 / 0.750 | 13.653280 / 14.171406 / 13.280026 | 32.522523 / 41.072593 / 20.178846 | 136.533 / 141.714 / 132.800 |
| Dry | 1.221 / 1.213 / 1.251 | 8.342744 / 8.030720 / 7.832447 | 22.883302 / 20.418296 / 11.877364 | 83.427 / 80.307 / 78.324 |
| Single unison | 0.952 / 1.059 / 1.065 | 9.684032 / 9.655458 / 9.237471 | 18.500450 / 19.903544 / 17.994399 | 96.840 / 96.555 / 92.375 |
| Four per track | 0.912 / 0.947 / 0.952 | 10.673353 / 10.726764 / 10.690790 | 28.086139 / 26.247893 / 27.979861 | 106.734 / 107.268 / 106.908 |

Compared with `5912355`, J1 median throughput rose 9.8% to **25.403×**,
still below 40×. Median mean callback fell 7.0% to **0.391506 ms** (3.915%);
all three means met 5%. Heavy rose from 0.679× to 0.733× and fell from
14.061230 to 13.653280 ms, still over the 10 ms deadline. All five median
throughputs improved, but four-per-track barely moved (0.944× to 0.947×).
Worst J1 and heavy blocks regressed from 1.088058 and 41.050112 ms to
1.342936 and 41.072593 ms. Elapsed maxima include scheduling noise.

Shared target resolution now updates history in one pass. Global-only
routes avoid per-voice local source setup. Sustain follows current levels
without recalculating segment timing. Gate and chase still initialize all
controls, and changing bases and pending glide ramps still advance per sample.

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py forgepulse` succeeded
once. Log `nl1-forgepulse-359ebdbced.log`, lines 1014–1030. Both format and
strict Clippy stages passed; 241 test executions passed, one modulation
profile ignored. Guarded tests include edited sustain and release, slot-31
residual decay through lower-slot reuse and 192 kHz inactive cascade state.
Merged V9 and external stereo comparisons remain separate.

## Fourth production pass · `d2bf4fcacfd9859f7e9b49550013fc3a32bc6eec`

Same release fixture, production path and repetition protocol. Columns list
the three runs in execution order; elapsed callback demand uses a 10 ms budget.

| Case | Offline × | Mean ms | Max ms | Mean % |
| --- | --- | --- | --- | --- |
| J1 | 27.687 / 24.591 / 28.445 | 0.345077 / 0.345426 / 0.347896 | 0.696217 / 1.080313 / 0.444198 | 3.451 / 3.454 / 3.479 |
| Heavy | 0.842 / 0.871 / 0.860 | 11.819052 / 11.604653 / 12.044976 | 25.924704 / 19.233618 / 47.578144 | 118.191 / 116.047 / 120.450 |
| Dry | 1.598 / 1.613 / 1.635 | 6.263220 / 6.131256 / 6.255530 | 13.788300 / 10.130938 / 18.692540 | 62.632 / 61.313 / 62.555 |
| Single unison | 1.126 / 1.155 / 1.185 | 8.634949 / 8.863458 / 8.454996 | 17.802681 / 33.504218 / 12.684847 | 86.349 / 88.635 / 84.550 |
| Four per track | 1.087 / 1.070 / 1.059 | 9.376597 / 9.399164 / 9.303564 | 19.847160 / 30.433949 / 19.064052 | 93.766 / 93.992 / 93.036 |

Against `b5a56c9`, J1 median throughput increased 9.0% from 25.403× to
**27.687×**. Median mean callback fell 11.8% from 0.391506 to **0.345426 ms**
(3.454%). All runs met 5%; none met 40×. Heavy improved from 0.733× to
0.860× and from 13.653280 to 11.819052 ms, still over deadline. All three
diagnostics improved in both medians. Four per track now averages below
deadline in all three runs, but every multi-track case still shows overruns.

Worst observed callbacks improved for J1 and dry. Peaks regressed for heavy
(41.072593 → 47.578144 ms), single unison (19.903544 → 33.504218 ms) and
four per track (28.086139 → 30.433949 ms). Elapsed maxima include scheduling.

This pass reuses log normalization at identical validated cutoff bases and
slot storage between edge handling and feedback. Wavetable lanes share morph
coordinates and mip taps share phase coordinates. Each stereo SVF pair retains
warp and drive coefficients until their respective clamped inputs change.
Guarded tests compare changing bases against uncached matrix resolution,
wave boundaries against fractional interpolation, and held/reset filters
against scalar channels including adjacent representable controls.

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py forgepulse` ran once
and passed, including formatting and strict Clippy. 246 test executions passed,
one ignored. Log `nl1-forgepulse-904fda8fa5.log`, lines 1019–1036. External
stereo and merged V9 verification of this pin remain separate.

## Fifth production pass · `3ef940e5d06e1076f18e52618a837dcbea98b8ff`

Same production fixture and release protocol. Runs in execution order:

| Case | Offline × | Mean ms | Max ms | Mean % |
| --- | --- | --- | --- | --- |
| J1 | 28.008 / 29.678 / 29.782 | 0.357856 / 0.335358 / 0.338670 | 2.027771 / 0.468984 / 0.984676 | 3.579 / 3.354 / 3.387 |
| Heavy | 0.871 / 0.898 / 0.902 | 11.288370 / 11.305120 / 11.194325 | 35.501555 / 33.906180 / 16.368546 | 112.884 / 113.051 / 111.943 |
| Dry | 1.788 / 1.712 / 1.698 | 5.626947 / 5.649235 / 5.790324 | 8.581858 / 12.300471 / 11.536838 | 56.269 / 56.492 / 57.903 |
| Single unison | 1.171 / 1.121 / 1.193 | 8.505650 / 8.401820 / 8.572164 | 15.093278 / 17.441947 / 21.433046 | 85.056 / 84.018 / 85.722 |
| Four per track | 1.079 / 1.089 / 1.119 | 9.245724 / 9.237856 / 9.118185 | 27.208954 / 22.587208 / 17.291106 | 92.457 / 92.379 / 91.182 |

Compared with `d2bf4fca`, median J1 throughput rose 7.2% to **29.678×**.
All runs missed 40× and met the 5% mean callback budget. Median mean was
0.338670 ms (3.387%), down 2.0%, but the worst observed callback rose from
1.080313 to 2.027771 ms. Heavy improved from 0.860× to 0.898× and from
11.819052 to 11.288370 ms, still 1.288370 ms over deadline. Its worst block
fell from 47.578144 to 35.501555 ms. All three diagnostics improved in both
medians and worst observed callback, but each still had blocks above 10 ms.
Dry vs heavy differs by 5.639135 ms in median mean, single unison vs heavy
by 2.782720 ms. These comparisons overlap and include scheduling effects.

The worker now stores the original rounded cubic subexpressions in place of
samples when that representation fits 4 MiB per bank. Nine-frame bank payload
is 3,244,032 bytes instead of 811,008, shared via Arc. Larger banks retain
scalar taps. Preparation time and cache pressure across many distinct banks
are unmeasured. Carrier phase advances use a single bounded wrap adjustment;
unwarped unison selects its read path once per stack. Guarded tests compare
phase bits with signed remainder and both stereo channels with the original
four-tap storage through morph, warp, unison and silent transitions.

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py forgepulse` passed
once, including formatting and strict Clippy. 250 test executions passed,
one ignored. Log `nl1-forgepulse-d54d7c7964.log`, lines 1023–1040. Prior
external stereo and merged checks do not cover this pin.

## Baseline follow-up

Reducing saw notes saved 12.398 ms per callback on average, reducing unison
saved 11.165 ms, and removing both inserts saved 6.661 ms. These separate
comparisons overlap. Profile per-voice modulation and filtering in
`forge_node.rs` and the unison loop in `forge/osc.rs` first. J1 already
misses with one copy and no inserts, so unison alone cannot close the gap.
These are workload comparisons, not per-function CPU samples.

## Verification

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py forgecost` ran once.
Log `nl1-forgecost-02cbfce29d.log`: both format checks passed; perf 10,
forge_score 9, forge_wobble 16 and rt_safety 19 passed. Release command
`cargo run --locked --release --manifest-path benches/perf/Cargo.toml -- forge`
completed (lines 417–422). Batch exited 1: strict Clippy reported only
`chunks_exact_to_as_chunks` twice (192–214). `a0ffe2e` changed both buffer
iterators to fixed-size chunks outside the timer. Rustfmt and diff checks
passed on that correction; compilation and Clippy recheck pending.
