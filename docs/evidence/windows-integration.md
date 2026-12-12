# Windows integration and verification evidence

Recorded 2026-12-12 on the reference machine: Windows 11 Home x64,
Intel i7-14650HX, NVIDIA GeForce RTX 4070 Laptop GPU, Rust 1.100.1
(x86_64-pc-windows-msvc), cargo-deny 0.22.3, cargo-about 0.9.3, native
Windows (not WSL). Integrator: Devin (Windows integration engineer).

Original main: `4d6f776`. All eighteen Linux development branches were
integrated by rebase onto verified main, excluding the four synthetic
setup snapshots (`a728ee8`, `21e6632`, `8c5bd29`, `e49d6f3`); none of
those commits is an ancestor of the result (verified with
`git merge-base --is-ancestor`).

## Verification gate runs

The authoritative gate `powershell -NoProfile -ExecutionPolicy Bypass -File
scripts/check.ps1` (six stages: fmt, clippy -D warnings, workspace tests,
persistence fault-injection, cargo-deny, clean-room scan) was run and
passed (exit 0, all six stages PASS) on:

- the original main baseline `4d6f776`;
- every integration candidate before merge: T-34, T-22, T-30, T-31, L-PRE,
  T-32, T-33, T-35 (with the correction below), T-36, T-37, T-38, T-40,
  the combined T-39+T-43 candidate, T-41, T-42, tooling/notices,
  docs/linux-handoff;
- main after every merge, including the final integrated main.

No assertion was weakened, no test disabled, no tolerance increased, and
`UPDATE_SNAPSHOTS` was never set. All seven GPU snapshot tests that
diverged on Linux pass unmodified against the committed references on
native Windows; the references were correct as-is.

## Corrections made during integration

Exactly one product-code correction was required:

- `b1fe989` — `windows-integration: silence unused_mut on non-unix
  DirBuilder`: the T-35 WAV export staging code carries a `mut` binding
  that is only mutated under `cfg(unix)`; on Windows it fails clippy
  `-D warnings`. Fixed with `#[cfg_attr(not(unix), allow(unused_mut))]`
  and a comment. No behavioural change.

Integration infrastructure incidents (not product defects, all resolved):
parallel cargo invocations caused pagefile pressure and misleading compile
errors — builds were serialized thereafter; a shared target dir combined
with cargo's mtime-based freshness caused cross-worktree artifact reuse
(one false-negative candidate gate, diagnosed by forced recompilation and
corrected by touching branch-touched sources before each candidate gate);
stale fixture binaries in the repo-local `target/debug` caused one false
J-5 journey failure, resolved by rebuilding fixtures as the instructions
specify.

## Test totals on final main

- Workspace tests (gate): pass, zero failures.
- `cargo test --locked -p rizzdaw -- --include-ignored`: 30 application
  tests passed, zero failed — matches the Linux combined-preview count.
  Includes real CLAP scan/insert/restart/save/retire on Windows.
- `cargo test --locked -p rizz-persist --features fault-injection`: all
  pass.
- `cargo test --locked -p rizz-engine -p rizz-dsp -- --include-ignored`:
  all pass.
- `cargo test --locked -p rizz-plugin -p rizz-plugin-clap -p rizz-audio-io
  -p rizz-test-plugin -- --include-ignored`: all pass, including the
  device unplug/lost/replug state-machine tests.

## End-to-end journeys

`cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target
--features gui -- --nocapture`: **14 of 14 passed** (32.80 s), and repeated
with `--locked`: **14 of 14 passed** (32.56 s). This includes the GUI
in-process journeys, real CLAP scan/state save/restore (J-5), kill-mid-save
and kill-mid-autosave recovery (J-7), and null-output render equality with
the CLI (J-6). The combined Linux-tested preview was also reproduced on
Windows earlier in the integration (14/14, tree hash matched
`cd5471357c04d0937ebe0fd4ac956d02d852e48b`).

