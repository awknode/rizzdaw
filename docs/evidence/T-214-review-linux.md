# T-214 independent review · Linux

**Verdict: CHANGES REQUESTED.** Base `bc0699a61b0bbf230f79dacbd715498df39c6751`,
reviewed HEAD `88baef9ea43100f064aa2cce900174a3f48e47ed`
(`task/T-214-nl-q5`). Card Q5: soak instrumentation, `tools/check-soak.py`,
`tools/test_check_soak.py`.

## Findings

1. **Blocker — report evidence was not committed.** The Q5 packet says
   "Commit the report: the JSON report path is part of the evidence" and the
   card outcome requires "report committed as evidence". `88baef9` changes
   only `apps/rizzdaw/src/audio/soak.rs`, `tools/check-soak.py` and
   `tools/test_check_soak.py`. There is no `docs/evidence/soak/*.json`, no
   T-214 evidence handoff, and no committed JSON produced by `--report-to`.
   `--report-to` only creates the parent directory and writes at run time.
   Commit an actual report (a Linux null-audio run is structurally useful but
   fails the physical-device gate; the 600 s physical run remains Windows
   verification) and the builder's exact check outcomes.
2. **Blocker — Rust formatting gate fails.**
   `rustfmt --edition 2024 --check apps/rizzdaw/src/audio/soak.rs` exits 1.
   It requires reformatting two items: the `read_dir(...).count()
   .saturating_sub(1)` chain (line 34) and the one-line Windows `Counters`
   literal (line 63). `verification.md` lists `cargo fmt --check` as a minimum
   per-card check for any Rust change, so this fails the gate.
3. **Medium — fail-closed gap for fractional metric fields.** `parse_samples`
   uses `number()` for `elapsed_ms`, `memory_bytes` and `handles`. All three
   are emitted as integers by `soak.rs` (`as_millis`/`u64`), but a report with
   `memory_bytes: 1.5` (or fractional `handles`/`elapsed_ms`) passes the
   numeric gate. Require nonnegative integers for these fields so malformed
   reports fail closed.

## Reviewed behaviour

- **Linux metrics:** reads `VmRSS` from `/proc/self/status` and counts
  `/proc/self/fd` entries minus one for the directory descriptor opened by
  `read_dir`; a read-only probe confirmed that `read_dir` yields no `.`/`..`
  entries and includes its own fd, so the correction is exact for a stable
  process.
- **Windows metrics (static only):** `PROCESS_MEMORY_COUNTERS_EX` is laid out
  as `cb`/`PageFaultCount` plus nine `SIZE_T`s; `rest[6]` is `PrivateUsage`.
  `GetProcessHandleCount` has the right signature and `kernel32` linkage,
  both calls check failure and report `last_os_error`. The unsupported-OS
  fallback returns an error. Windows compilation/run was not performed.
- **Slopes:** least squares uses hours on x and MiB on y. Known linear fixtures
  give 360 MB/hour and explicit zero/zero-variance gives 0.0; output is
  `memory_slope_mb_per_hour`. Empty or single-sample reports still fail the
  gate through cadence/coverage checks.
- **`--report-to` workflow (static):** parsed alongside `--report`, rejects
  both together and neither, creates missing parent directories, and uses
  `File::create_new` to refuse overwriting. Unit coverage checks parsing only;
  end-to-end binary writing was not run. The path does not itself enforce
  `docs/evidence/soak/`, which matches an example-path reading of the packet.
- **Fail-closed checks:** missing `process_metrics` or any subfield raises
  `KeyError`; CLI reports `argparse` exit 2. Wrong platform/metric pairing,
  wrong interval, empty/misaligned/cadence-breaking samples, NaN/Inf/negative
  values and shrinking sample times all reject (exit 1). Valid Linux and both
  allowed Windows metric labels gate. Actual gate exit is 0 only when
  `reasons` is empty.

## Checks run

```sh
python3 -B tools/test_check_soak.py
# exit 0: 7 tests passed (OK)

git diff --check bc0699a..88baef9
# exit 0

bash /tmp/opencode/rd-env rustfmt --edition 2024 --check apps/rizzdaw/src/audio/soak.rs
# exit 1: two formatting diffs, see finding 2
```

