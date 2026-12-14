# Q + H · Evidence and release decisions

Read [coordination](README.md), SPEC §§4.1, 4.10, 10.3, 10.5, [performance harness](../evidence/T-31.md), [Windows hardware and render investigation](../evidence/windows-foundation-integration.md) and [plugin verification](../evidence/windows-vst3-071.md). Separate requirements from proposed experiment thresholds. No measurements in this plan are new test results.

## Q1 — Preserve an independent reference

Own new `tools/render-parity.py`, companion tests and a generated fixture description under `docs/evidence/`. Do not change `tools/check-renders.py`, golden files or accepted budgets. Build clean baseline and candidate artifacts in different worktrees. Pin the same generated source bytes, sample rate, compiler profile and settings. Capture current serial resident output **before** enabling any change.

- Use generated gain, delayed impulse, compressor, configured fixture plugin, overlapping clips, automation, drum hits at boundaries and an existing showcase. Include latency, seek and loop fixtures through engine tests. Keep third-party binaries outside the tree.
- Run Float32 twice per setting and compare entire repeat output for exact reproducibility. Parse WAV chunks, record separate container and sample-data digests, verify rate, channels, frame count, finite samples, peak, clipping and exact alignment. Fail identical-length shifts. SPEC R-ENG-06 requires max absolute sample delta ≤1e-6 across 64/512/4096 blocks. Also test 256 and 480. Compare old and new paths on the same machine, preserving exact summing order. No automatic alignment, gain correction or normalization in the oracle.
- Run existing PCM24 512/4096 checks separately. Record same-host, cross-host and metadata-only differences distinctly. Report max error, RMS null, first differing frame/channel and differing sample count. A known cross-machine hash mismatch stays visible pending an owner decision. Never bless an observed outlier as the new tolerance.
- Mutate one frame of alignment, one gain, a header, a nonfinite sample, a repeated render and a truncated last frame. Prove the correct failure reason for each. Store a small reproducible test vector and script invocation. The reference must not call the new renderer to compute its own expected values.

## Q2 — Load and failure matrix

Own new independent fixture generator and result comparer in `benches/perf/`. Integrator controls shared manifest/CLI wiring. Run this card as soon as Q1 is available. Repeat it on each candidate path, including combinations before default enablement. Record baseline and candidate on the same quiet host, alternating runs, warm-up and at least five paired release runs. Record power mode, OS, CPU, actual audio format, seed, build SHA, worker count, sample count, elapsed time, mean callback load, p50/p95/p99/max, misses, xruns, starvation, queue high-water, RSS and fallback reason. Report per-run values, not just the best.

| Workload | Required check |
|---|---|
| Current 32 × 8 with 97 devices | R-PERF-01 ≥8× offline single-thread, actual device gate below |
| Sparse 10k, dense overlaps, long nested clip | Same results as scan, measured candidate counts and p99 |
| 1, 8, 32, 64 independent expensive tracks | Same audio in serial and worker modes, worker overhead and crossover |
| Long chain, many-to-one, keys, delayed return, muted send | Impulse alignment, no deadlock, old sum order, no double processing |
| Edit burst, rapid replacement, reset and delayed completion | No RT frees or waits, no stale audio, visible recovery and state continuity |
| Long media, simultaneous offsets, slow reader, wrapped loop | Memory budget and correct starvation counter, offline errors explicit |

Proposed promotion rule for workers: median of paired p99 improvements ≥15% on the intended wide fixture, no >5% p99 regression on small/deep fixtures with automatic path selection, no new missed blocks, native parity and actual device gate. If run-to-run noise spans the threshold, repeat or keep opt-in. Set thresholds in the experiment record before collecting data. A throughput win never overrides dropouts. Injected faults have their own expected counters. Keep the old default on inconclusive evidence.

## Q3 — Conditional cross-platform native parity experiment