## Release build, packaging and launch

- `cargo build --release --locked -p rizzdaw -p rizzdaw-cli`: success.
  `target/release/rizzdaw.exe` (23,962,112 bytes),
  `target/release/rizzdaw-cli.exe` (4,677,632 bytes).
- `scripts/package.ps1` with cargo-about 0.9.3: success. The staged bundle
  `target/package-rizzdaw/` contains both binaries, `LICENSE-MIT`,
  `LICENSE-APACHE` and `THIRD_PARTY_LICENSES.md` (247,312 bytes, 118
  sections, includes egui 0.38.0, symphonia 0.6.1, and the bundled
  Inter/JetBrains Mono/Lucide asset notices).
- Release application launch, `--null-audio`: window appeared, stable for
  10 s (288 MB working set), exited cleanly with code 0 on close.
- Release application launch with the real WASAPI output device: stable,
  no crash. The application opens a modal project dialog at startup when
  no project path is given.
- CLI end-to-end on an application-saved project: `validate` valid,
  `info` correct, `render` produced a valid RIFF/WAVE file (96,000 frames
  at 48 kHz).

## Reference-machine performance (this machine IS the RTX 4070 Laptop)

Following `docs/evidence/T-31.md`. Conditions: High-performance power
plan, release binaries; the machine was in light interactive use (the
runbook's no-input condition was approximated, not strict).

- **R-PERF-01 offline render: PASS.** 32 tracks x 8 clips fixture,
  median 11.087x realtime vs the >= 8x budget; three runs bit-identical
  (same BLAKE3).
- **R-PERF-02 UI frame time: PASS.** Real Vulkan rendering on the RTX 4070
  Laptop GPU at 2560x1440 physical pixels, 180 frames per zoom: zoomed-out
  CPU p50 1.255 ms / p95 1.418 ms / max 1.863 ms; zoomed-in p50 1.037 ms /
  p95 1.718 ms / max 2.226 ms. Budget is p95 <= 7 ms. Capture in
  `target/frames.csv`.
- **R-PERF-03 idle CPU: PASS (adapted protocol).** 0.306-0.325% of total
  CPU over 10 idle seconds vs the <= 2% budget, two passes. Adaptation:
  the project path was passed as an argument to bypass the modal startup
  dialog (the stock `benches/perf/app.ps1` has no project parameter and
  blocks on the dialog without a human present).
- **R-PERF-04 real-time stability: DIAGNOSTIC ONLY, device test not run.**
  Null-driver 600 s probe: 112,503 calls, mean callback load 9.19%
  (budget <= 40%), but 292 null-driver xruns were recorded while the
  machine was in active use. Null-driver results are explicitly separate
  per the runbook and do not establish or refute acceptance. The real
  10-minute device playback at 48 kHz / 256 frames with xrun counting
  requires a quiet machine and remains an owner acceptance item.
- **R-PERF-05 cold start: PASS (same adaptation).** 0.121-0.161 s to a
  responsive window vs the <= 1.5 s budget.

## Manual verification not performed (owner acceptance items)

The following require human senses, physical devices or extended quiet
machine time, per `tests/journeys/MANUAL.md`: listening tests (playback
timing/click-freedom, mixer sweeps), physical device unplug/replug during
playback, native Win32 CLAP editor open/close/teardown interaction,
Collect-and-Save with modified source media on disk, concurrent-editor
recovery UX, the strict-condition R-PERF-04 device run, and visual review
of the shipped UI (G-4). Automated coverage substitutes in-process
equivalents for several of these but does not substitute for owner
sign-off. G-3, G-4 and G-5 acceptance remains with the owner.

## Fidelity against the combined preview

Final integrated product files differ from the Linux-tested combined
preview only in: (a) the two-line Windows clippy correction in
`apps/rizzdaw-cli/src/lib.rs`; (b) documentation/evidence additions;
(c) line-ending normalisation. Everything else is byte-identical.
