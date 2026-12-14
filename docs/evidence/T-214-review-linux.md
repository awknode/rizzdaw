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
