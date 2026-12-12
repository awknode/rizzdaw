# Linux integration — 2026-12-12

Debian 13 x86_64, rustup 1.100.1 toolchain, Mesa llvmpipe Vulkan, Xvfb.
This is a developer test record. See [HANDOFF](../HANDOFF.md) for commands
to reconstruct the scratch checkout and the required Windows gate.

| Branch | Tested commit | Scope |
|---|---|---|
| `main` | `4d6f776` | Unmodified Wave 2a baseline |
| `task/T-34` | `913019f` | CR-002 snapshot-owned unknown fields and compatibility API |
| `task/T-22` | `c4ee239` → `046dbaa` | Native app, stable-ID adapters, Cargo-generated lock and corrected demo |
| `task/T-30` | `5e04ddb` → `a7d7d3b` | Seven headless and seven real-app journeys |
| `task/T-31` | `4292d40` | Performance fixture and diagnostic tools |
| `task/L-PRE` | `b76df34` | Native plugin-path test, editor teardown, Linux preflight |

## Verified by the integrator

- On T-34, `cargo test --locked -p rizz-core -p rizz-persist --features fault-injection`
  exited 0 (151 passed). `cargo test --locked --offline -p rizzdaw-cli -p rizz-engine -p rizz-plugin-clap --no-fail-fast`
  exited 0 (91 passed, 1 ignored doctest).
- On T-34 with L-PRE and T-30, `cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target -- --nocapture`
  exited 0 (7 passed, 0 failed, 0 ignored). Both writer subprocesses reported
  `signal: 9 (SIGKILL)` during verification. The recovery checks passed.
  These tests exercise public APIs and the CLI, not all GUI interactions.
- Adding T-31, `cargo test --offline --manifest-path benches/perf/Cargo.toml --target-dir target --features ui --quiet`
  exited 0 (2 passed). The CLI validated the generated project and reported
  32 tracks, 256 clips, 97 devices and 32 media entries. Nearest-rank p95
  from 180 frames per zoom in `linux-llvmpipe.csv` was 48.303 ms out and
  80.791 ms in. See `docs/evidence/T-31.md` on the T-31 branch for hardware,
  concurrent build load and the reference runbook. Software rendering and
  null-driver misses are not physical GPU or audio-device acceptance tests.
- Adding T-22, `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin`
  and `cargo test --locked -p rizzdaw -- --include-ignored` exited 0. One
  device lifecycle unit test and five integration tests passed: arrange/play/
  save/reopen, undo and asynchronous saves, missing plugins and unknown
  fields through all writers, kill/recovery, CLAP restart/save/retirement.
- With an isolated profile, `target/debug/rizzdaw --null-audio target/fixture-integrator/perf.rizz`
  opened a native window. Sending Space twice showed transport advance to
  `1.2.616` and return to `1.1.000`. A window close request exited 0.
  [Screenshot during playback](../screenshots/linux-native-play.png).

## Pre-existing Linux differences

Before the T-22 overlay, `xvfb-run -a bash scripts/check-linux.sh` exited 1.
Workspace tests exited 101 (492 passed, 7 failed, 1 ignored); all seven
failures were UI shell snapshots. Format, Clippy, fault injection (65 passed),
offline cargo-deny and clean-room checks exited 0. The eight differing PNGs
were byte-identical to the corresponding Linux outputs from unmodified main.
Against the committed references, maximum RGB channel difference was 2/255,
alpha unchanged.
Forcing GL failed waveform layout creation: three shader storage buffers
required and zero available. Use Vulkan on this host.

## App-inclusive preflight

With T-22 at `c4ee239` and T-30 at `5e04ddb`, the same preflight exited 1.
Formatting, workspace Clippy, 65 fault-injection tests, cached dependency
audit and the clean-room scan (350 files) exited 0. Workspace tests exited
101: 497 passed, 7 failed, 2 ignored. The seven failing test names were
unchanged, but their images revealed a new issue. Seven of the eight PNGs
matched the Linux baseline pixel-for-pixel. `t21_devices_dock_1280x720`
changed within the dock area; the snapshot diagnostic rose from `Diff: 1`
to `Diff: 232675`.

T-22 follow-up `046dbaa` restored the three-device demo fixture, including
stable-ID compressor readings. The targeted test returned to `Diff: 1`.
The original and corrected Linux dock captures have the same SHA-256:
`faa95848f5169cc06d6bc6034dc73b24bb55b0d98a681e80e3aa4298248ea8d5`.
No goldens or comparison thresholds were changed.

At `046dbaa`, `xvfb-run -a bash scripts/check-linux.sh` again exited 1:
497 passed, 7 failed, 2 ignored. Now **all eight** generated PNGs matched
the Linux baseline byte-for-byte. All five other steps exited 0. The separate
`cargo test --locked -p rizzdaw -- --include-ignored` rerun passed all six tests.

## Real-app journeys

The first GUI rerun with T-30 `c74ed31` passed 13 of 14. In J-7 a symlinked
target directory caused the parent and writer subprocess to use different
spellings for the same media directory. Relaunch preserved the audio but
changed the relative paths. `a7d7d3b` validates directory identity and passes
the original fixture path to the writer. The document equality check remains.
This fixes the harness; project paths opened through different aliases remain
a case to review separately.

With T-22 `046dbaa` and T-30 `a7d7d3b`, the integrator reran:

```sh
cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture
cargo clippy --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui --locked --all-targets -q -- -D warnings
```

Both exited 0: **14 passed, 0 failed, 0 ignored in 32.46 s**. The save,
autosave and `RizzApp` save writers each reported `signal: 9 (SIGKILL)`.
The app test exercised the actual timer, recovery dialog, restored save and
subsequent clean launch. `pwsh -NoProfile -File scripts/cleanroom-check.ps1`
exited 0 with 352 files scanned. The real-app journey harness uses in-memory
egui windows and null audio. The native Xvfb smoke run above is separate.

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` exited
127 on Linux (`powershell: command not found`). Windows verification, physical
output and reconnect tests, third-party editor checks, reference performance
and owner visual review remain open.
