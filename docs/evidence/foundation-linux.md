# Foundation · consolidated Linux verification

Tested `36353f23577fa34c62ddf1a8b25dda55bbd9bf77` on `preview/foundation`,
based on `907ba411b34edb2d7afb7e3c6fac6278559e1f66`. This includes T-158
through T-163. The proposed T-164 writer is outside this stack. Changes
through `460914f` after the tested commit were documentation only.

## Synchronization with Windows Inspire

Windows subsequently integrated Inspire at `bd82e67`. For each task, a
detached `git rebase --onto bd82e67 907ba411` reproduced the same Git tree
as a normal merge of `bd82e67` into the published tip. The branches use
the latter so they can fast-forward without rewriting published commits.
`1758a78` combines the six synchronized branches. Its tree is
`7bdf7d4d264c70a8542bd593f65d883bc54210b7`, exactly the result of
`git merge-tree --write-tree bd82e67 cc137bb`. The Windows changes are
preserved. T-164 was synchronized independently and remains excluded.

## Confirmed post-Inspire run at `1758a78`

Repeated the full build, Linux gate, journeys, release CLI, probes, factory
and showcase command block below with the same isolated target and settings.
Every command exited 0. Formatting, strict Clippy, dependency policy and
cleanroom passed. **1,089 workspace tests passed**, with 16 ignored by
default. Both newly integrated `app::save_path_tests` passed: project saves
normalize JSON suffixes to the container extension and JSON exports keep
the debug extension. The separate persistence fault run passed 76 tests.
At `160a332`, repeating the opt-in command below also passed all 16 tests,
including the collision and plugin retirement regressions.

All 16 GUI journeys and eight probes passed. Factory byte comparison and
rendering succeeded. Afterglow matched at 64/512/4096, and all six showcase
hashes and measured levels exactly matched the table below, with zero
clipped samples. Changes through `160a332` after this run's source checkpoint
were documentation only.

## Standalone runs before synchronization

Each branch passed all 16 GUI journeys, all eight integration probes,
factory comparison/rendering and all six showcase comparisons, including
the T-161 retry described in its evidence. Each passed formatting, strict
Clippy, persistence fault injection, dependency policy and cleanroom.
The workspace gate includes platform images and did not pass everywhere:

| Task | Gate on the original Inspire base |
| --- | --- |
| [T-158](T-158-linux.md) | Nine shell comparisons and a loaded debug arrange sweep; sweep passed separately |
| [T-159](T-159-linux.md) | Nine shell comparisons |
| [T-160](T-160-linux.md) | Nine shell comparisons |
| [T-161](T-161-linux.md) | Nine shell comparisons |
| [T-162](T-162-linux.md) | Nine shell comparisons and three spike comparisons |
| [T-163](T-163-linux.md) | Passed with the Linux references |
| T-164, separate branch | Nine shell comparisons |

Only T-163 carried separate Linux references on its own. The combined
preview uses those plus the reviewed integrated UI changes.

## Gate and integrations before synchronization

The confirmed run exited 0 for every command below. Worktree-specific
target, two Cargo jobs, one Rust test thread, Xvfb and Vulkan. The local
environment wrapper provided Rust, Linux libraries, Python and `pwsh`,
offline dependencies, `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`
and `WGPU_BACKEND=vulkan`. The standalone journeys lock was seeded from
the Inspire worktree. Release artifacts used the preview's own storage
at `/tmp/opencode/foundation-release` via `release` under this target.

```sh
export CARGO_TARGET_DIR=/dev/shm/foundation CARGO_BUILD_JOBS=2
export RUST_TEST_THREADS=1 CARGO_PROFILE_RELEASE_DEBUG=0
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
xvfb-run -a bash scripts/check-linux.sh
xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --features gui --locked -- --nocapture
cargo build --locked --release -p rizzdaw-cli
cli="$CARGO_TARGET_DIR/release/rizzdaw-cli"
for p in link mcp create pulse mix-map live-midi afterglow sound; do
    python3 -B scripts/check-$p.py --cli "$cli"
done
python3 -B examples/factory/generate.py "$cli" --check --render
python3 tools/check-renders.py "$cli"
```

| Check | Result |
| --- | --- |
| Formatting, locked workspace Clippy with all targets and `-D warnings` | Passed |
| Locked workspace tests, `--no-fail-fast` | 1,087 passed, 0 failed, 16 ignored by default |
| `cargo test --locked -p rizz-persist --features fault-injection` | 76 passed, 0 failed |
| Dependency policy and cleanroom | Passed |
| GUI journeys | 16/16 passed, including interrupted save and autosave |
| CLI integration probes | 8/8 passed |
| Factory | Byte comparison and render checks passed |

## Additional fixture run

With the debug CLI and plugin built, Xvfb and `xwininfo` available:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/foundation CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 xvfb-run -a cargo test --locked --workspace --no-fail-fast -- --ignored
```

First run: 15 passed and the export collision fixture timed out. The first
visible button was still moving as the dialog recentered. [T-162](T-162-linux.md)
records the failure and the corrected targeting. At `7e2a342` all 16 passed,
including editor lifecycle, engine and backend fault recovery, input layout,
WAV export, CLAP restart and pending-edit persistence. Only tests and docs
changed since the confirmed product build.

Repeated the standard gate after that test correction at `7e2a342`:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/foundation CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 xvfb-run -a bash scripts/check-linux.sh
```

Exit 0. Formatting, strict workspace Clippy, 1,087 default tests, 76
persistence tests with fault injection, dependency checks and cleanroom all
passed. The 16 opt-in tests above were counted separately.

## Render evidence

The release CLI produced the same complete PCM24 WAV hashes as the Inspire
references at both 512 and 4096 frames, 48 kHz. Zero clipped samples in all
six showcase files. Afterglow also matched at 64 frames.

| Project | Frames | LUFS / dBFS | SHA-256 |
| --- | ---: | --- | --- |
| Gravity | 5,440,000 | −16.06 / −1.60 | `93e029c363475802a369b23d022549441f8c8fdfb9773355b44ddba0874bfb27` |
| Neon Cathedral | 6,451,200 | −15.77 / −1.63 | `0740e2755f8a11ffe2888d5453b1c6f7cc5d4d69ef5c299cf8b1b00e115d2156` |
| Paper Lanterns | 5,760,000 | −16.98 / −1.60 | `1704522f2a1b34092c3eea9660d5b086475d224cf98fd6741ee0fc0bf5892344` |
| Afterglow | 384,000 | Hash probe | `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af` |

## Failures and scope

The initial integrated gate failed on the short recording drawer, Linux
shell and spike images and the debug arrange sweep. The drawer layout and
title caching were corrected and Linux references reviewed separately from
Windows. At `14927f9` the sole remaining gate failure was 220 pixels on
the large demo. The wrap correction restored the two complete labels;
the existing image passed. See [T-162](T-162-linux.md) for timings and
the targeted retest. All comparisons used the original tolerances.

The [one-hour null measurement](T-161-linux.md) exceeded the xrun budget.
This gate does not establish real-time stability, native driver behavior,
audible quality or Windows acceptance. Follow the [Windows handoff](../handoff/foundation-windows.md)
for the hardware and native integration checks.
