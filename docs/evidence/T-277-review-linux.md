# T-277 · V13 independent release comparison

Audio reviewed `f0538fc..fa2ff27` for cache invalidation, muted oscillator
phase, matrix accumulation order, independent voice smoothing, transfer and
chase. No static blocker was found. Two coverage gaps mattered: a reset
cache still used the optimized arithmetic, and a matrix test discarded its
right reference. The second pass restores both channels in that test.

## Published `b75e376` against `fa2ff27`

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/compare_forge.py fa2ff2724e10e761f6a4c2c933722f0bf26df435`
completed in `nl1-forgeab-f3295fbc50`. Two isolated Git archives received
the same external `crates/rizz-engine/tests/forge_ab.rs`. Each ran
`cargo test --locked --release -p rizz-engine --test forge_ab -- --nocapture --test-threads=1`.
The reference was `b75e376ed65804752c323f2fcde22b476d9104f5`. The probe wrote
finite stereo samples as interleaved little-endian f32 bit patterns. The
comparison includes signed zero and does not use an amplitude tolerance.

| Case | Files | Stereo frames per file | Different samples |
|---|---:|---:|---:|
| Unison 1/2/7/16; five warp modes, seeded resets, forward and reverse mip sweeps, detune and spread changes | 4 | 20,480 | 0 |
| Same four unison counts at 44.1/48 kHz, serial and parallel filters, 7/32 voices | 16 | 8,393 | 0 |

All **432,416 samples** matched. The node probe uses 143 BPM, a second
gate, an envelope via source, silent-to-audible transitions and discontinuous
play positions. Each build also compared 64-frame rendering with 480-frame
rendering including a compatible mid-ramp swap. These checks establish
equivalence on the specified inputs, not a performance result.

SHA-256 of the probe: `dd156ace34c2d8afe92a7fbe1b36b7c145bb4c360526e84141b57b09dc44618f`.
SHA-256 of concatenated reference bytes in sorted filename order:
`1f85cbc214f97ebc0bcf0a48a927fa1185a9df4053fc649afd0ce8cc0d754acf`.
Subsequent passes reuse this reference only after checking both hashes,
the file set and per-file sizes.

## Second cost pass · `5912355` on `c857268`

In `nl1-forgehot-6e99d72cbf`, **201 test executions passed**, zero failed,
one release-only profile was ignored. Both formatting checks and strict
Clippy passed. The five workloads ran three times each using the original
live note counts, warmup, callback count and 48 kHz / 480-frame clock.

| Workload | Median offline | Median mean callback | Period used |
|---|---:|---:|---:|
| Four notes, Wobble 1/8T | 23.142× | 0.421083 ms | 4.211% |
| Eight tracks, 48 notes, Shaper and Squash | 0.679× | 14.061230 ms | 140.612% |

J1 consumed 4.074%, 4.301% and 4.211%, all within the 5% mean target.
Offline rates were 24.132×, 23.142× and 21.700×, all short of 40×. The
heavy workload missed its deadline on average. Full results are on the
[task branch](https://github.com/mojomast/rizzdaw/blob/5f0034bca76e8c6de5933dd120cd252706d053d1/docs/evidence/T-277-forge-cost-linux.md).

Audio reviewed the new stereo filter path, occupied voice traversal and
ramp masks. The shared transition requires bit-identical inputs and active
filter states. The scalar reference now keeps and checks both channels.
The lead added a separate integration case at `8dcfc2a`: exact cancellation
of external and internal offsets, two 300 Hz jumps, a transfer just before
sample 240 of the first ramp, a base change on the next transfer, then a
loop to the same target. The test checks both channels against continuous
playback and cutoff against a 1.25 Hz-per-sample calculation.

## Second stereo comparison · `5912355`

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/compare_forge.py 5912355b835e9b9730761d1d749a61a1cf051a0a`
completed in `nl1-forgeab-38bf959ee5`. The release probe checked the
archived `b75e376` reference and the probe hashes above, then compiled
the second optimization in isolation. All 20 outputs matched: **216,208
stereo frames, 0 of 432,416 samples different**. A second SHA-256 check
of the concatenated candidate files reproduced the reference digest.

## V9 integration check and third cost pass

`nl1-forgejoin-0e6c3e21c0` tested the combined tree `87f6142` from `8dcfc2a`
and `5f0034b`. **66 passed, zero failed or ignored.** This includes the
independent 240-sample endpoint test across swaps, the allocation guard,
transport, routing timing, and the Forge action and print cases.

```sh
cargo fmt --check
cargo test --locked -p rizz-engine --test forge_wobble --test forge_print --test rt_safety --test routing_time --test transport --no-fail-fast
cargo test --locked -p rizzdaw-cli --test agent --test forge --no-fail-fast -- forge
cargo clippy --locked -p rizz-engine -p rizz-dsp -p rizzdaw-cli --all-targets -- -D warnings
```

Studio's subsequent `nl1-forgepulse-359ebdbced` tested `b5a56c9` separately
on `c857268`. Formatting and strict Clippy passed. **241 test executions
passed, zero failed, one ignored**. The third pass avoids repeated work on
sustained envelopes, single oscillators, shared destinations and glide.
The high-slot release, stereo cascade and sustain tests ran on this pin.

| Workload | Median offline | Median mean callback | Period used |
|---|---:|---:|---:|
| Four notes, Wobble 1/8T | 25.403× | 0.391506 ms | 3.915% |
| Eight tracks, 48 notes | 0.733× | 13.653280 ms | 136.533% |