Additional Python probes of `check-soak.py` in `/tmp/opencode` (temporary,
removed) confirmed missing-field rejection, CLI exit 2 for a legacy report,
exit 1 for null-audio/coverage failures, exit 0 for valid Linux/Windows
metric labels, the 360 MB/hour slope, and the fractional-field gap in
finding 3.

**Not run:** Cargo builds/tests (including `audio::soak` Rust unit tests and
the real `--report-to` writer), Windows compilation/run, physical 600 s soak.
No implementation edits were made. `git status -sb --ignored` before review:
`## task/T-214-nl-q5` (clean).

**Clean-room attestation:** I did not access forbidden sources (§0.2).

---

## Independent Q5 re-review (HEAD `a507d16`)

**Verdict: APPROVED for integration on Linux; numeric soak acceptance remains open on Windows.**
Base `bc0699a61b0bbf230f79dacbd715498df39c6751`, re-reviewed HEAD
`a507d1645adb8bd0100119a97c226aec7c98606f`. This verdict is separate from
numeric acceptance on Windows.

### Prior findings resolved

1. **Blocker — report evidence was not committed: resolved.**
   `docs/evidence/soak/linux-null-20c6107.json` and
   `docs/evidence/T-214-linux.md` are tracked at HEAD (`git ls-files`).
   The committed report hash matches `HEAD` (`sha256
   d15c0f9f59c2cb2dde1dcc1a309c76b5e9d010f61f95b75c76103efeeec31ef5`).
   It is a real `--null-audio` report with `process_metrics` (`linux`,
   `rss`, `open_fds`, `interval_ms` 10000) and five integer samples at
   elapsed 0/10019/20019/30003/33012 ms. The doc matches the report:
   33.013 s wall, 27.963 s audio, 5,243 callbacks of 256 frames at
   48 kHz, 526 backend and 237 engine xruns, 237 bridge deadline misses,
   and least-squares slope 75.8266 MiB/h (doc: 75.83). Exact build/run
   evidence `/tmp/opencode/nl1-8894eaf/soak-20c6107.log` shows
   `git diff --exit-code 20c6107 -- crates apps Cargo.lock Cargo.toml`
   clean before and after the build; `cargo test --locked -p rizzdaw
   --lib audio::soak::` passed 2 tests (343 filtered);
   `cargo clippy --locked -p rizzdaw --all-targets -- -D warnings` and
   `cargo build --locked -p rizzdaw --bin rizzdaw` completed; the copied
   binary ran `--soak examples/afterglow/Afterglow-Mix.rizz.json
   --null-audio --minutes 0.55 --report-to
   docs/evidence/soak/linux-null-20c6107.json` and exited 0 (log uses
   `check=True`); `tools/test_check_soak.py` passed 7 tests; and
   `tools/check-soak.py` refused the null report (the log script enforces
   exit 1 and `physical device required`). Commit `a507d16` adds only the
   two evidence files on top of `20c6107`, and `20c6107` contains the
   source corrections.
2. **Blocker — Rust formatting gate fails: resolved.** Independent
   `rustfmt --edition 2024 --check` exits 0 for
   `apps/rizzdaw/src/audio/soak.rs` and `apps/rizzdaw/src/main.rs`;
   `cargo fmt --all -- --check` also exits 0 (rustfmt 1.11.0-stable).
3. **Medium — fractional metric fields passed: resolved.** `parse_samples`
   now applies strict `count()` validation to `elapsed_ms`, `memory_bytes`
   and `handles`, and the tests cover `1.5`/float/bool/negative values.
   Independent probes confirmed fractional, integral-float (`1.0`), bool,
   negative, NaN/Inf, string, null, list and object values are rejected
   with `ValueError`; missing metrics or subfields raise `KeyError`;
   CLI exits 2 with `invalid H1 report`. `interval_ms` rejects non-integer
   values with `ValueError` and any value other than 10000 as a gate
   failure.

### Metric validation, FFI, real report, null gate

