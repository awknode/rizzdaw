# T-202 · Linux integration after the Windows 0.8.3 merge

## Verified cumulative checkpoint · `de48e14`

`preview/core-architecture` advanced from `861eab7` to
`de48e149162f165d366db4d80a88c6b44888ab43` by fast-forward. The exact clean
source in `arch-recheck` passed the complete Linux gate after the owner
decision on version 2 pairings. From the worktree root:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 xvfb-run -a bash scripts/check-linux.sh
python3 -B tools/check-assets.py --base origin/main
git diff --check origin/main HEAD
```

All exited 0. The latter two used the identical commit in `arch-verified`.
The workspace summaries with zero filtered tests total **1,356 passed, 0
failed, 28 ignored**. The separate persistence fault-injection stage passed
**76**. Formatting, strict workspace Clippy, dependency policy and cleanroom
(1,892 files) passed. Log `/tmp/opencode/core-gate-de48e14.log`, SHA-256
`1388a05388c331c888efabde009544a395757e32593bf268171832b157b50e55`.
The separate ignored-test results below identify their exact revisions;
do not add them to the workspace count. Native Windows checks, commercial
plugins, device measurements and human listening remain in the
[Windows handoff](../handoff/core-windows.md).

On the separate `task/T-202-link-proof` branch at `8d1551c`,
`python3 -B -m unittest discover -s tools -p 'test_*.py'` exited 0 (102 tests).
The extra tests model recovery after lost replies and workshop snapshot,
timeout and cache limits. Independent review of the corrected fixtures found
no remaining in-scope blocker. They do not implement authenticated desktop
pairing or authorize a production workshop renderer.

I did not access forbidden sources (§0.2).

## Comparison source

Comparison source `8732795`; Windows production history through `eb6a407`.
The [earlier preflights](T-202-linux.md) cover the individual milestones.
Results here are tied to the named builds. Commands using Cargo below have
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1`
as a prefix unless a different target is given.

## Reset, cancellation and desktop recovery

At `3ab1795` the filtered `paged stretch::` run passed 32 and failed one.
The reset test tried to open over an outstanding print without confirming
discard. The revised test first asserts that ordinary open fails and then
confirms discard. At `b649d98`, in `arch-recheck`:

```sh
cargo test --locked -p rizzdaw --lib -- paged stretch:: night_market_paired_gain_journey
cargo test --locked -p rizz-media --lib stream::
cargo clippy --locked -p rizzdaw --lib --tests --no-deps -- -D warnings
```

Exit 0: 36 desktop and 14 media tests passed. Logs: `/tmp/opencode/core-paged-merged.log`
and `/tmp/opencode/recheck-b649d98.log`. Includes shared invalidation after
the last read, unpublished-file cleanup without a UI tick, charge retention
across reset, and a held resample with Stop and rapid rate changes. Later
fallback and audition changes require separate reruns.

## Offline and plugin checks

At `b649d98` in `arch-delivery`:

```sh
cargo test --locked -p rizzdaw-cli --lib --bins --test cli --test review
cargo test --locked -p rizz-engine --test stream_source --test rt_safety
cargo clippy --locked -p rizzdaw-cli -p rizz-engine -p rizz-media --all-targets --no-deps -- -D warnings
bash /tmp/opencode/rd-env python3 -B scripts/check-mcp.py --cli "$PWD/target/debug/rizzdaw-cli"
bash /tmp/opencode/rd-env python3 -B tools/render-parity.py "$PWD/target/debug/rizzdaw-cli" /tmp/opencode/q1-b649d98 --revision b649d9875434a70d66ebcbe2ef0101c0e574514d --profile dev-debug0 --generated-only --plugin /dev/shm/c181/debug/librizz_test_plugin.so --baseline /dev/shm/c181/quick
```