The four-note mean passed the 5% limit in each run. The largest observed
callback increased from 1.088 to 1.343 ms. The 40× offline target and
heavy 10 ms deadline remain open. [All 15 measurements and commands](https://github.com/mojomast/rizzdaw/blob/6a245885861f5cf191e3357cf72a18641195e008/docs/evidence/T-277-forge-cost-linux.md).

## Third stereo comparison and V9 integration

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/compare_forge.py b5a56c9fbb4495082c5647898956c0ad06a779c1`
completed in `nl1-forgeab-b140b5d558`. The probe verified the frozen
`b75e376` baseline, then compared all 20 files. **0 of 432,416 samples
differed**, including both stereo channels and signed zeros.

`nl1-forgeunion-dcdc4ecd83` ran the V9 integration commands above on
tree `0c8a5626743cc44205f66a61cfcfe449861c2b11` (`bb0902c` plus `6a24588`),
also running `cargo test --locked --release -p rizz-engine --test forge_wobble -- --test-threads=1`.
**84 passed, zero failed or ignored**; formatting and strict Clippy passed.
This was a separate build. The preview at `cd34ad1` still uses the earlier DSP.

## Fourth stereo comparison and factory bank

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/compare_forge.py d2bf4fcacfd9859f7e9b49550013fc3a32bc6eec`
completed in `nl1-forgeab-a6a49accac`. All 20 files matched the pinned
reference exactly: **zero differences across 432,416 samples**. Audio's
independent review of the cached bases, interpolation coordinates, reused
slot history and paired coefficients found no blocking discrepancy.

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py forgefour` tested
tree `87b4447d41128a66b4c436af3fa5368cb87e6a32` (`216812c9` plus `d8cbdd87`)
in `nl1-forgefour-fe79df919d`. All 88 executions passed, none ignored,
including three release preset tests and 384 stereo bars. The range of
linear peaks was 0.00545462 to 0.14950351. Formatting and strict Clippy passed.

The [fourth profile](https://github.com/mojomast/rizzdaw/blob/d8cbdd879616b2926e2248456f6275335de5f85c/docs/evidence/T-277-forge-cost-linux.md)
measured 3.454% J1 mean core load and **27.687×** offline, short of 40×.
The eight-track stress case averaged **11.819 ms** against a 10 ms deadline;
worst callback rose from 41.073 to 47.578 ms. Keep V13 on its task branch.

## Fifth stereo comparison, factory bank and cost attribution

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/compare_forge.py 3ef940e5d06e1076f18e52618a837dcbea98b8ff`
ran as `nl1-forgeab-58f505ce03`. **20/20 files matched, zero differences
across 432,416 samples.** Sorted concatenation SHA-256:
`1f85cbc214f97ebc0bcf0a48a927fa1185a9df4053fc649afd0ce8cc0d754acf`.
Review covered coefficient indexing, warped negative steps, the large-table
fallback and preparation outside the callback. One expanded nine-frame bank
uses 3,244,032 bytes of table payload, up from 811,008 bytes.

`batch.py forgefive` ran as `nl1-forgefive-c5ca2030ae` on Git tree
`1db374a19611a1568dcc781c2537673beb0b07f2` (`068d7811` plus `3ef940e5`).
89 executions passed, zero failed or ignored, including 384 C1/C3/C5
stereo renders. Formatting and strict Clippy passed. The separate production
`batch.py forgepulse` at the same DSP revision passed 250 executions, one
ignored. J1 reached **29.678×** offline, 3.387% mean core load, 2.028 ms
worst. Heavy reached 0.898× offline, 11.288 ms mean and 35.502 ms worst.

`batch.py forgeprofile` at `85894ecd`, log `nl1-forgeprofile-2e74dc0699`,
completed three rotations of the diagnostic. The job failed strict Clippy
on constant `chunks_exact`; `b7a8dba6` uses `as_chunks` for the clocks.
The timed release command was `cargo run --locked --release --manifest-path
benches/perf/Cargo.toml -- forge-profile`:

| Engine | Median offline × | Median mean callback, ms | Worst, ms |
|---|---:|---:|---:|
| Heavy dry | 1.679 | 5.778 | 14.054 |
| Heavy Shaper | 0.964 | 10.202 | 22.666 |
| Heavy Squash | 1.438 | 6.935 | 12.319 |
| Heavy chain | 0.883 | 11.402 | 29.697 |
| J1 | 29.144 | 0.345 | 0.555 |

Median paired differences from dry across eight tracks: Shaper +4.561 ms,
Squash +1.128 ms. A separate direct J1 node loop took 0.334 ms/block,
96.63% of the corresponding offline time. These comparisons include
scheduling and differences between loops. Sharing one Basic bank cut median
cold preparation from 19.922 to 2.799 ms and matched the eight independent
banks' stereo hash. Direct render time was similar (5.707 vs 5.636 ms).
J1 remains below 40× offline and Heavy exceeds the 10 ms device period.

## Sixth pass · interrupted ramps and oscillator morph cache

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py forgesix` tested
`03c09ed718c9b1220f06df1a97737dec3f2ebb6d` in `nl1-forgesix-69874496d3`.
**257 passed, zero failed, one ignored**, including the independent stereo
test, allocation guards, release Forge and filter tests. Workspace and perf
formatting and strict Clippy passed. All 20 stereo outputs matched the
frozen reference, zero differing samples. The benchmark workload is unchanged.

| Production fixture | Pass | Offline × | Callback mean ms | Max ms | One core % |
|---|---:|---:|---:|---:|---:|
| J1 | 1 | 28.760 | 0.352915 | 1.380474 | 3.529 |
| J1 | 2 | 29.649 | 0.360196 | 5.078392 | 3.602 |
| J1 | 3 | 29.521 | 0.355253 | 0.631106 | 3.553 |
| Heavy | 1 | 0.867 | 11.416846 | 28.217101 | 114.168 |
| Heavy | 2 | 0.868 | 11.242992 | 16.062090 | 112.430 |
| Heavy | 3 | 0.861 | 11.704512 | 53.623136 | 117.045 |

Production medians do not establish an improvement over pass five. The
separate `forge-profile` diagnostic reported 0.328190 ms/block for J1
direct nodes, 5.858504 ms for Heavy dry and a paired +4.633526 ms for
Shaper. Diagnostic J1 pass two reached 6.995% core and a 28.896 ms maximum.
Keep both the missed deadlines and offline target open. The subsequent
Shaper interpolation experiments are outside this build.

## Shaper interpolation and stereo decimation · 2026-12-15

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py shaperpair`
ran `94970e9e` and `da17ff52` in separate targets. `nl1-shaperpair-b9df2d550b`
passed **67 executions**, zero failed or ignored. These comprise the release
Shaper tests on both revisions, debug Shaper on the second, and its release
engine `rt_safety` and `bass_effects` tests. The scalar bit and filter-history
oracle, quality transitions, latency and alias tests passed, as did formatting
and strict DSP Clippy. Both kernels retain ordered sums.

| Diagnostic `forge-profile` | Paired Shaper − dry, ms/block | Full chain, ms/block |
|---|---:|---:|
| `03c09ed7` | 4.633526 | 11.354600 |
| Interleaved interpolation `94970e9e` | 3.674581 | 10.584491 |
| Plus paired decimation `da17ff52` | 3.042746 | 10.350009 |

The isolated median Shaper cost fell by 34.3%. The full-chain measurement
is noisier: its final diagnostic maximum was 98.014126 ms. In the ordinary
`forge` workload on `da17ff52`, J1 medians were 27.555× offline, 0.349419 ms
and 3.494% of one core. Heavy medians were 1.013×, 10.050373 ms and 100.504%;
its maximum was 25.550674 ms. Neither the offline J1 target nor reliable
Heavy deadlines have been demonstrated.

## Direct synthesis attribution · `7dd1a3c7`

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/focus_batch.py` ran the
release `forge-profile` and three invocations of the ignored `j1_focus`
test on CPU 3. `nl1-j1focus-7dd1a3c7c1` passed all three invocations,
formatting and strict Clippy for the perf manifest. All 243 measurements
were retained. The direct J1 stereo hash matched `forge-profile`:
`d66df5a80fa88aa87121f6d364e9a32a2c8fb6a7c89a38e8a1a09bffe2478813`.

Reproduce the diagnostic from the T-277 checkout:

```sh
cargo test --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf j1_focus -- --ignored --nocapture --test-threads=1
```

| Median µs per 480-frame block | Run 1 | Run 2 | Run 3 |
|---|---:|---:|---:|
| Direct J1 | 325.00 | 322.32 | 325.64 |
| Moving filter vs bypass | 126.27 | 124.99 | 127.03 |
| Fixed filter vs bypass | 83.01 | 85.15 | 81.39 |
| Modulation with filter bypassed | 89.58 | 88.61 | 87.37 |
| LFO and zero-depth route | 54.51 | 53.09 | 54.49 |
| Moving targets and ramps | 33.67 | 33.20 | 33.47 |

These are paired differences with overlapping work. The filter motion
interaction alone was about 44 µs. The whole 40× offline budget is 250 µs,
so even eliminating that interaction would leave direct synthesis above
budget. The variants are diagnostic only; all acceptance renders retain
the actual four held notes, filter, motion and original workload.

## Exact prewarp reuse · `6fa090c8` · 2026-12-15

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py forgeprewarp`
ran `nl1-forgeprewarp-c92c5d3dbd` on T-277, tree
`4d01be84eed642675c4766d462d1711f2aeedaea`. **262 passed, zero failed,
two ignored.** The debug run omitted the manual focus diagnostic and live
modulation profile. Three release `j1_focus` runs matched all 243 stereo
hashes against `7dd1a3c7`. All 20 frozen files matched (432,416 samples).
Formatting, strict Clippy on the perf manifest, DSP and engine, Forge
alias checks and the engine allocation guards passed. Debug and release
`cargo test --locked -p rizz-dsp --lib -- zdf` exercised the independent
scalar oracle, including unequal rates, staggered cutoffs and resets.
The release version used `--include-ignored --test-threads=1`.

`cargo run --locked --release --manifest-path benches/perf/Cargo.toml -- forge`
gave these ordinary results. Times are callback ms per 480 frames.

| Fixture | Median offline | Median mean | Worst block | Median core |
|---|---:|---:|---:|---:|
| J1 | 31.553× | 0.317580 | 3.687444 | 3.176% |
| Heavy | 0.980× | 10.118748 | 41.512309 | 101.187% |

Direct J1 focus medians were 443.05, 291.32 and 299.91 µs/block. In the
separate `forge-profile` diagnostic, the full-chain worst block was
65.45 ms. The J1 median improved over paired Shaper alone. These noisy
measurements do not establish a Heavy improvement. V13 remains open for
40× J1 throughput and dependable Heavy deadlines.

## Zero-tick gate · `e7d9585c` · 2026-12-15

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py zerogate` ran
`nl1-zerogate-85a588b362` on tree `61a9fa8d606999c19c74e631bc354174d284bc05`.
**Batch failed:** `cargo fmt --check` could not resolve `gate_oracle` via
the standalone Forge harness. `e0714565` adds an explicit test-only path;
`cargo fmt --all -- --check` and `git diff --check` passed there. The
following runtime results are from `e7d9585c`, before the path correction.

123 Rust executions passed, zero failed, two ignored. Both gate oracle
tests passed in debug and release. Strict Clippy passed on DSP and perf.
The release `forge_wobble`, `rt_safety`, `rate_pattern_listen` and
`modulation_inserts` tests passed. The manual focus test ran separately;
the live modulation cost probe remained ignored. All 243 focus hashes
and final cutoff readings matched the prewarp run. The 20 frozen stereo
files still had zero differing samples.

| Ordinary `forge` | Median offline | Median mean ms | Worst ms | Median core |
|---|---:|---:|---:|---:|
| J1 | 33.545× | 0.298315 | 4.322097 | 2.983% |
| Heavy | 1.012× | 9.787447 | 34.284218 | 97.874% |

Direct J1 medians were 281.24, 281.34 and 280.25 µs/block. Median paired
`zero − fixed` cost fell from 54.33 to 33.75 µs across 27 pairs. This
isolates the shared clock and route traversal without filter work. The
separate `forge-profile` full chain measured 15.19 ms median mean and
113.34 ms worst. Heavy still misses deadlines; even direct synthesis
exceeds the 250 µs budget for the whole J1 block at 40×.

## Prepared shared transport sine · `fd884752` · 2026-12-15

`nl1-sineclock-8052e3e530` ran the pristine task tree
`9bfeb919eff9d562adb01c1e9b25afc88982fd92` from
`fd884752ec8398124cf73949ffbc12518ad7fe0d`. The prepared path applies to
shared transport sine sources with a positive tick period. The scalar
comparisons cover absolute grid edges, other clocks, rate-pattern, route
and fine-tuning changes, and live cutoff edits. All three oracle tests
passed in debug and release. Studio independently reviewed the change.

Formatting, strict DSP, engine and standalone perf Clippy, the perf tests,
LFO, rate pattern, transport, Forge, modulation, routing time and allocation
checks passed: 177 Rust test executions, 0 failed, 2 ignored. The ignored
focus diagnostic was also invoked explicitly in release three times. The
243 focus hashes and final cutoff readings matched `7dd1a3c7`. The 20
frozen stereo files had zero changed samples. The direct refresh mask and
the prepared low-pass experiment are outside this comparison.

| Ordinary `forge`, three repetitions | Median offline | Median mean ms | Worst ms | Median core |
|---|---:|---:|---:|---:|
| J1 | 35.883× | 0.271420 | 4.532615 | 2.714% |
| Heavy | 1.052× | 9.903170 | 25.817478 | 99.032% |

The three J1 runs were 34.890×, 35.883× and 35.901×. The direct J1
median fell from 281.24 to 263.53 µs/block and the paired `zero − fixed`
median from 33.75 to 19.70 µs. Heavy's median mean rose slightly from
9.787447 ms. The separate `forge-profile` chain measured 9.864799 ms median
mean and 28.328784 ms worst. Keep the J1 improvement for comparison. J1
remains below 40× and Heavy continues to miss the 10 ms callback deadline.

## Direct refresh and the automation join · 2026-12-15

`nl1-directmask-2489db69ee` tested `31161dde1c5c5e33efea38cbcea13196b7978c2c`
(tree `d44ceee4e492c8ad19dd185c3085129b2a2b208b`). The direct path refreshes
all targets on the first running frame and routed destinations thereafter.
Host hooks still refresh every target. Individual voice ramps advance even
without another target evaluation. The four direct tests and three transport
sine tests passed in debug and release. The batch passed formatting, strict
engine and perf Clippy, RT guards, motion, transport, print, score and timing
checks: 126 test executions passed, 0 failed, 2 ignored. Three explicit
release focus diagnostics matched all 243 reference hashes and cutoff
readings. All 20 frozen stereo files matched exactly.

| Ordinary `forge`, three repetitions | Median offline | Median mean ms | Worst ms | Median core |
|---|---:|---:|---:|---:|
| J1 | 37.964× | 0.262696 | 0.657184 | 2.627% |
| Heavy | 1.011× | 9.507796 | 22.833214 | 95.078% |
| Heavy dry | 1.867× | 5.284636 | 11.372510 | 52.846% |

J1 ran at 38.200×, 37.556× and 37.964×; direct synthesis measured 255.65 µs
per block. All three Heavy passes crossed 10 ms at least once. The separate
`forge-profile` full chain had a median mean of 9.527187 ms and a 25.972125 ms
maximum. These measurements predate percentile reporting and the M4 join.

Joining the task to `800e9fbf` at `e4e5ba1e` exposed a regression: unmodulated
targets can still have plain automation or a mapped rack curve. `06372d26`
keeps per-frame refresh for both. `nl1-automation-2c94f3c8c2` ran
`cargo test --locked -p rizz-engine --lib -- forge_node::direct_oracle:: --test-threads=1`
at `2c94f3c8c2d28e9d92ab53ddb3e8566dcca839ec`: 6 passed, 0 failed. Replacing
only the renderer with `e4e5ba1e` in a private copy failed **both** new
regressions: an unrouted level step and a mapped cutoff interrupted by a
compatible bypass swap. The latter compares both channels against continuous
host control through a wrap. Neither test uses a physical device.

The [Windows worksheet](../handoff/next-level-nl1-windows.md#forge-editing-and-live-cost--v9-and-v13-candidates)
includes the `7bf7a39a` ordinary and 12,000-callback tail commands. Use a
separate record for each integrated build; V13 remains open.

## Prepared low-pass pair · 2026-12-15

`nl1-lowpair-a9747337ef` tested `80450411fbe0b86e26eb1fef6128b02646b8e50e`
(tree `9f6183712aeb9e9d5ababdbc8f70baf0f75e6241`) against the direct refresh
parent. The prepared single-stage low-pass path reuses the denominator only
for equal sanitized cutoff and rate within a frame, with separate channel
histories and the original division. The independent scalar tests and the
generic engine comparison passed in debug and release. The batch passed 150
Rust test executions with 0 failures and 2 ignored. The 243 focused comparisons
and 20 frozen stereo files were exact.

| Ordinary workload | Offline ×, all passes | Median mean ms | Median core | Worst ms |
|---|---|---:|---:|---:|
| J1 | 33.815, 41.246, 40.756 | 0.244107 | 2.441% | 1.073101 |
| Heavy | 1.073, 1.035, 1.030 | 9.341140 | 93.411% | 29.065524 |
| Heavy dry | 1.946, 1.940, 1.952 | 5.150231 | 51.502% | 16.951677 |

Median direct cost fell from 255.65 to 235.97 µs per block and the paired
moving-filter difference from 99.30 to 81.30 µs. J1 exceeded 40× in two
runs, but the first missed. Every Heavy pass exceeded the callback deadline;
the dry case also exceeded it. The separate diagnostic full chain measured
11.510284 ms median mean and 48.383259 ms worst. This run predates the new
percentiles, stereo host handover tests `badc1fc0` and combined preview tree.
Those changes joined the optimization at `90457467` and the integration
candidate at `65353cb6`. Obtain fresh timing evidence for that combination.

## Isolated Shaper history experiment · `c8e3e9c8`

Private experiment from `90457467`. The shaped delay line is mirrored:
write four new phases to both halves instead of rotating 644 doubles per
channel per frame. The input history, decimation order and quality transitions
are unchanged. Independent review identified 10,320 extra bytes per stereo
instance on 64-bit builds, including both cursors. Reset clears the larger
arrays. The scalar reference retains the original rotation and checks logical
history plus the two copies, including signed zeros.

`nl1-shaper-c8e3e9c868` ran `cargo test --locked -p rizz-dsp --lib -- shaper::
--include-ignored --test-threads=1` in debug and with `--release`: 15/15 in
each, including the alias floor, harmonics, 120-frame latency, partitioning,
handover, fade and bitwise scalar checks. `cargo clippy --locked -p rizz-dsp
--all-targets -- -D warnings` passed.

`nl1-window-c8e3e9c868` compiled the baseline and candidate into the same
release test executable in an isolated source archive. The private test
`shaper_compare::compare_histories` used eight processors per variant at
factory defaults, 48 kHz, 480 stereo frames, 32 warmup blocks, then 1,000
paired blocks. The first variant alternated every block. Input synthesis,
buffer copying and comparison were outside the timers. All 7,925,760 output
samples per variant (including warmup) matched bit for bit.

| Eight Shapers only | Median ms | p95 | p99 | p99.9 | Max |
|---|---:|---:|---:|---:|---:|
| Rotating | 3.236874 | 5.516052 | 8.004384 | 12.094335 | 15.483227 |
| Mirrored | 2.894631 | 4.403475 | 7.083206 | 11.463576 | 11.756344 |

The median paired saving was 0.319772 ms. Mirroring won 880/1,000 pairs:
431/500 when measured second and 449/500 when first. Both variants reached
10 ms even in isolation. This measures wall time for eight Shapers, without
Forge, Squash, other graph work or device I/O. Private `2286dac7` adds just
this experiment to the `d6006efb` source for full workload comparisons.

## V13 integrated Linux measurements · `d6006efb` · 2026-12-15

`nl1-gate-d6006efb1b` completed the two commands below at
`d6006efb1b93759949e127154b9ed372f43ab067` **before** PR #4. This is the
rotating Shaper. A successful diagnostic means the measurements were collected.
**V13 remains open.** All three J1 passes missed 40× offline; each met the
5% mean core target. The median was 32.321×. Heavy exceeded the 10 ms period
even on average in each pass, with 774/1,800 callbacks at or above 10 ms.

```sh
cargo run --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf -- forge
cargo test --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf forge_callback_tail -- --ignored --nocapture --test-threads=1
```

48 kHz stereo, 480 frames, 32 warm-up blocks per window. Each ordinary row
contains 600 callbacks. All times in ms, nearest rank (p99.9 equals maximum
at 600). The last three rows independently pool 20 fresh windows per fixture.

| Case | Offline × | Mean | Core % | p95 | p99 | p99.9 | Max | ≥10 ms | Worst pass/block/frame |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| J1 1 | 32.321 | 0.298888 | 2.989 | 0.352788 | 1.779532 | 4.279325 | 4.279325 | 0 | 1/8/19200 |
| Heavy 1 | 0.959 | 10.452010 | 104.520 | 14.917217 | 20.227466 | 36.279629 | 36.279629 | 213 | 1/19/24480 |
| Dry 1 | 1.647 | 5.647172 | 56.472 | 7.208560 | 10.585211 | 12.208242 | 12.208242 | 8 | 1/88/57600 |
| Single-unison 1 | 1.170 | 7.359658 | 73.597 | 10.498600 | 16.114239 | 21.257076 | 21.257076 | 38 | 1/236/128640 |
| Four-per-track 1 | 1.095 | 7.860018 | 78.600 | 10.628042 | 16.592932 | 23.257629 | 23.257629 | 40 | 1/401/207840 |
| J1 2 | 38.502 | 0.256741 | 2.567 | 0.298348 | 0.400808 | 0.666114 | 0.666114 | 0 | 2/143/84000 |
| Heavy 2 | 0.885 | 11.945479 | 119.455 | 20.695498 | 38.191374 | 96.052881 | 96.052881 | 268 | 2/489/250080 |
| Dry 2 | 1.833 | 5.620434 | 56.204 | 7.513649 | 10.479104 | 16.625873 | 16.625873 | 7 | 2/15/22560 |
| Single-unison 2 | 1.204 | 7.348373 | 73.484 | 10.267439 | 14.648742 | 22.084036 | 22.084036 | 36 | 2/445/228960 |
| Four-per-track 2 | 1.289 | 12.689695 | 126.897 | 25.457500 | 42.729680 | 98.472009 | 98.472009 | 326 | 2/571/289440 |
| J1 3 | 31.402 | 0.295414 | 2.954 | 0.401018 | 0.993574 | 6.141758 | 6.141758 | 0 | 3/405/209760 |
| Heavy 3 | 0.927 | 11.000828 | 110.008 | 16.532659 | 21.687617 | 31.767534 | 31.767534 | 293 | 3/423/218400 |
| Dry 3 | 1.711 | 5.460036 | 54.600 | 7.300782 | 11.157328 | 15.999853 | 15.999853 | 8 | 3/167/95520 |
| Single-unison 3 | 1.450 | 7.747799 | 77.478 | 11.830382 | 20.001751 | 34.840697 | 34.840697 | 52 | 3/219/120480 |
| Four-per-track 3 | 1.317 | 8.279839 | 82.798 | 11.742820 | 16.500287 | 23.876699 | 23.876699 | 69 | 3/349/182880 |
| J1 pooled | — | — | — | 0.404055 | 1.353395 | 4.466331 | 10.480452 | 2 | 4/142/83520 |
| Heavy pooled | — | — | — | 15.083310 | 24.274155 | 44.186872 | 96.168526 | 3763 | 2/431/222240 |
| Dry pooled | — | — | — | 9.068358 | 14.849160 | 30.567758 | 46.748383 | 421 | 7/574/290880 |

Pass starts at one. Block starts at zero after warm-up. Frame starts at zero
including warm-up. The inclusive count is diagnostic; production uses a
strict deadline comparison. The dry outliers warrant separate investigation.
Wall-clock samples alone cannot assign the excess to DSP or scheduling.

## Heavy callback thread profile · `d6006efb` · Linux

`nl1-thread-d6006efb1b` measured five rotated passes of `forge-profile`
in a private release archive of the same revision. Each workload had 32
warm-up blocks, then 600 timed calls per pass at 48 kHz / 480 frames.
The probe sampled `CLOCK_THREAD_CPUTIME_ID` outside the `process_block`
wall timer. `RUSAGE_THREAD` counters and endpoint CPU IDs bracketed both.
The slightly wider CPU interval can give small negative wall-minus-CPU
differences. These are instrumented diagnostics, separate from the gate.

| Workload | Wall ≥10 ms | CPU ≥10 ms | Wall ≥10, CPU <10 | Both ≥10, no observed event |
|---|---:|---:|---:|---:|
| Dry | 42 | 3 | 39 | 0 |
| Shaper | 139 | 70 | 69 | 28 |
| Squash | 62 | 5 | 57 | 0 |
| Full chain | 349 | 234 | 115 | 119 |
| J1 | 0 | 0 | 0 | 0 |

Each row covers 3,000 calls. Every wall-only overrun coincided with an
involuntary switch. In 119 full-chain overruns the thread itself consumed
at least 10 ms with no recorded context switch, page fault or change of CPU
between observations. A scheduling fix alone would leave a processing-time
problem on this host. The counters cannot exclude events outside the guest.

| Full chain (ms) | p50 | p95 | p99 | p99.9 | Max |
|---|---:|---:|---:|---:|---:|
| Wall | 9.346001 | 10.709715 | 13.872684 | 33.862127 | 41.103674 |
| Thread CPU | 9.322034 | 10.229570 | 11.902976 | 13.733508 | 14.843551 |

The worst elapsed block (pass 5, block 380, frame 197760) used 10.104602 ms
of CPU and recorded 12 involuntary switches. The worst CPU block was 382
in the same pass. Median paired mean CPU differences versus Dry were
3.092376 ms for Shaper, 1.132703 ms for Squash and 4.297704 ms for both.
These include graph overhead. Each workload produced a single stereo hash
across its five passes. The baseline trace SHA-256 is
`40ae0120b145afe6e4000c904f61f5a7cf21830933d9de4000f697685efb23db`.

## Full-engine mirrored history comparison · `2286dac7` · Linux

`nl1-thread-2286dac7cb` used the same instrumentation, workload order and
sample counts as `nl1-thread-d6006efb1b`. `trace_compare.py` rechecked both
source trees, script and probe identities, regenerated both summaries and
matched the five interleaved stereo BLAKE3 hashes across revisions. Each
of the 25 windows per build also passed the engine's offline/live comparison.
Trial trace SHA-256:
`c22064f77c22bc20bc74fcdada4ade3db68b0fe4efb38e6e4363c2070d62186b`.

| Workload | Wall ≥10 ms | CPU ≥10 ms | Wall ≥10, CPU <10 | Both ≥10, no observed event |
|---|---:|---:|---:|---:|
| Dry | 66 | 8 | 58 | 1 |
| Shaper | 165 | 60 | 105 | 13 |
| Squash | 53 | 3 | 50 | 0 |
| Full chain | 283 | 83 | 200 | 42 |
| J1 | 0 | 0 | 0 | 0 |

| Full chain (ms) | p50 | p95 | p99 | p99.9 | Max |
|---|---:|---:|---:|---:|---:|
| Wall | 8.910494 | 11.066084 | 18.068573 | 35.645221 | 47.869543 |
| Thread CPU | 8.872362 | 9.656904 | 11.332985 | 15.447001 | 17.541980 |

Full-chain thread CPU reached 10 ms on 83/3,000 blocks, down from 234.
Elapsed overruns fell from 349 to 283, but p99 wall time rose from 13.872684
to 18.068573 ms. The worst elapsed block (pass 3, block 340, frame 178560)
used 9.866604 ms CPU and registered five involuntary switches. Of 200
wall-only overruns, 199 coincided with involuntary switches. The other
(pass 1, block 372) registered five voluntary switches and five minor faults.
The two full runs were sequential and even Dry changed from 42 to 66 wall
overruns, so comparisons of the tails include host variation.

Median paired CPU cost above Dry fell from 3.092376 to 2.694265 ms for
Shaper and from 4.297704 to 3.831943 ms for the full chain. The CPU saving
supports further evaluation. Keep the revision private: the extra history
requires 10,320 bytes per stereo instance, and both upper CPU and wall
percentiles still exceed the period. A separate in-place reset trial at
`383a2add` covers the ring boundary and first block after a reset.

## Reset cost and stereo replay · private `383a2add`

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/focus_check.py reset 383a2add1411dcab316c847f9742d90ffe7363a6`
completed as `nl1-reset-383a2add14` (tree `9f4d013c9ad9b793e38e0f94d0e335f3ea1f4948`).
Both Shaper suites passed 16/16, including resets after 160, 161 and 162
samples. Strict Clippy passed. The last command used a disposable archive
with the `d6006efb` Shaper as the reference and an injected release probe.

```sh
cargo test --locked -p rizz-dsp --lib -- shaper:: --include-ignored --test-threads=1
cargo test --locked --release -p rizz-dsp --lib -- shaper:: --include-ignored --test-threads=1
cargo clippy --locked -p rizz-dsp --all-targets -- -D warnings
cargo test --release --locked -p rizz-dsp --lib -- shaper_reset::reset_then_replay --exact --nocapture --test-threads=1
```

The paired test passed in both bank construction orders. Each order had
32 warmups and 512 measured pairs. Reset and processing order alternated
independently. Each bank contained eight stereo processors at 48 kHz, with
480 frames per block and default parameters. Including warmups, all
4,177,920 stereo frames matched the reference bit for bit and were finite.
Object size rose from 16,936 to 27,256 bytes per processor (+82,560 bytes
across the bank). Times are elapsed, nearest rank over 1,024 pairs.

| Eight processors | p50 | p95 | p99 | p99.9 | Max |
|---|---:|---:|---:|---:|---:|
| Reference reset (µs) | 2.565 | 7.734 | 11.130 | 20.479 | 30.658 |
| Mirrored reset (µs) | 4.428 | 13.484 | 20.879 | 44.644 | 243.544 |
| Reference first block (ms) | 3.203000 | 4.698393 | 10.299800 | 16.901447 | 20.600453 |
| Mirrored first block (ms) | 2.860412 | 4.181287 | 9.339037 | 18.488079 | 29.292904 |

Mirrored resets were slower in 869 pairs (median added cost 1.722 µs).
The first block was faster in 466/512 and 463/512 pairs respectively
(pooled median saving 0.339448 ms), but still reached 10 ms eight times
versus eleven on the reference. The worse maximum and p99.9, reset outlier
and extra memory warrant keeping this change private. These measurements
compare the entire mirrored change against the original, so they cannot
isolate the effect of clearing history in place. V13 remains open.

Probe SHA-256: `bc5b160259193e88e04a618bebc5ea29348bcf34a39dc6f124cd15090e4dbd9b`.
Raw log SHA-256: `1ef614886e5bda8ff15e9d0116932e87c8ca7dc42fa41c5005cb5e65f14c62ee`.

## Combined AA checkpoint · `a505d58a`

`a505d58a5874388354e960f6a8b01bfc0d49461a` includes both PR #4 and the
V13 Low pair. All three J1 windows met the 5% mean-core limit. None met
the 40× offline requirement: 38.114×, 37.328× and 37.434×. Heavy reached
10 ms on 90, 54 and 354 of the respective 600 calls (498/1,800). The
[full table](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7755731599)
includes dry, single-unison, four-per-track and the worst callback positions.

```sh
cargo run --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf -- forge
cargo test --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf forge_callback_tail -- --ignored --nocapture --test-threads=1
```

Separate pooled diagnostic at 48 kHz / 480 frames, nearest rank in ms.
Each fixture has 20 fresh windows of 32 warm-up and 600 measured callbacks.

| Fixture | p95 | p99 | p99.9 | Max | ≥10 ms / 12,000 |
|---|---:|---:|---:|---:|---:|
| J1 | 0.331960 | 0.725883 | 4.490226 | 22.084580 | 2 |
| Heavy | 12.785934 | 20.194316 | 33.471989 | 50.293521 | 2,384 |
| Dry | 7.468715 | 11.861725 | 19.753827 | 67.211309 | 220 |

The counts include equality. The production deadline uses a strict comparison.
These are elapsed times, not measurements of device xruns. V13 remains open.

### Windows comparison at the same revision · `a505d58a`

The [Windows operator's 15 ordinary and three pooled rows](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7758734653)
were collected on Windows 11 build 26300, i7-14650HX, rustc 1.100.1 MSVC,
release, with compilation idle. Linux re-parsed both hosts' rows using the
same fixture, window size, nearest-rank, deadline-count, mean/core and
worst-frame checks. This is a review of the supplied measurements.

| Windows J1 pass | Offline | Mean ms | Core | ≥10 ms / 600 |
|---|---:|---:|---:|---:|
| 1 | 51.351× | 0.149291 | 1.493% | 0 |
| 2 | 50.413× | 0.168764 | 1.688% | 0 |
| 3 | 60.601× | 0.154372 | 1.544% | 0 |

| Windows pooled | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms / 12,000 |
|---|---:|---:|---:|---:|---:|
| J1 | 0.212800 | 0.295300 | 0.510900 | 0.885100 | 0 |
| Heavy | 6.963900 | 8.812800 | 10.521000 | 13.275200 | 35 |
| Dry | 4.068600 | 5.651900 | 6.828600 | 7.230500 | 0 |

Windows J1 met both performance targets in 3/3 ordinary windows. Heavy's
ordinary means were 5.996180, 5.698641 and 6.067614 ms, with one deadline
miss in 1,800 calls. The separate pooled miss rates were 0.292% on Windows
and 19.867% on Linux. Hardware and runtime conditions differ. The Heavy
deadline remains open. These harness timings do not measure physical audio
delivery. The later `7607e14c` build needs its own Windows measurements.

SHA-256 of the two verbatim fenced blocks, LF endings including final LF:
ordinary `a635b3a5c79f62615b3db5cfcfbfc9f196ef627e70c6682cdad603441d32e02b`;
pooled `84cbedb997bd519f9383e72f888ca79db68f33bad1812f92038d0ca02d65b15f`.

## Shared frontend checkpoint · `7607e14c`

Linux, 48 kHz, 480 frames per callback. The [18 ordinary and pooled
rows](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7758547168)
used the two release commands above. J1 offline 38.746× / 41.098× / 39.967×,
mean core 2.465% / 2.901% / 2.478%. One run reached both targets. Heavy
reached 10 ms on 181 / 217 / 210 of 600 calls (608/1,800).

| Fixture | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms / 12,000 |
|---|---:|---:|---:|---:|---:|
| J1 | 0.323565 | 0.482950 | 3.399114 | 9.435413 | 0 |
| Heavy | 14.830055 | 23.279300 | 43.581077 | 67.370516 | 4,065 |
| Dry | 7.702272 | 12.598105 | 25.060107 | 59.883941 | 239 |

These are independent elapsed-time windows. The 39.967× median remains
below 40×. Heavy misses the deadline even on average in all three ordinary
windows. Neither private optimization trial is included in this pin.

## Direct-input trial · `eb2b94fc` · 2026-12-16

**Keep private.** In the three ordinary release runs J1 met the ≤5% core
budget each time but missed 40× each time. Heavy averaged more than the
10 ms deadline in all three runs. The elapsed windows below are independent
of the `7607e14c` windows and do not establish a speedup.

| Fixture / pass | Offline × | Mean ms | Core % | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms / 600 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| J1 / 1 | 35.933 | 0.297009 | 2.970 | 0.388144 | 1.247543 | 4.375001 | 4.375001 | 0 |
| J1 / 2 | 38.266 | 0.407392 | 4.074 | 0.723708 | 3.612370 | 15.292682 | 15.292682 | 2 |
| J1 / 3 | 39.798 | 0.241776 | 2.418 | 0.271665 | 0.300961 | 0.579328 | 0.579328 | 0 |
| Heavy / 1 | 1.002 | 10.286619 | 102.866 | 14.382897 | 18.036783 | 28.152801 | 28.152801 | 184 |
| Heavy / 2 | 0.995 | 10.485809 | 104.858 | 16.188573 | 22.171338 | 34.686595 | 34.686595 | 192 |
| Heavy / 3 | 0.925 | 10.467638 | 104.676 | 15.061524 | 22.451832 | 39.690560 | 39.690560 | 191 |

Pooled diagnostics, 20 × 600 callbacks each, nearest rank:

| Fixture | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms / 12,000 |
|---|---:|---:|---:|---:|---:|
| J1 | 0.335035 | 0.643550 | 3.833113 | 8.467919 | 0 |
| Heavy | 13.327917 | 18.230774 | 27.577238 | 48.102854 | 2,798 |
| Dry | 7.845158 | 11.510070 | 18.579462 | 45.676299 | 205 |

`nl1-directmask-dcfec209be` on tree `bb48311f6eeb0a5be261fde55d6449d8a716225a`:
141 test executions passed, three ignored. Engine and perf strict Clippy,
debug and release Forge nodes, automation, host handover, stereo, RT safety,
transport, routing time and rate-pattern checks passed. The 20 stereo files
and all 243 focus identities matched. Log SHA-256
`aecf22250f3e8767d0d76bba4fed921496ce0c80eaa30f2f11bc83a6dd42b2a2`.

## Packet Shaper diagnostic · `143d989b` · 2026-12-16

Compared `7607e14c` → packet → packet → `7607e14c` with an instrumented
engine. Each pass has 3,000 observations per fixture. The independent audit
recomputed the quantiles and counters from all 60,000 observations; all five
stereo fingerprints matched across four passes. Receipt SHA-256
`d43c216dbf4bcf928795136d0fae09a660dc9c8a899de67468f9c70002ab987a`.

| Fixture / build | Mean ms | p95 ms | p99 ms | p99.9 ms | Max ms | Wall ≥10 ms / 6,000 | CPU ≥10 ms / 6,000 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Chain / base | 9.370031 | 10.705199 | 13.571832 | 20.310529 | 26.630574 | 547 | 354 |
| Chain / packet | 7.726979 | 8.740538 | 11.303478 | 15.991482 | 23.419551 | 130 | 73 |
| J1 / base | 0.247206 | 0.287526 | 0.320869 | 0.428550 | 2.319398 | 0 | 0 |
| J1 / packet | 0.284397 | 0.316751 | 0.899478 | 6.541687 | 18.128437 | 2 | 0 |

Chain mean wall time fell 17.54%, with 76.23% fewer misses. The two J1
misses in the candidate windows both used less than 10 ms of thread CPU.
The two chain-only comparisons after subtracting Squash improved by median
1.554005 and 1.564516 ms wall time. Keep the packet trial private pending
uninstrumented release windows, engine regressions and review. Heavy still
needs consistent deadline compliance.

### Uninstrumented release check · `143d989b` · 2026-12-16

`nl1-packet-accept-143d989ba2` used a clean archive of `143d989ba2a016838f6f79c4f8f74d6227018de7`
on `7607e14c`, rustc `20ddd017`, `CARGO_PROFILE_RELEASE_DEBUG=0`. Release
Clippy (`-p rizz-dsp -p rizz-engine --all-targets -- -D warnings`) passed.
The Shaper, oscillator and wavetable tests passed 30/30. The engine tests
`bass_effects`, `modulation_inserts`, `wobble_inserts`, `forge_wobble`,
`rt_safety`, `routing_time` and `transport` passed 77 with one ignored cost
profile. The external `forge_ab` probe passed and all 20 stereo files matched
the frozen reference above (432,416 channel samples). The pooled timing test
also passed its measurement checks. Totals: 109 passed, 0 failed, 1 ignored.

```sh
cargo run --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf -- forge
cargo test --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf forge_callback_tail -- --ignored --nocapture --test-threads=1
```

48 kHz, 480 frames, 32 warmups, nearest rank. Each ordinary row measures
600 callbacks. Pooled rows use 20 separate 600-callback windows each.

| Fixture / pass | Offline × | Core % | Mean ms | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| J1 / 1 | 39.300 | 2.546 | 0.254604 | 0.317311 | 0.365199 | 0.482858 | 0.482858 | 0 |
| J1 / 2 | 39.853 | 2.457 | 0.245744 | 0.292019 | 0.400792 | 0.773602 | 0.773602 | 0 |
| J1 / 3 | 30.694 | 2.670 | 0.267012 | 0.350747 | 1.003962 | 1.552852 | 1.552852 | 0 |
| Heavy / 1 | 1.182 | 83.248 | 8.324779 | 11.158497 | 15.275516 | 22.416890 | 22.416890 | 51 |
| Heavy / 2 | 1.112 | 81.954 | 8.195412 | 10.531946 | 13.006478 | 18.073874 | 18.073874 | 46 |
| Heavy / 3 | 1.184 | 84.671 | 8.467098 | 12.402894 | 18.798654 | 28.992848 | 28.992848 | 68 |
| J1 / pooled | — | — | — | 0.328836 | 0.702255 | 3.865760 | 7.108723 | 0 |
| Heavy / pooled | — | — | — | 11.164991 | 15.529105 | 25.369162 | 55.316975 | 988 |
| Dry / pooled | — | — | — | 7.527460 | 10.800982 | 21.829148 | 31.597092 | 166 |

Compared with the earlier `7607e14c` gate, Heavy misses fell from 608 to
165 per 1,800 ordinary callbacks and from 4,065 to 988 per 12,000 pooled
callbacks. These runs occurred at different times; the ABBA comparison above
better isolates the Shaper change. Heavy still missed in every ordinary pass.
J1 runs without inserts and needs a separate throughput improvement. All
three passes met the ≤5% mean budget; none reached 40× offline. V13 stays
open. Measurements SHA-256 `7271835e63caa75b579b7e6e7574301eefdf9cbc0190e5ddb0ab011ea49be108`.

## J1 sample checks · isolated `7607e14c` · 2026-12-16

**Reject both changes.** `nl1-j1-limits-7607e14c52` tried a fast in-range
branch before the prepared low-pass limiter (`low`) and bit-based classification
of stereo samples in Forge (`clean`). The standalone release comparison
visited all 4,294,967,296 binary32 encodings, pairing each with its bitwise
complement. Output bits and invalid-sample counters matched the original
functions. The counter started at 10 or `u64::MAX - 1` depending on input.

Four isolated release builds ran the ignored `j1_focus` test on CPU 3. Each
build occupied each position once and each ordered pair of distinct builds
occurred once as neighbors within a pass. Rechecked 23 log hashes, all 1,296
stereo fingerprints and cutoff readings against `7dd1a3c7`, 144 case medians
and five paired timing contrasts. J1 values below are medians of nine direct
measurements per pass in µs per 480 frames. The paired column is the median
of the four differences from the baseline in the same pass.

| Build | Pass 1 | Pass 2 | Pass 3 | Pass 4 | Paired Δ µs | Faster |
|---|---:|---:|---:|---:|---:|---:|
| Base | 242.9561 | 236.8096 | 240.2794 | 233.9087 | — | — |
| Low | 232.5140 | 237.1385 | 275.7090 | 232.3744 | −0.60270 | 2/4 |
| Clean | 241.1808 | 240.7762 | 241.0178 | 236.2991 | +1.56440 | 1/4 |
| Both | 254.1365 | 253.7712 | 253.1791 | 254.0726 | +14.93065 | 0/4 |

The combined path exceeded the entire 250 µs budget for 40× in every pass
before host overhead. Neither individual change gave consistent savings.
Summary SHA-256 `f68b98ef8a857de7430788c32df14fe51289a7b282b7f4f64ee0295a5dafd747`.

## Pressure Lock preview · `5cb2f0dc`

All three J1 windows met both targets. Heavy exceeded the 10 ms deadline
in each ordinary window and in 1,259/12,000 pooled callbacks. This pin
uses the same production engine as `7607e14c`; the timing change is run
variation. [All 18 measurements](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7773042100)
include the worst pass, block and frame. Commands at 48 kHz / 480 frames:

```sh
cargo run --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf -- forge
cargo test --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf forge_callback_tail -- --ignored --nocapture --test-threads=1
```

| Window | Offline × | Mean ms | Core % | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| J1 1 | 41.190 | 0.238478 | 2.385 | 0.272799 | 0.300040 | 0.433779 | 0.433779 | 0/600 |
| J1 2 | 40.953 | 0.240517 | 2.405 | 0.274561 | 0.302593 | 0.317192 | 0.317192 | 0/600 |
| J1 3 | 41.594 | 0.245603 | 2.456 | 0.290792 | 0.316901 | 0.463483 | 0.463483 | 0/600 |
| Heavy 1 | 0.993 | 10.609358 | 106.094 | 13.269002 | 17.679715 | 27.732011 | 27.732011 | 325/600 |
| Heavy 2 | 0.934 | 10.423802 | 104.238 | 14.181233 | 21.930688 | 63.139057 | 63.139057 | 163/600 |
| Heavy 3 | 1.049 | 9.403332 | 94.033 | 11.502368 | 16.690879 | 22.966417 | 22.966417 | 52/600 |
| J1 pooled | — | — | — | 0.300349 | 0.354560 | 0.812534 | 5.701507 | 0/12000 |
| Heavy pooled | — | — | — | 11.005252 | 13.809418 | 20.550081 | 38.575267 | 1259/12000 |
| Dry pooled | — | — | — | 6.257673 | 8.654439 | 14.556840 | 31.712866 | 61/12000 |

## Forge offline CPU sampling · `7607e14c` · 2026-12-16

The disposable Linux x86-64 release probe `nl1-forge-pc-7607e14c52`
sampled the rendering thread on CPU 3. `crates/` and `benches/perf/`
match `5cb2f0dc`. Only the benchmark export included the timer and signal
handler. Each fresh plan rendered 32 warm-up blocks, then 600 measured
blocks of 480 frames. Setup, warm-up, symbolization and hashing were
outside the sampled interval. The first admission stopped before compiling
at 10.8 GiB free. The admitted job used 11.33 GiB free at submission.

```sh
python3 -B /tmp/opencode/nl1-8894eaf/two-astra/pc_admit.py --admit
python3 -B /tmp/opencode/nl1-8894eaf/two-astra/audit_forge_pc.py --save
```

All **100 stereo BLAKE3 fingerprints** (96 J1, four dry) matched the
prior thread trace. The audit reconciled 645 distinct executable addresses,
six logs and all 6,652 sampled instruction pointers. For inlined code it
charged the first RizzDAW crate frame if present. The percentages include
unresolved observations in the denominator.

| Location | J1, 3,505 samples | Dry, 3,147 samples |
|---|---:|---:|
| `forge/tables.rs` | 14.35% | 34.95% |
| `forge/osc.rs` | 3.54% | 21.10% |
| `forge_node.rs` | 23.08% | 11.57% |
| `zdf/low_pair.rs` | 17.18% | 11.57% |
| System math library | 24.28% | 10.33% |

The thread CPU timer requested 1,009 / 1,237 / 1,483 / 1,103 µs. Signals
arrived about every 4 ms in each group. The timer reported 8,215 coalesced
expirations for J1 and 7,459 for dry. These are sampler overruns. Do not
interpret them as audio misses or count them as additional observations.
The dry table share was 33.67–36.52% across groups. This supports testing
shared wavetable reads for unison. J1 uses a single carrier and needs
separate attention. Of 851 J1 math samples only 352 resolved to `tanhf`;
352 had no exported name. Do not charge all library time to saturation.

Profile SHA-256 `eb7f4d8dd44ce1868d8afc52517871b8c07e63d7c33d96d15a02947dcc8dcd15`;
file audit `bb0093b59235fa44d71ca08252f0079f49c18837f165282e8aa2ba0737ab9550`.

## Held wavetable reads · paired offline windows · 2026-12-16

`630bf63f` reborrows two adjacent rows from the current polynomial table
when every unwarped lane has the same mip pair and the carrier step and
stack controls match. The phases, fractions, order of stereo accumulation,
power sums and coherence history stay per lane or oscillator. The first
trial made a single-carrier read invalidate the stack key. This regression
ruled out that revision. `f171201c` isolates the solo mip and uses the
two-row path for a held solo rate as well. Fractional morphs, large banks,
exact mips and warped reads use the original interpolation path.

Each trial compared with a fresh `7607e14c` build on one Linux core. For
each fixture: three AB and three BA pairs in rotating fixture order. Every
process rendered nine J1 windows or one Dry or Heavy window, with fresh
plans, 32 warm-up blocks and 600 measured blocks of 480 frames per window.
Wall and thread CPU clocks surrounded only `render_into`. Values below
are medians of the six process medians, in µs per block. The paired column
is the median of the six within-pair trial minus base differences.

| Trial / fixture | Wall base → trial | Paired wall | CPU base → trial | Paired CPU | Faster on both |
|---|---:|---:|---:|---:|---:|
| `630bf63f` J1 | 242.632 → 257.949 | +15.023 | 241.345 → 257.015 | +17.241 | 0/6 |
| `630bf63f` Dry | 5230.093 → 4401.363 | −882.517 | 5103.588 → 4288.437 | −872.750 | 6/6 |
| `630bf63f` Heavy | 9315.951 → 8522.278 | −774.468 | 9242.372 → 8482.927 | −741.720 | 6/6 |
| `f171201c` J1 | 241.881 → 231.929 | −9.183 | 240.174 → 231.670 | −9.871 | 6/6 |
| `f171201c` Dry | 5035.618 → 4139.326 | −881.909 | 4972.346 → 4061.515 | −896.260 | 6/6 |
| `f171201c` Heavy | 9385.044 → 8328.175 | −1047.681 | 9246.963 → 8252.389 | −1011.004 | 6/6 |

In both jobs, 15 release DSP tests passed, none ignored. Release Clippy
passed for DSP library and tests. All 24 printed Sync/Mirror spectral pairs
showed 16.82–55.67 dB alias reduction with ≤0.20 dB harmonic change. Both
audits checked 41 log digests and all 132 stereo windows against the frozen
J1, Dry and Heavy fingerprints. The revised J1 process medians ranged from
229.50 to 235.28 µs wall. These offline windows cannot establish callback
deadlines; both trials are private.

Local reproduction: `python3 -B /tmp/opencode/nl1-8894eaf/two-astra/forge_probe.py
--submit <revision>` in a fresh evidence directory, then `python3 -B
/tmp/opencode/nl1-8894eaf/two-astra/audit_forge_pairs.py <revision>`.
Each archived job contains the exact Rust probe and Python runner.

- `630bf63f19478a596093e959edb0f1d16062dd2c`: summary SHA-256
  `2f45fc9c8d8d737a08eae868e64bb3d5a92bc30d52a32b7b62e6f4b8c3e9a522`,
  audit `f37602e79708efb26fcd6551705837fbef1ead2d931380c6851e4cbdbd714be3`.
- `f171201cdbc49254a13831fea44eace2d37b8209`: summary SHA-256
  `cb7102a110bd8c06939d392d751fca93196d2a06e2e71ba09238a461216d047a`,
  audit `003d4647a0639c0323ed6cf27e92fb9b38283a8b1f016284f0ff687561048268`.

## Held carriers · uninstrumented release · `f171201c` · 2026-12-16

`nl1-mip-release-f171201cdb` used an isolated Linux archive of
`f171201cdbc49254a13831fea44eace2d37b8209`, tree
`a9cd246c5c1e5c71f4722b55036522bc8ef79b2b`, `CARGO_PROFILE_RELEASE_DEBUG=0`.
All nine stages completed: **124 tests passed, one ignored** (the separate
live modulation cost profile). The external test harnesses were added only
to the archived integration tests. The benchmark ran without either probe.
The 20 frozen files matched across all 432,416 channel samples. Under the
allocation guard the 64-frame reference also matched 256/480/512/4096 with
a mid-ramp handover and two jumps at unison 1, 2, 7 and 16. Reference BLAKE3
`2bf966553d6f91e4580415afbe5b4ab0961ce1873155e9d2152e2f819e52fb22`.

```sh
rustc -vV
cargo fmt --all -- --check
cargo clippy --locked --release -p rizz-dsp -p rizz-engine --all-targets -- -D warnings
cargo test --release --locked -p rizz-dsp --lib -- forge::osc:: forge::tables:: zdf:: --nocapture --test-threads=1
cargo test --release --locked -p rizz-engine --lib -- forge_node:: --test-threads=1
cargo test --release --locked -p rizz-engine --test bass_effects --test modulation_inserts --test wobble_inserts --test forge_wobble --test rt_safety --test routing_time --test transport --no-fail-fast -- --test-threads=1
cargo test --release --locked -p rizz-engine --test forge_ab --test forge_partitions --no-fail-fast -- --nocapture --test-threads=1
cargo run --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf -- forge
cargo test --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf forge_callback_tail -- --ignored --nocapture --test-threads=1
```

At 48 kHz, 480 frames, 32 warmups, 600 callbacks per ordinary row and
12,000 per pooled row. Times are wall milliseconds; percentiles use nearest
rank. J1 passed both targets 3/3. Heavy missed on 62/1,800 ordinary and
612/12,000 pooled callbacks. V13 remains open.

| Fixture / pass | Offline × | Core % | Mean ms | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| J1 / 1 | 42.816 | 2.310 | 0.231007 | 0.266477 | 0.295872 | 0.358539 | 0.358539 | 0 |
| J1 / 2 | 43.422 | 2.321 | 0.232147 | 0.274382 | 0.301521 | 0.396340 | 0.396340 | 0 |
| J1 / 3 | 42.452 | 2.285 | 0.228524 | 0.271897 | 0.308987 | 0.396670 | 0.396670 | 0 |
| Heavy / 1 | 1.193 | 82.978 | 8.297823 | 9.038326 | 11.027816 | 17.667979 | 17.667979 | 10 |
| Heavy / 2 | 1.171 | 84.428 | 8.442814 | 9.790368 | 11.334920 | 12.577377 | 12.577377 | 28 |
| Heavy / 3 | 1.197 | 85.288 | 8.528793 | 9.654745 | 12.219698 | 16.336976 | 16.336976 | 24 |
| J1 / pooled | — | — | — | 0.281502 | 0.352167 | 2.863851 | 7.425678 | 0 |
| Heavy / pooled | — | — | — | 10.024062 | 12.203288 | 19.060875 | 28.905976 | 612 |
| Dry / pooled | — | — | — | 4.783380 | 6.046467 | 9.253717 | 16.250344 | 9 |

Measurements SHA-256 `b67f0bb3b7fa0991db810289c703d43b8e15321d5b125ab79390777df46a9088`;
audit `90deac69ccf67c1f9250c73b50e31d5dbc398af2826c53f353e3ee0c6f8af832`.
`bash scripts/check-windows-targets.sh msvc` passed on Linux at the trial
pin, including DSP production and test targets. Log SHA-256
`8cc12f4cdbdaf64b74088717742276c719b887f1fdff7e2e9ac47c88b8b9c4e8`.

## Held carriers plus packet Shaper · diagnostic `386acf27` · 2026-12-16

Private merge `386acf273c2eb28c8fc1db185ca539d1a3fe7f4d` adds exactly
the two Shaper files from `143d989b` to `f171201c`. `nl1-mip-packet-386acf273c`
used the prior `thread_probe.rs` and `thread_trace.py` in a disposable
`forge-profile` build. `cargo test --manifest-path ../../Cargo.toml --release
--locked -p rizz-dsp --lib -- shaper:: forge::osc:: forge::tables::
--test-threads=1` from `benches/perf` passed 31 tests. Order: held carriers,
combined, combined, held carriers. Each pass measured five fixtures, five
windows per fixture. The independent audit recalculated all 60,000 callback
observations and matched 100 stereo fingerprints to the prior five fixtures.

| Heavy, 6,000 callbacks per build | Mean ms | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms |
|---|---:|---:|---:|---:|---:|---:|
| Held / wall | 8.599395 | 10.001759 | 11.772804 | 14.859243 | 40.120625 | 303 |
| Combined / wall | 6.789385 | 7.544898 | 9.383268 | 13.063392 | 16.106587 | 33 |
| Held / thread CPU | 8.507199 | 9.838463 | 10.704177 | 11.745169 | 12.801570 | 186 |
| Combined / thread CPU | 6.731868 | 7.287276 | 8.734012 | 9.626154 | 13.416783 | 4 |

29 of 33 combined wall misses had less than 10 ms of thread CPU. Keep all
33 in the count. The combined J1 median was 43.478× offline, no misses in
6,000 callbacks. The uninstrumented run below used a fresh archive.
Measurements SHA-256 `26ff0cb25f59819d85e47eb9788ee09b90b1f781c7a5860013e7e3a6f08d6290`;
audit `2f99bbde3549121153cea1f997e184a365f7afc7a36271b1572135cd45544aa5`.

### Heavy deadline attribution

Replayed the four raw traces using `late_combined.py`. Count each callback
once per column if its per-thread counter increased. A change in CPU between
endpoints establishes a migration; equal endpoints can conceal a round trip.
Events overlap. The CPU clock surrounds the wall timer, so differences near
zero can be slightly negative.

| Combined Heavy | Callbacks | Involuntary switch | CPU changed | Minor fault | Median wall − CPU ms |
|---|---:|---:|---:|---:|---:|
| All | 6,000 | 1,467 | 11 | 3,037 | −0.000916 |
| Wall ≥10 ms | 33 | 32 | 3 | 20 | 4.001262 |
| Wall ≥10 ms, CPU <10 ms | 29 | 29 | 3 | 19 | 4.063690 |
| Both ≥10 ms | 4 | 3 | 0 | 1 | 0.117924 |

No late callback recorded a voluntary switch or a major fault. One exceeded
10 ms of CPU without any recorded event. Minor faults occurred in 3,037
combined callbacks versus five with held carriers alone. The counters
cannot locate the faulting instruction or prove the cause of a miss.
All misses remain in the deadline result. Per-callback receipt SHA-256
`a83572f0c79197382ae454abc426182cdb00eb187d486d9bf9fad036dc5cccce`.

The benchmark writes each callback to a new stereo slice, while warmup
only touches the first 480 frames. A 32-callback span writes exactly 30
4 KiB pages of output (`32 × 480 × 2 × 4` bytes). In passes 2–5 of each
combined trace, 119/120 nonoverlapping 32-callback spans within blocks
`[96,576)` recorded exactly 30 minor faults. The other span recorded 33.
This pattern warrants a first-touch control outside the acceptance run.

## Combined private release · `386acf27` · 2026-12-16

`nl1-combined-release-386acf273c`, tree `7bf56f2ec8a0c52ce2793518fdc0770add07853c`,
used the nine `f171201c` commands above, adding `shaper::` after `zdf::`
in the DSP test filter. Verified both parents and exact four blobs, with
unchanged benchmark entry points. Results: 43 DSP, 17 hosted, 77 integration,
two oracle and one pooled test passed; one cost profile ignored. Strict
Clippy and formatting passed. The 24 alias results, 20 frozen stereo files
and all allocation-guarded partitions matched the held-carrier run.

| Fixture / pass | Offline × | Core % | Mean ms | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| J1 / 1 | 20.601 | 2.639 | 0.263864 | 0.334815 | 0.586383 | 0.996991 | 0.996991 | 0 |
| J1 / 2 | 37.647 | 2.424 | 0.242432 | 0.275062 | 0.302774 | 0.508159 | 0.508159 | 0 |
| J1 / 3 | 44.030 | 2.312 | 0.231194 | 0.309879 | 0.344642 | 0.427426 | 0.427426 | 0 |
| Heavy / 1 | 1.298 | 80.201 | 8.020093 | 12.481867 | 24.395806 | 35.092521 | 35.092521 | 56 |
| Heavy / 2 | 1.287 | 68.054 | 6.805445 | 7.438577 | 9.266087 | 19.447102 | 19.447102 | 5 |
| Heavy / 3 | 1.489 | 70.305 | 7.030546 | 8.791270 | 12.666310 | 20.454381 | 20.454381 | 16 |
| J1 / pooled | — | — | — | 0.292495 | 0.384797 | 2.224890 | 15.526883 | 2 |
| Heavy / pooled | — | — | — | 7.957455 | 10.809686 | 18.001392 | 21.555148 | 179 |
| Dry / pooled | — | — | — | 5.064828 | 6.731135 | 10.404469 | 14.164966 | 17 |

J1 met ≤5% core 3/3 but ≥40× offline only 1/3. Heavy missed 77/1,800
ordinary and 179/12,000 pooled deadlines. Dry missed 11/1,800 ordinary;
single unison missed eight and four notes per track missed 20. The held-only
run had fewer ordinary Heavy misses but more pooled misses. Keep the first
pass and all tail samples. The combined trial remains private.
Measurements SHA-256 `4062811ce0b515246d067625453cbfcafe5510f13993072cb94ec6572b5d2b44`;
audit `f1f994e8afb3cdda57c3b7a8cbc4574710ec7c045018c46896f02bd583e0fee6`.

Linux `bash scripts/check-windows-targets.sh all` passed on this same pin.
Four `cargo check --locked --all-targets` batches covered the MSVC subset,
GNU workspace, performance harness and GUI journeys with clashing externs
denied. No compiler ICE. `nl1-win-all-386acf273c/run.log` SHA-256
`cccab2e3399c441489de1673a5cdafe4db82a7a5f3c47bcda0ebfbf78d1b00ee`.

## Output first-write control · `386acf27` · 2026-12-16

`nl1-output-pages-386acf273c` ran one instrumented `forge-profile` binary
in normal / first-write / first-write / normal order. The experimental
condition wrote zero to every 1,024th f32 and the final element of each
benchmark output channel before callback warmup. The four traces passed
the 60,000-callback and 100 stereo fingerprint checks.

| Heavy, 6,000 per condition | Mean ms | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms |
|---|---:|---:|---:|---:|---:|---:|
| Normal / wall | 6.874937 | 7.861063 | 10.379743 | 19.615143 | 37.181065 | 77 |
| First-write / wall | 6.827261 | 7.665235 | 10.133246 | 22.178673 | 43.011834 | 63 |
| Normal / thread CPU | 6.752727 | 7.303919 | 9.210725 | 10.360381 | 14.265778 | 15 |
| First-write / thread CPU | 6.691061 | 7.158985 | 8.186766 | 10.121012 | 14.262781 | 7 |

Neither condition recorded a minor fault in any Heavy callback. The
earlier Heavy fault pattern did not recur, so this comparison cannot
attribute the difference in misses to the output writes. Dry minor faults
fell from 1,281 to 154, and Shaper-only from 1,180 to three. For Heavy,
73/77 normal and 61/63 first-write misses recorded involuntary switches;
four normal and two first-write callbacks exceeded 10 ms thread CPU
without any recorded event. Both conditions still miss the deadline.
J1 recorded zero wall misses in both conditions. Use the original release
run for acceptance.

Binary SHA-256 `b911e922c8416577300bcc9f0db03351ec5d06a33d5aedc1f62034ed68acea4b`;
measurements `1a154d7e66fd0defe8538e51d6d29d5b73f90d1641ce62ac125bc09ac238641b`;
audit `dc005177ddbf5058d3b04e3b1cd0713bdacc432d0c8a6a8f394f17abfcbd301d`.

## Native Windows · `7607e14c` · 2026-12-16

The [native report](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7779542130)
uses the public `7607e14c` benchmark. The Linux audit validated the 15
ordinary measurement rows, including count, rank, load and worst-frame
checks. J1 passed both targets on all three runs. Heavy saw 0/1,800
ordinary misses and 3/12,000 pooled (previously 35/12,000 at `a505d58a`).
The [retained log](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7780072007)
supplied the full pooled rows. Worst pass / zero-based block / start frame:
J1 18/36/32640, Heavy 15/546/277440, Dry 4/177/100320. All three reconcile
with the original summary and the 32-block warmup.

| Fixture / pass | Offline × | Core % | Mean ms | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| J1 / 1 | 87.020 | 1.152 | 0.115204 | 0.136600 | 0.171300 | 0.243100 | 0.243100 | 0 |
| J1 / 2 | 85.138 | 1.166 | 0.116648 | 0.139100 | 0.211800 | 0.350200 | 0.350200 | 0 |
| J1 / 3 | 87.376 | 1.135 | 0.113468 | 0.140900 | 0.183200 | 0.295400 | 0.295400 | 0 |
| Heavy / 1 | 2.287 | 45.591 | 4.559093 | 5.118900 | 6.614900 | 8.385800 | 8.385800 | 0 |
| Heavy / 2 | 2.282 | 43.817 | 4.381739 | 4.645000 | 4.887900 | 5.922700 | 5.922700 | 0 |
| Heavy / 3 | 2.280 | 44.152 | 4.415175 | 4.785800 | 5.076100 | 6.747400 | 6.747400 | 0 |
| J1 / pooled | — | — | — | 0.140800 | 0.208800 | 0.390100 | 1.277300 | 0 |
| Heavy / pooled | — | — | — | 4.844200 | 5.541200 | 7.493700 | 13.698400 | 3 |
| Dry / pooled | — | — | — | 2.774700 | 3.130400 | 3.918300 | 4.345100 | 0 |

PR body SHA-256 `b5c4ccf38d144ee593972cb0291c936b08c6fbefc84f31d24edc2f6adf37c119`;
parsed receipt `f8d5c494a6c2c80b1cacdebc8b1e248dc485943b63c2c617607e820d1bb91e7d`.
Full pooled and snapshot audit `38b2e8970e74c9a378d7c6c0d836970c1294ff79b46767387647ff1734c8ce32`.

## AVX packet trial · `72fd2c21` · 2026-12-16

Private diagnostic only. `nl1-wide-probe-72fd2c217c` compared `386acf27`
with constructor-selected AVX packets in baseline/trial/trial/baseline order.
`wide_probe.py` and `audit_wide.py` verified 60,000 callback records, all
100 stereo fingerprints and both executable hashes. Release DSP tests
passed 32/32, including the forced fallback transition oracle. Release
Clippy and `bash scripts/check-windows-targets.sh msvc` passed. Disassembly
showed 16 YMM `vmulpd` and 22 YMM `vaddpd` sites, no fused multiply-add.
This shows the kernel exists; there was no dynamic branch counter.

| Case | Mean wall ms | Mean CPU ms | Wall p95 ms | p99 | p99.9 | Max | Wall ≥10 ms / 6,000 | CPU ≥10 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Heavy baseline | 11.417005 | 7.180400 | 28.091282 | 49.289410 | 95.558533 | 123.613871 | 1893 | 240 |
| Heavy trial | 9.832348 | 6.915118 | 21.216597 | 35.389925 | 49.253605 | 52.915824 | 1673 | 240 |
| J1 baseline | 0.319621 | 0.244401 | 0.422264 | 2.579884 | 10.617556 | 16.702754 | 7 | 2 |
| J1 trial | 0.306281 | 0.245285 | 0.390857 | 2.251456 | 8.153044 | 25.365785 | 4 | 1 |

CPU cost of Shaper minus Dry fell in 10/10 paired windows (median change
−0.229666 ms). Heavy minus Squash fell in 8/10 CPU windows (−0.127372 ms)
but only 5/10 wall windows. Heavy wall misses rose through the four runs:
105, 365, 1,308, 1,788 per 3,000. The same baseline varied too much to
credit a reliable deadline improvement. J1 has no Shaper. No promotion.

Measurements SHA-256 `a1024035fb4c8dfc0673feabc5c9c9f70748eb89ac79cd19d77278717b4c6b51`;
audit `e489120b3d9de3d03e7ce419d44d7dc32ba9ebb7bfdf5a925a7a9e1ee2f5d02a`;
MSVC log `16d5ddbe8c43229d8c3a0c8f9b2c4443447f2cc79a8829c6932b4e06480c446c`.

## Sustained voices · `dcba9176` · 2026-12-16

`nl1-held-pairs-dcba917644` used `386acf27` as its baseline. The trial
combines the voice passes after the first frame of eligible direct blocks.
Glide and level must be settled. Every oscillator, cutoff ramp, filter
and fade still advances per sample. Both builds used the same packet Shaper.

`held_probe.py` ran release `rizz-engine --lib -- forge_node::` tests
(18 passed), release DSP oscillator and table tests (15 passed), strict
Clippy on both crates and six paired offline windows per fixture. The
independent `audit_held.py` check matched 43 log hashes, all 24 spectral
pairs and all 132 stereo fingerprints. Median µs per 480 frames below;
paired differences are medians of the six within-pair differences.

| Fixture | Wall base → trial | Paired wall | Faster | Thread CPU base → trial | Paired CPU | Faster |
|---|---:|---:|---:|---:|---:|---:|
| J1 | 659.276 → 606.979 | −35.274 | 4/6 | 255.680 → 227.798 | −28.410 | 6/6 |
| Dry | 12595.818 → 11312.234 | −173.952 | 3/6 | 4592.198 → 4282.851 | −327.227 | 5/6 |
| Heavy | 22139.742 → 19256.934 | −2882.808 | 5/6 | 7765.474 → 7272.645 | −420.072 | 6/6 |

J1's elapsed median exceeded the 250 µs budget despite a CPU median below
it. These windows time whole renders. The gap between clocks does not
identify a cause, and this probe cannot establish callback percentiles.
Keep private pending the uninstrumented release suite and native checks.

Summary SHA-256 `699fe11afdff7a3011cfe03343c9d1bca27d10e9e1462470ca6b58f609f475f8`;
audit `77e6c25d469089d21faa851ed01370fab7e33a085e32c67f89d0b8cc348bea62`.

Test-only follow-up `c6595415` measures actual entry into the sustained
loop. It exercises same-ID legato velocity changes, a 256-frame glide that
finishes on the first or second sample of a block, a 328-frame unmute after
a compatible swap and note-offs at either block edge. `cargo test --locked
-p rizz-engine --lib -- forge_node:: --test-threads=1` passed 19/19 and
`cargo clippy --locked -p rizz-engine --lib --tests -- -D warnings` passed.
`bash scripts/check-windows-targets.sh msvc` also passed on Linux. Log
SHA-256 values: `62d9730a6612190afe5ae4bedf01c172340f8f3d2001fc4a16ad2f0d7a54a471`
and `49760b8bc1d63c91db8a2aa4d952b0fd58f02c563e92dfba1f1250eae085bc29`.

## Sustained voices · release `c6595415` · 2026-12-16

`nl1-held-release-c65954157e` ran all nine commands from `386acf27` on
`c65954157eaba64563c5e9c65a127c99681bad56`, tree
`749b1e89d64490cceeb832ccf68f2e80d152c038`. The frame counter compiles
only into unit tests. The unchanged release benchmark ran with 48 kHz,
480-frame blocks and 32 warmups. `cargo fmt --all -- --check` and
`cargo clippy --locked --release -p rizz-dsp -p rizz-engine --all-targets -- -D warnings`
passed. DSP 43, Forge node 19, engine integration 77, stereo and partition
checks 2, pooled tail 1: 142 passed, one unrelated profiling test ignored.
All 24 alias results matched `386acf27`. All 432,416 frozen channel samples
and 20 allocation-guarded partitions matched their reference bytes.

`cargo run --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf -- forge`
produced 600 callbacks per row. Durations below are wall milliseconds.

| Fixture / pass | Offline × | Core % | Mean | p95 | p99 | p99.9 | Max | ≥10 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| J1 1 | 45.402 | 2.118 | 0.211788 | 0.258081 | 0.321650 | 0.774165 | 0.774165 | 0 |
| J1 2 | 27.521 | 2.993 | 0.299348 | 0.287266 | 4.256510 | 12.233973 | 12.233973 | 1 |
| J1 3 | 41.928 | 2.384 | 0.238430 | 0.282798 | 0.562729 | 4.764658 | 4.764658 | 0 |
| Heavy 1 | 1.425 | 76.469 | 7.646933 | 14.320825 | 21.223172 | 31.927623 | 31.927623 | 69 |
| Heavy 2 | 1.454 | 73.350 | 7.335021 | 10.543840 | 16.369938 | 27.178794 | 27.178794 | 38 |
| Heavy 3 | 1.446 | 74.701 | 7.470087 | 11.695608 | 17.723654 | 32.042536 | 32.042536 | 56 |

`cargo test --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf forge_callback_tail -- --ignored --nocapture --test-threads=1`
pooled 20 windows separately for each fixture. Nearest-rank percentiles:

| Fixture | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms / 12,000 |
|---|---:|---:|---:|---:|---:|
| J1 | 0.273499 | 1.186653 | 5.894496 | 15.875975 | 3 |
| Heavy | 10.447138 | 16.559219 | 28.891062 | 43.871705 | 709 |
| Dry | 6.240831 | 10.192634 | 21.401162 | 37.799333 | 126 |

J1 met the 5% mean core budget 3/3 and the 40× throughput target 2/3.
Heavy missed 163/1,800 ordinary and 709/12,000 pooled callbacks. The prior
`386acf27` measurements were 77 and 179. The runs were not interleaved, so
those differences cannot isolate a cause. All three ordinary Heavy windows
exceeded the deadline at p95. Keep this trial private; V13 remains open.

Measurements SHA-256 `6c3c69f6254d6cc66bde63a911d60774492f82d0f29124d4c98e8cfd944e4ba6`;
audit `ce53a97c3d5a34b4b0e161c74b07163a724a2ca8f672e775c663277c4c7f8c88`.

`bash scripts/check-windows-targets.sh gnu` passed all three Linux-hosted
Windows GNU checks: workspace, performance harness and GUI journeys, each
with `--all-targets`. Together with the MSVC subset above, all four metadata
checks passed at `c6595415`. Native execution of this private trial is unverified.
GNU log SHA-256 `e2ead93e6f9ad60b955cae090f9e9c88f8bfa19f79ae96539043fc381ee8ca82`;
joint audit `edd83fa4d779049542d334277b9e142cf58b3c550e2aa54fe87fe0a95e204bd1`.

### Seven-carrier read grouping · 2026-12-17 · rejected

Private `85feef2bb340183a84a7c7c37931c4235403d37d` changed only `forge/osc.rs`
from `c6595415`. It grouped same-mip unwarped reads four then three before
scalar accumulation in lane order. The independent unison test checked
1,024 frames of stereo, phases and coherence energy against uncached table
reads with the allocation guard, including bank, detune and direction changes.

`nl1-unison-pairs-85feef2bb3` used the same pinned single-core offline probe
as the sustained-voice trial. Release DSP tests (`forge::osc::`,
`forge::tables::`, `published::`) passed 16/16, strict release DSP Clippy
passed, and all 24 spectral checks and 132 stereo window hashes matched
their requirements. Six interleaved pairs per fixture, µs per 480 frames:

| Fixture | Wall medians | Paired Δ | Faster | CPU medians | Paired Δ | Faster |
|---|---:|---:|---:|---:|---:|---:|
| J1 | 206.526 → 216.711 | +9.258 | 0/6 | 205.856 → 216.664 | +9.923 | 0/6 |
| Dry | 3840.173 → 3983.656 | +124.258 | 0/6 | 3814.883 → 3916.543 | +97.065 | 0/6 |
| Heavy | 6530.399 → 6521.248 | +28.326 | 2/6 | 6413.414 → 6499.615 | +106.243 | 1/6 |

The small difference between the two Heavy wall medians did not hold in
the paired comparisons. Even the single-lane J1 control regressed, so
these data cannot assign the slowdown solely to the seven-lane path.
No promotion. These instrumented windows do not measure callback tails.
Summary SHA-256 `8818988c2ab9e7215fee40c5eb5da346d078b41a7e415252df174148901c8a5a`;
audit `e01fd9f3eef8c444da7f853c9dc6217ff5c32128040bd42049cf9e4893e88b7a`.

### Independent Linux VM · published preview `5cb2f0dc` · 2026-12-17

Windows coordinated [one baseline batch](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7790858835)
on an existing 8-vCPU Intel Xeon Linux VM with 31 GiB RAM. The initial
checkout failed before any measurements. A local clone supplied the exact
`5cb2f0dc7fa280cbd8cff3dc77cfc32a75288f28` commit and tree
`1ddf30433dd01c1d170b399f8b4a2892708a21f7`, rustc 1.100.1 `20ddd0171`.
Linux independently checked the 7,019-byte bundle, seven manifest hashes,
statuses, fixture identifiers, sample counts, frame offsets, nearest ranks,
deadlines and mean/core consistency. All four commands exited zero:

- Three invocations of `cargo run --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf -- forge`, three passes each.
- One `cargo test --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf forge_callback_tail -- --ignored --nocapture --test-threads=1`.

Each ordinary cell below covers three 600-callback passes. Report all nine
passes, including run 1 pass 2. CPU PSI `some avg300` was 0.00 before and
0.05 afterwards; the aggregate counters cannot rule out short stalls.

| Run | J1 offline × | J1 mean core % | J1 ≥10 ms | Heavy ≥10 ms |
|---|---|---|---|---|
| 1 | 61.251 / 31.376 / 63.502 | 1.628 / 3.414 / 1.576 | 0 / 7 / 0 | 29 / 229 / 2 |
| 2 | 62.773 / 59.877 / 64.014 | 1.595 / 1.631 / 1.558 | 0 / 0 / 0 | 1 / 0 / 0 |
| 3 | 60.972 / 64.340 / 64.157 | 1.594 / 1.555 / 1.567 | 0 / 0 / 0 | 2 / 0 / 5 |

| Fixture | Mean ms | p95 ms | p99 ms | p99.9 ms | Max ms | ≥10 ms |
|---|---:|---:|---:|---:|---:|---:|
| J1 run 1 pass 2 | 0.341449 | 0.187042 | 10.229461 | 20.200220 | 20.200220 | 7/600 |
| Heavy run 1 pass 2 | 9.896579 | 16.442548 | 23.939250 | 29.519655 | 29.519655 | 229/600 |
| J1 pooled | — | 0.181923 | 0.198434 | 0.276055 | 0.881277 | 0/12,000 |
| Heavy pooled | — | 6.683956 | 8.499242 | 15.945789 | 36.178829 | 76/12,000 |
| Dry pooled | — | 3.516598 | 3.745912 | 8.514830 | 13.529274 | 9/12,000 |

J1 cleared throughput 8/9 and mean core 9/9. Ordinary misses per 5,400:
J1 7, Heavy 268, Dry 22, single-unison 5, four-per-track 96. V13 remains open.
Bundle SHA-256 `c561457d5bfffa88e23c13d9147e37c95ce7bd041711e3bc9b666fe6e97e8b03`;
audit `44b145046431e5fd47fd910afac5b7c1dbee7af2950d6da8277d4150f5486c77`.

### Fixed-cutoff sustained filter · private `7e5d46aa` · rejected

Compared `7e5d46aa98d26392513678d50c331effe4d4d9bc` against its parent
`c65954157eaba64563c5e9c65a127c99681bad56`. The trial reuses already-warm
low-pass coefficients for an entire settled, unrouted span. It targets 32
supersaw voices per Heavy/Dry block. The four J1 voices are modulated.

`cargo test --locked --release -p rizz-dsp -p rizz-engine --lib -- fixed_low forge_node::held:: --test-threads=1`
passed 4/4, including cache/history equality, interrupted ramps, release and
re-entry. Formatting and strict release Clippy passed for both crates.
The same paired harness as the previous trial checked 15 DSP tests, 24
spectral comparisons and 132 exact stereo windows. Six adjacent pairs per
fixture, three orders each way; median paired changes in µs per 480 frames:

| Case | CPU change | CPU faster | Wall change | Wall faster |
|---|---:|---:|---:|---:|
| J1 | +16.0205 | 0/6 | +15.5360 | 0/6 |
| Dry | +14.5570 | 1/6 | −22.3089 | 4/6 |
| Heavy | −3.1753 | 3/6 | −49.2633 | 3/6 |

Heavy did not improve consistently. The J1 control regressed in every pair.
Reject without a promotion benchmark. Summary SHA-256
`689256cef8faef7e51803ba18631cbd37234602cace80e6a6a751adfb01ee9f0`;
audit `9c47654bb40aedc3887f2f51638772fa50eef5e09a2f623889d627632f002f9d`.