- **Metric validation:** valid Linux and Windows
  `PrivateUsage`/`PagefileUsage` labels gate clean; wrong
  platform/metric pairs and unsupported platforms fail. Cadence rejects
  a first sample after 1 s, 5 s/20 s cadence, non-final gaps >11 s or
  <9 s, duplicate/decreasing times, empty samples and a missing final
  sample; 9–11 s jitter boundaries pass. Least-squares slope returns
  0.0 for explicit zero and zero-variance, 360.0 for +1 MiB per 10 s,
  720.0 for +2 MiB per 10 s, and -360.0 for a linear decline. The real
  report run exits 1 with `numeric_gate: false`, reasons physical device
  required, less than 600 seconds, `backend_xruns`, `engine_xruns`,
  `bridge_deadline_misses`, nonzero aggregate xrun counter;
  `null_audio: true`, slope `75.82659404281762`. Null, missing or
  non-`false` `actual.null` fails closed via `physical device required`;
  a valid 600 s fixture exits 0.
- **Windows FFI (static only):** `Counters` matches
  `PROCESS_MEMORY_COUNTERS_EX` layout: `cb` + `PageFaultCount` + nine
  `SIZE_T`s (`peak`, `working`, `rest[7]`); `rest[6]` is `PrivateUsage`,
  and `size_of::<Counters>()` is passed as the `cb` size.
  `GetProcessHandleCount` has the `HANDLE`/`*mut u32`/`i32` signature and
  `kernel32` linkage. Both calls check for zero and return
  `last_os_error`; the unsupported-OS fallback errors. Not compiled or
  executed on Windows in this re-review.
- **Real report:** internally consistent (`frames = 256 * 5243 =
  1342208`, `audio_duration_s = frames / 48000 = 27.962666666666667`,
  single `[256, 5243]` bin, `xrun_count = 763 = 526 + 237`, all sample
  values integers). It remains a short debug null-audio run (0.55
  minutes) and is expected to fail the 600 s physical-device numeric
  gate; it is not numeric acceptance evidence.

### Re-review checks run

```sh
python3 -B tools/test_check_soak.py
# exit 0: Ran 7 tests in 0.003s, OK

python3 -B tools/check-soak.py docs/evidence/soak/linux-null-20c6107.json
# exit 1: {"numeric_gate": false, "reasons": ["physical device required",
# "less than 600 seconds of measured playback", "backend_xruns",
# "engine_xruns", "bridge_deadline_misses",
# "nonzero aggregate xrun counter"], "null_audio": true,
# "memory_slope_mb_per_hour": 75.82659404281762}

bash /tmp/opencode/rd-env rustfmt --edition 2024 --check apps/rizzdaw/src/audio/soak.rs
# exit 0

bash /tmp/opencode/rd-env rustfmt --edition 2024 --check apps/rizzdaw/src/main.rs
# exit 0

bash /tmp/opencode/rd-env cargo fmt --all -- --check
# exit 0

git diff --check bc0699a61b0bbf230f79dacbd715498df39c6751..HEAD
# exit 0

git diff --check
# exit 0
```

Independent Python probes (in-memory and files under `/tmp/opencode`,
removed by `TemporaryDirectory`) of metric validation, cadence, slopes,
platform pairing, CLI exit codes and report internal consistency all
passed.

### Integration readiness vs Windows numeric acceptance

- **Integration readiness (Linux): APPROVED.** All three prior findings
  are corrected with committed evidence and passing checks; no blocking
  code, checker or report findings. Non-blocking process note:
  `20c6107` edits one help string in `apps/rizzdaw/src/main.rs`, outside
  the packet's owned-path list; the text accurately advertises
  `--report-to`, changes no wiring/behaviour and formats cleanly, so the
  integrator may accept or drop it. `soak.rs` is 407 lines, slightly
  above the packet's soft "<400 lines" aim.
- **Numeric acceptance (Windows): PENDING / not established.** Requires
  native Windows compilation, actual `PrivateUsage`/handle-count
  collection, a physical WASAPI device, at least 600 s of 48 kHz stereo
  256-frame playback with zero xruns and load ≤40%, and a fresh committed
  report accepted by `tools/check-soak.py`. The Linux null run establishes
  instrumentation and fail-closed gating only. Windows FFI is statically
  reviewed here, not compiled or run.

**Independent re-review clean-room attestation:** I did not access
forbidden sources (§0.2).