Exit 0: 51 CLI, 29 streaming/RT tests, two ignored RSS probes. MCP smoke
passed. The generated oracle rerun produced 70 renders and 140 identical
comparisons (35 repeats, 70 block pairs, 35 same-host reference comparisons),
zero differing words and zero maximum and RMS error. CLI SHA-256
`eead5579f5b117c84957ce5a6ce827fcbd63258a55887c817d9721c570c2c9a6`.
Logs: `/tmp/opencode/delivery-b649d98.log`, `/tmp/opencode/q1-b649d98/report.json`.
See [the earlier full Float32 run](T-181-linux.md), [native remaps](T-202-vst3-reconcile-linux.md),
[CLAP process failure](T-202-clap-fault-linux.md), [restart behavior](T-202-restart-linux.md)
and [large blocks](T-202-demand-linux.md). The plugin suite at `b649d98`
passed 67, two ignored. Independent re-review found no remaining blocker in
the synchronous remap, retry, processing failure and large-block cases.

The separate commands `python3 -B tools/test_link_proposals.py` (9 passed),
`python3 -B tools/test_workshop_review.py` (19 passed) and
`python3 -B tools/test_link_proof.py` at `d045257` (16 passed) used no live
credentials. The [v2 proof](T-195-proof-linux.md) remains a fixture.

## Full gate history and asset review

At `0ff9657`, `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/core-clean-0ff9657 CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 xvfb-run -a bash scripts/check-linux.sh`
exited 1. Unfiltered summaries: 1,328 passed, 2 failed, 26 ignored. The
failures were the unconfirmed reset and the asset check. Fault injection
passed 76. Formatting, Clippy, deny and cleanroom exited 0. Log:
`/tmp/opencode/core-gate-0ff9657.log`.

`python3 -B tools/check-assets.py --base origin/main` exited 1 before
`20d1e66`. All 64 reports named one blob already on `main`. With the
[owner-approved pin](../assets-policy.md), the same command exited 0 at
`6d2c37c`. A temporary Git repository accepted the exact staged PNG and
rejected both a one-byte change at the same path and the identical blob at
`other.png` (exit 1 each). The published Windows PNG is byte-identical.

## Reset and asset gate rerun