Only if Q1 reproduces native drift and the owner wants portable exactness. Own a diagnostic binary or isolated benchmark only. Bisect the first divergent operation in seeded native renders. Check random seeds, summation order, resampling, envelopes, transforms, gain math, dither and compiler FP settings. Rust documents [unspecified precision for some transcendental functions](https://doc.rust-lang.org/std/primitive.f32.html#method.sin). Trial a pinned portable implementation for the demonstrated cause, with independent output vectors, Linux/Windows hashes and inner-loop CPU results. Keep dependency and golden changes behind separate CR/owner decisions. Do not change process-wide FP settings or promise bit identity for external plugins.

## H1 — Measure actual callback sizes

Own `crates/rizz-audio-io/src/timing.rs`, targeted fake device tests and `apps/rizzdaw/src/audio/soak.rs`. Read [T-161](../evidence/T-161-linux.md). Currently `actual.buffer` is the last observed count. Preserve it for existing consumers. Add an optional preallocated histogram of observed frame counts with overflow, total frames, min/max, service time vs actual deadline, counter deltas and format-generation marker. Aggregate off-thread. Compute mean from total measured time divided by total audio duration. Do not double-count backend xruns and deadline misses as distinct dropouts without attribution.

Test 128 → 480 → 256 variable callbacks, invalid device, null fallback, overflow, device loss/reopen and rate replacement. The mixed run cannot qualify as fixed 256. No allocation or locks in collection. Measure probe overhead. A callback interval is not physical round-trip latency.

## H2 — Device capability and hardware trial

Own new `crates/rizz-audio-io/src/periods.rs` and platform fixtures. Integrator leases backend wiring. Query supported periods before choosing a Windows path. Use [IAudioClient3 period bounds and fundamental multiples](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient3-getsharedmodeengineperiod) for the exact format. Check what the pinned backend actually requests and negotiates. If a direct path is warranted, prototype behind the backend boundary. Preserve normal device selection, vendored stream-priority fix, device recovery and explicit fallback. Only pursue an optional ASIO backend after measured need and separate dependency, distribution and build review. Keep the default build functional without optional drivers.

Measure actual 48 kHz / 256 frames on capable hardware. Run 64 and 128 as additional probes if supported. Exercise recording, switching, unplug, reopen and repeated stream drop. If measuring round trip, use a known signal, safe loopback, alignment and measured offsets. Label unavailable devices as untested. The earlier 480-frame result is useful evidence for that format only. The extended 60-minute run remains deferred unless scheduled by the owner.

## Commands and acceptance

Run from repository root. Use the checkout-specific target directory. Check the exit of each command before continuing. For the standalone benchmark, use a fresh worktree and follow T-31 lockfile setup once. Never overwrite an existing developer lockfile.

```powershell
$env:CARGO_TARGET_DIR = Join-Path $PWD 'target'
$env:CARGO_BUILD_JOBS = '2'
cargo test --locked -p rizz-audio-io
cargo test --locked -p rizzdaw --lib audio::soak
cargo build --release --locked -p rizzdaw -p rizzdaw-cli
if (!(Test-Path benches/perf/Cargo.lock)) { Copy-Item Cargo.lock benches/perf/Cargo.lock }
cargo build --release --manifest-path benches/perf/Cargo.toml --target-dir target --features ui
$probe = '.\target\release\rizz-perf.exe'
$cli = '.\target\release\rizzdaw-cli.exe'
& $probe generate target/perf-v1
& $cli validate target/perf-v1/perf.rizz
& $probe render target/perf-v1 $cli
& $probe engine target/perf-v1
```

The engine probe is a null-driver diagnostic. Use a fresh report path and low monitor level on a real device for the following separate run.

```powershell
.\target\release\rizzdaw.exe --soak target/perf-v1/perf.rizz --minutes 10 --rate 48000 --buffer 256 --report target/probe-new.json
```

Confirm physical device, stable actual 48 kHz/256, 600 seconds, zero xruns and mean callback load ≤40% for R-PERF-04. Verify no unexpected starvation or worker misses. A zero process exit proves only that a report was produced. Record other negotiated sizes separately.

### Every handoff and combined candidate

```powershell
git diff --check
cargo test --locked -p rizz-persist --features fault-injection
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

Run the focused commands on the individual cards as well. Linux preflight is `bash scripts/check-linux.sh`. It does not replace Windows verification. Follow [journeys](../../tests/journeys/README.md) and the preview handoff for separate and ignored tests. Treat missing Windows, licensed plugins or hardware as pending evidence, not a pass. Include exact commands, exit codes, failures and ignored counts. No weakened checks, global snapshot updates or new reference WAVs to hide regressions.

### Integrated musical journey

1. Open a disposable copy of [Night Market](../../examples/night-market/README.md) with its media. Save baseline, identify a regular clip by stable ID, render reference bars and record revision. Use a second generated project for deterministic tone and latency assertions.
2. Measure the full mix and selected tracks. Propose a −3 dB clip change. Reject once and verify no edits. Make a local change during a second proposal and require stale refusal even after undo. Re-propose, audition and accept once. Replay the request and verify exactly one history entry. Undo restores baseline, redo then save, reopen and export the same edit.
3. On a new copy add a trusted optional-input fixture. Verify timing across a loop, automated parameter and print. Confirm native-only agent review refuses this project before loading a module. Verify normal authorized playback/export separately. Repeat with missing plugin and preserve its state.
4. Repeat the supported native workload with serial/parallel and resident/streaming combinations. If a capability is absent, record the corresponding case as pending. Collect blind, level-matched listening notes on at least two contrasting sessions and an untrimmed gain check. Report listener preferences separately from numeric checks.

Publish per-card results under `docs/evidence/<assigned-id>-<platform>.md` with base and candidate SHAs, settings, fixture hashes, raw artifact location, command output summary, unverified cases, fallback exercised and reviewer. Use SPEC §10.5. The coordinator maintains an acceptance matrix per capability. Hardware and plugin gaps block claims for those combinations only.
