# Forge portable PCM: cross-platform review

Keep the original evidence. Matching the generated plan proves stimulus identity, not identical audio. Local repeatability, portable state/behavior and bit identity across builds are three separate results. A different SHA-256 gives no error magnitude. Do not assign a shared release status from a digest count.

## Acquisition

Use private generated captures only. Record commit, tree, dirty status, renderer, Rust and Cargo versions, lockfile, release profile, OS, CPU, target features/flags and whether translated. Run twice in new directories on each platform. Preserve the 27-test reports, immutable plan and raw stereo interleaved f32le files. The exact Linux digest baseline is the one in `plugins/forge-vst3/fixtures/portable-linux-reference.json`. Check the exchange ZIP hash and member allowlist before extracting to a new empty directory. Do not upload captures, traces, signed links or private paths to the repository.

Run from `plugins/forge-vst3`:

```sh
python3 -B scripts/verify_portable.py compare "$A" "$B" > repeat.json
python3 -B scripts/verify_portable.py compare-hashes fixtures/portable-linux-reference.json "$A" > exact.json
python3 -B scripts/architecture_pcm.py compare "$LINUX" "$A" --repeat "$B" > residuals.json
```

For the first two commands 1 means different and 2 invalid; preserve both results. For `architecture_pcm.py` exit 0 only means the measurements completed. Reject nonfinite data, wrong frame counts, silent channels, a different plan, digest mismatches against the local report, or incomplete tests. Resolve local nondeterminism before attributing differences to architecture.

## Measurement and disposition

- Never resample, normalize, shift, truncate or dither the primary comparison. For each channel compute candidate minus reference; report first different byte's frame, first numerically different frame, changed sample count, DC, peak and position, RMS in linear units and dBFS, and RMS divided by reference RMS in linear units and dB. Zero error has a null dB field. Inspect the absolute level before interpreting a ratio on a quiet patch.
- Inspect residual and reference RMS and peak by 256-frame interval. Check persistent growth, isolated clicks, gate boundaries, attack and release. Lag searches ±8 frames on equal support, positive means candidate late. A nonzero best lag is diagnostic only: periodic signals can produce false minima. Inspect the shared reference-relative onset threshold, first difference and actual event timestamps. Check large offsets manually; the bounded search cannot rule them out.
- Compare magnitude spectra independently per channel using 512-frame Hann windows and 256-frame hops with zero-padded edges. Report the ratio of the magnitude-difference L2 norm to the reference magnitude norm and strongest difference bin. The separate `verify_portable.py compare` measures the residual spectrum. A polarity inversion can match magnitude spectra perfectly and still fail the null.
- Rank worst-channel per-case values by median, p95, maximum and worst ten cases. Review every timing flag and group by rate, register, preset and channel. Evaluate case 128 separately: inspect all six gates, one-bar hook and beat tail. Short attacks do not establish full-song equivalence. Repeat any suspect patch at matched rates/keys before assigning causality.

## State checkpoints

Use the diagnostic-only checkout `2bd68a81`, with the original validated local capture. The trace test replays prefixes from the same initial patch. It rejects local prefix disagreement, dropped events, invalid samples and incorrect clocks before emitting a trace. It does not instrument or allocate in the product callback. Run within existing build admission only.

```sh
FORGE_PORTABLE_OUTPUT="$A" FORGE_TRACE_FILE="$NEW_TRACE" cargo test --locked --release --test portable_pcm -- --ignored --exact trace_portable_state --test-threads=1
python3 -B scripts/architecture_pcm.py state "$LINUX_TRACE" "$MAC_TRACE" > state-diff.json
```

Compare frame 1, frame 2, 256, 1024, final frame and hook gate boundaries. Check lane assignment, IDs, gates, serial, sustain, initial parameters and tail flags. Examine numeric cutoff deltas separately. These are observable checkpoints, not a dump of every oscillator phase or proof of long-term state equality. The other portable tests cover automation, resets, reopen and state conversion. Compare same-OS ARM vs Intel and same-ISA Linux vs Mac when possible; ARM Mac vs x86 Linux changes more than one variable.

## Decision

1. Exact repeat and exact cross-build comparison: record both, specific to these bytes and stimuli.
2. Stable small residuals with preserved event/state/timing behavior: classify as a **numerical candidate** pending explanation and musical review. Investigate FFT/table generation, vectorization, fused operations and math library differences using controlled single-variable reruns. Never infer cause solely from a nonzero residual.
3. Changed gates, dropouts, silent channels, nonfinite values, shifted or missing notes, state divergence, discontinuities or systematic pitch/envelope changes: investigate as behavioral defects. Reproduce the smallest case and compare the first divergent checkpoint.
4. Ambiguous outliers: hold equivalence open. Listen blind at safe level to matched original clips, worst cases and a representative full performance. Assess transients, tuning, stereo image and tail. An amplified residual is diagnostic only. Report playback conditions and reviewer. Do not treat an arbitrary dB cutoff as automatic acceptance or silently replace the exact baseline.

## Source review

`336a58ffc6eb79dd0fd4cba746e535fc6fe93c6a` (tree `ea98b437c157cee5c9800bc2a5c16f4fdbe7d26b`) reconciles Windows/Linux `58928671`, the original Mac port, `fff58f37` and `538cc4f3`. Relative to native `9d08adba`, all shared engine crates, the editor, bridge, smoke host and original portable renderer match. Remaining differences are X11 behavior (retry grabs and text conversion), alpha packaging, test report wording, diagnostics and documentation. Future shared designation needs new per-platform receipts and tests on the selected frozen tree. Historical binaries retain their original provenance.

`538cc4f3` changes only the headless unit-test conditional in `EditorView::on_ui_thread`; creator-thread identity is always checked. Production keeps `pthread_main_np`, platform support and native creation still check main even in tests, and Objective-C attachment checks `NSThread`. An ordinary worker test is not an AppKit test. Run final release and teardown on main before module unload. `6bd3fbb1` applies to Studio's sibling Save As directory only; separately check dirty Quit, demo Save As and reopen on the native Studio build.