At `6d2c37c` in `arch-recheck`,
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 xvfb-run -a bash scripts/check-linux.sh`
exited 0. Workspace: 1,352 passed, 0 failed and 26 ignored. Persistence
fault injection: 76 passed. Formatting, Clippy, deny and cleanroom (1,884
files) exited 0. Log: `/tmp/opencode/core-gate-6d2c37c.log`.

In `core`, at `6d2c37c`, with `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/core-clean-0ff9657 CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1`:

```sh
cargo test --locked -p rizz-audio-io --test hygiene
cargo test --locked -p rizzdaw --lib -- paged stretch::
```

Both exited 0 (1 and 38 passed). The target directory name identifies the
original clean build, not the source revision. At `b265273`, same prefix:

```sh
cargo test --locked -p rizzdaw --lib -- paged stretch:: capture::preview
cargo test --locked -p rizz-media
cargo clippy --locked -p rizz-media -p rizzdaw --lib --tests --no-deps -- -D warnings
```

All exited 0: 42 desktop and 47 media tests passed, none ignored. Includes
the replacement between hash and decode, the exact snapshot budget and
invalidation during device setup. Logs: `/tmp/opencode/core-focused-{6d2c37c,b265273}.log`.
Independent review at `b2976b3` found no remaining blocker in these changes.
See [Key export and missing state](T-202-plugin-journey-linux.md) and
[resident/paged comparisons](T-202-media-journey-linux.md) on this build.

At `29eee54` in `arch-verified`, `python3 -B -m unittest discover -s tools -p 'test_*.py'`
and `python3 -B benches/perf/test_matrix.py` exited 0 (64 and 9 passed).

## Recovery fixtures with the real scanner policy

From `arch-recheck`, with `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 RIZZ_FLOW_BIN=$PWD/target/debug RIZZ_LIBRARY_FIXTURE=$PWD/target/debug/librizz_test_plugin.so xvfb-run -a`:

```sh
# 29eee54
cargo build --locked -p rizzdaw-cli -p rizz-test-plugin -p rizzdaw
cargo test --locked -p rizzdaw --lib -- --ignored audio::tests:: session::lanes:: session::library::
# 44da2ad
cargo test --locked -p rizzdaw --lib -- --ignored audio::tests:: session::lanes::tests::automated_clap session::library::
cargo test --locked -p rizzdaw --test export --test plugin_state --test journeys --no-fail-fast -- --ignored
cargo clippy --locked -p rizzdaw --lib --tests --no-deps -- -D warnings
```

Build exited 0. First run exited 101: two passed, three recovery tests
failed with `Plugin(NotFound("org.rizzdaw.test-plugin"))`. The helper tried
to host Cargo's raw library filename. The provenance check expects a module
named with the `.clap` extension. Each test now copies that library into a
private staging directory as `recovery.clap` and keeps it until host teardown.
All original assertions and the production scanner remain in force. Final
three commands exited 0: five library, three export, seven plugin state and
one journey test passed. Logs: `/tmp/opencode/core-ignored-29eee54.log` and
`/tmp/opencode/core-ignored-repair.log`. The new [Night Market loop test](T-202-loop-journey-linux.md)
uses the optional Key module and runs separately.

The generated parity command above was also run in `arch-delivery` at
`b2976b3e88cb1b652db201f82bb405fe181fa823` with that `--revision` and fresh
output directory `/tmp/opencode/q1-b2976b3`. Exit 0, 70 renders, all 140
comparisons identical to their references. CLI SHA-256
`1be5108c9fbf756a5f1a81f1ad1f3f23818ed71e5bb96f3b50063a57427d4a4d`.

## Arrange timing and complete retest

`29eee54` in `core`: with `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/core-clean-0ff9657 CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 xvfb-run -a`,
`bash scripts/check-linux.sh` exited 1. Workspace 1,354 passed, 1 failed,
27 ignored. All 76 fault tests passed. Arrange zoom sweep p95 was 101.51 ms
against the 100 ms debug ceiling. At `7f610b8`, same prefix and identical
UI sources, `cargo test --locked -p rizz-ui --test arrange_perf -- --nocapture`
passed: p50 19.73, p95 49.42, p99 70.52 and max 102.26 ms. The variation on
this VM does not establish release performance.

At `7f610b8` in `arch-recheck`, `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 xvfb-run -a bash scripts/check-linux.sh`
exited 0, with 1,355 passed, 28 ignored, 76 fault tests passed and 1,891 files
scanned by cleanroom. Logs: `/tmp/opencode/core-gate-{29eee54,7f610b8}.log`.

## Link version boundary

The owner requires fresh v2 keys and both peers authenticated on the same
connection for proposals. V1 status and optional playback remain available.
At `c2e14d4`, the dialog still offered proposals. At `74427c5`, the only
constructor enabling local review is compiled exclusively for tests. The
production constructor takes no proposal flag. The four verbs are denied
with either transport setting. The keyboard path goes straight from transport
consent to the appropriate Start action. Independent review confirmed the
constructor boundary. The [native v2 implementation](../changes/CR-draft-T-195.md)
still requires dependency and platform review.

In `core`, with `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/core-clean-0ff9657 CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1`:

```sh
cargo test --locked -p rizzdaw --lib -- palette_consent_is_keyboard_accessible legacy_pairings_reject_every_proposal_verb  # red: one failed, one passed
cargo fmt --all -- --check
cargo test --locked -p rizzdaw --lib link::
cargo clippy --locked -p rizzdaw --lib --tests --no-deps -- -D warnings
```

Red exit 101. Last three exited 0; all 20 Link tests passed. In `arch-recheck`,
`bash /tmp/opencode/rd-env python3 -B scripts/check-mcp.py --cli "$PWD/target/debug/rizzdaw-cli"`
exited 0, including status and transport. Logs: `/tmp/opencode/core-v1-{red,check}.log`.
