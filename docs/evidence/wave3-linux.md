# Wave 3 Linux verification

**Current preview:** `cd5471357c04d0937ebe0fd4ac956d02d852e48b` adds T-41
`8c5bd29..e2fd482` to the T-42/T-43 combination below. The integrator
verified the resulting worktree against the task diffs. The locked build
of the GUI, CLI and test plugin passed. The following Linux runs passed:

```bash
xvfb-run -a cargo test --locked -p rizzdaw -- --include-ignored
xvfb-run -a cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture
```

**30 app tests passed**, including the ten new recovery regressions.
**14 journeys passed, 0 failed, 0 ignored in 32.55 seconds.** The standalone
T-41 branch predates T-43's saved-state comparison, explaining the J-5
failure in its handoff. Both J-5 and the two J-7 kill/recovery cases passed
with the combined inputs. The Windows gate remains unavailable on this host.
See [HANDOFF](../HANDOFF.md#build-a-wave-3-preview-without-merging) for the
current helper. The runs below describe earlier revisions.

First combined checkout: T-33 `e3a227b` with the files changed since
`a728ee8` on T-32 `14f9096`, T-35 `e748a3e`, T-36 `b14d507` and packaging
`378a989`. These task diffs have disjoint paths. The verification checkout
is disposable. Do not merge it or the development base into `main`.

## Reproduce

Fetch the task branches and `tooling/notices` or restore the offline transfer.
In a fresh scratch worktree on Linux with the prerequisites in
`docs/linux-development.md`, run:

```bash
git worktree add --detach ../wave3-test e3a227b
cd ../wave3-test
for tip in 14f9096 e748a3e b14d507 378a989; do
    git diff --name-only -z a728ee8 "$tip" | git restore --worktree --source="$tip" --pathspec-from-file=- --pathspec-file-nul
done
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2
# On the test machine Cargo and native dependencies were cached.
export CARGO_NET_OFFLINE=true
cargo fmt --all -- --check
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
xvfb-run -a cargo test --locked -p rizzdaw -p rizzdaw-cli -- --include-ignored
cp Cargo.lock tests/journeys/Cargo.lock
xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture
```

## First run

Formatting and build passed. **22 application and CLI tests passed**,
including the real CLAP fixture. See [T-35](https://github.com/mojomast/rizzdaw/blob/e748a3e/docs/evidence/T-35.md)
for the exporter protocol and [T-36](https://github.com/mojomast/rizzdaw/blob/b14d507/docs/evidence/T-36.md)
for host checks. The exporter requires the CLI beside the GUI, a new output
filename and a destination filesystem supporting hard links.

**Journeys: 13 passed, 1 failed** in 34.30 seconds (exit 101). In
`gui::j6_null_output_matches_cli`, `gui.rs:226` requested samples through
index 97024 from 96768 captured samples. The test stopped before comparing
the full bar. This run established neither a waveform mismatch nor agreement.
T-40 must retain all samples and all comparison tolerances.

## Rerun with T-37 and T-40

From that first combined checkout, apply only the engine/DSP changes and the
journey follow-up. T-40 starts after both export and host changes in `21e6632`.

```bash
git diff --name-only -z a728ee8 f8b6583 | git restore --worktree --source=f8b6583 --pathspec-from-file=- --pathspec-file-nul
git diff --name-only -z 21e6632 4d5efff | git restore --worktree --source=4d5efff --pathspec-from-file=- --pathspec-file-nul
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
xvfb-run -a cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture
xvfb-run -a cargo test --locked -q -p rizzdaw -p rizzdaw-cli -p rizz-engine -p rizz-dsp -- --include-ignored
```

**14 journeys passed, 0 failed, 0 ignored in 33.57 s.** Both audio equivalence
journeys and both crash/recovery journeys passed. J-6 now waits for the
transport cursor and a complete onset-aligned capture before comparing the
96,000 real samples at all three block sizes with the original tolerance.

The four-package run passed its 150 ordinary tests but exited 101 on a
normally ignored documentation example in `rizz-engine/src/alloc_guard.rs`.
The example referenced undeclared `engine`, `out` and `n` variables. This
run predates T-38 and T-39.

At `a2a0a07` the T-37 follow-up replaced that ignored snippet with a real
64-frame callback under the counting allocator. The integrator restored
`crates/rizz-engine/src/alloc_guard.rs` and `docs/evidence/T-37.md` from that
revision and repeated the four-package command above: **151 passed**, including
the executable example. The combined clean-room guard passed (388 files).
Before the documentation fix, the following also exited 0:

```bash
cargo clippy --locked --workspace --all-targets -- -D warnings
xvfb-run -a cargo test --locked -q -p rizz-plugin -p rizz-plugin-clap -p rizz-test-plugin -p rizz-audio-io -- --include-ignored
```

## Linux preflight and plugin-state integration

The Linux preflight at the preceding revision (`a2a0a07`, `4d5efff` and
the first run's inputs) used `xvfb-run -a bash scripts/check-linux.sh` with
the cached dependencies, cargo-deny and Linux `pwsh`. Formatting, Clippy,
65 persistence fault-injection checks, deny and clean-room checks passed.
Workspace tests failed on seven `rizz-ui --test shell` snapshots. The eight
generated `.new.png` files matched the earlier Linux integration captures
byte for byte. No image or comparison threshold was updated.

The next overlay used the changes from `a728ee8..b9275ae` (T-38),
`21e6632..62acff6` (T-39) and `14f9096..2ebb6c9` (review only). The
application build, workspace Clippy, 28 application and CLI tests with
`--include-ignored`, and 75 persistence checks with `--features fault-injection`
passed. The full journey command returned 101: 13 passed and GUI J-5 failed
at the comparison between the editor checkpoint and the reopened document.

A diagnostic copy of the harness printed both decoded fixture states before
the original equality assertion. The only differing blob byte was offset 8:
processed-block count 42 at the undo checkpoint and 51 at save; gain 0.4 and
latency 0 in both. A save can refresh runtime counters without creating an
undo edit. T-43 must test exact saved/reopened equality and separately check
that no edit or other project field changed between the checkpoint and save.

The T-38/T-39 preflight returned 1. In addition to the seven known shell
snapshot failures (again all eight generated files identical to the previous
Linux baseline), `arrange_build_times_32_tracks` reported p95 168.76 ms,
then 122.02 ms on a targeted rerun during concurrent builds. Both exceeded
the debug limit. Formatting, workspace Clippy, 75 persistence checks with fault
injection, offline cargo-deny and the clean-room check all passed. Recheck
the timing on an idle machine before drawing performance conclusions.

### T-37 engine follow-up

`6c63773` adds the backpressure/tempo, transient CLAP checkout and draft
parameter fixes identified in the [second review](T-32-rt-followup.md).
With the input files above plus the `a2a0a07..6c63773` diff, the combined
Git tree was `1f7ee46019477459b4593bd09e83cf4a9533b443`. The integrator
verified the checkout against independently applied task patches using
temporary Git indexes. After rebuilding the GUI, CLI and fixture, this run
passed **160 tests** including the allocation-guard example:

```bash
xvfb-run -a cargo test --locked -q -p rizzdaw -p rizzdaw-cli -p rizz-engine -p rizz-dsp -- --include-ignored
```

The host can now distinguish a busy processor from a missing plugin. Verify
that the app retries transient compile failures after release; a passing
engine retry test alone does not establish automatic app recovery.

### J-5, layout and recovery rerun

Using T-33 `2838e14`, T-42 `36b1566` and T-43 `2d9c31f` with the above
inputs produced tree `6da31c1c7873b0ba177b184172067b28fddb56b3`. The locked
GUI journey run passed **14/14** in 33.35 seconds. J-5 compares the disk
snapshot independently loaded via `open_project` to the entire reopened
document. It checks the checkpoint identity, undo length and extensions,
and verifies that the only permissible difference between checkpoint and
disk is the test plugin's nondecreasing eight-byte processing counter.

The six `cargo test -q --locked -p rizz-ui --test live_docks` tests passed.
The integrator repeated the native smoke test below with the new UI and
T-42 audio recovery; the GUI and CLI WAVs still had the same full-file hash.
This run preceded the T-41 session recovery changes.

T-42 `9b73ad7` adds the busy-processor retry and timeout to this checkout.
`cargo test --locked -p rizzdaw -q --lib audio::tests -- --include-ignored`
passed 4/4, including the bounded retry. The T-42 branch requires the later
T-37 engine (`6c63773`) for `CompileIssueKind::ProcessorBusy`. Apply the
T-42 diff **after** T-37; the excluded T-42 input `e49d6f3` predates this API.

For tree `6a68bc00166dc5cec3f43795b28b8e083a25fb4e`, with T-42 `9b73ad7`
and before T-41, rebuilding the three binaries and rerunning the locked
journey command passed **14/14 in 32.32 seconds**. `arrange_perf` passed on
its own (p95 32.56 ms) and in the subsequent Linux preflight. The preflight
returned 1: seven shell snapshots failed; the eight `.new.png` files were
identical to the earlier Linux captures. The remaining preflight steps
(formatting, workspace Clippy, 75 fault-injection tests, dependency policy
and clean-room check) exited 0. The integrator tested offline restoration
of this revision into a fresh directory via Linux `pwsh` and verified both
the preview tree ID and `cargo metadata --offline --locked --format-version 1`.

## Native export smoke test

With the first run's debug binaries and the T-31 `rizz-perf generate` fixture,
open the generated 32-track `perf.rizz` with `rizzdaw --null-audio` on a
1280×720 Xvfb display using Vulkan. Choose **Project → Export WAV… → Start
export** with the default Float32, 48 kHz, 512-frame settings. In the
integrator's run, the app reported 768,000 frames exported. A separate
`rizzdaw-cli render perf.rizz cli.wav` produced byte-identical output:
6,144,068 bytes, SHA-256
`040cc7ffe5294243d256f0ca643b969c89c602695091e922e68f8b43c4bba8a0`.
The automation terminated the app after the comparison; this check did
not exercise orderly shutdown, physical output or a native file chooser.

![Completed GUI WAV export on Linux](../screenshots/linux-wave3-export.png)

Three one-bar CLI renders (`--range 1 --block N`, N = 64, 512, 4096)
produced identical 768,068-byte files, SHA-256
`d6b67b7694b9114e7995f093a687d84e837e4515027bdde1c0acf90ce74c2958`.
Three further attempts to publish to a symbolic link targeting the project,
a source WAV and a nonexistent path each returned exit 4. The links remained
in place, the two file hashes were unchanged and the missing path stayed absent.

The Windows gate `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
returned 127 on Linux (`powershell` unavailable). Windows verification,
reference hardware and the independent review of the fixes are outstanding.
