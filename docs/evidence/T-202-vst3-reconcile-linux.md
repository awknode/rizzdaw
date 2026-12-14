# T-202 — VST3 bus reconciliation (Linux)

## Synchronous processing notifications

Independent review of `d17a5cc` found a second window after segment entry.
At `cdf22a9` the COM double remapped parameters during `setProcessing(1)`
and still received a process call. Remapping inside `process` also leaked
four samples at 0.5. Both red tests failed (exit 101). `b649d98` checks the
atomic suspension latch after start and before acknowledging the chunk. It
discards invalidated output and feedback, leaves edits queued, and still
balances a successful start with a stop. No new locks, allocation, waiting,
logging or teardown in the callback. No attempt to interrupt a native call
already in progress.

With `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1` in `arch-verified`:

```sh
cargo test --locked -p rizz-plugin-clap --lib vst3::audio::tests::remap_  # red
cargo fmt --all -- --check
cargo test --locked -p rizz-plugin-clap --lib --test vst3 --test vst3_layout --test host_service
cargo clippy --locked -p rizz-plugin-clap --all-targets --no-deps -- -D warnings
```

The final three commands exited 0: 31 library, 14 host-service, 9 VST3 and
13 VST3 layout tests passed; two ignored. Logs: `/tmp/opencode/verified-vst-{red,green}.log`.

Built on `a03c54d` (`task/T-202-win-vst`), comparing the `7c30ea7..e4dadca`
VST3 delta and `e4dadca` CR-006, production evidence and code. No Windows
history merged in this worktree.

| `RIZZ_MAIN_ONLY` | Scanner and processor |
|---|---|
| unset / other | CR-006 physical descriptor, up to 32 buses per side, widths 0–16 after negotiation. Only routed bus zero needs main type; accept default metadata on other buses. Propose existing or fallback stereo arrangements on inactive buses. Re-read widths even on decline. Reject changing counts. Preserve mono diagnostics, require stereo at runtime. Zero channels, zero silence flags and null channel array for each inactive slot. |
| `0` | Explicit strict rollback: reject auxiliary layouts and validate the actual post-negotiation role. |
| `1` | P2 inventory and sample budgets, main-only descriptor/tag, inactive slots keep full channel count and arrays of null sample pointers. |

The UI prepares tables and moves them into one checkout. Both paths rebind
entries per segment, activate only stereo mains and the instrument note input,
and retain reverse-order rollback, the suspension latch and queued edit
acknowledgment after successful processing. No environment, allocation or
locking work added in processing. An in-process COM double verifies 32-slot
tables, including instruments with zero or 32 inputs, and poisons inactive
entries between chunks. The width tests exercise 0, 16, negative and 17,
including totals beyond the P2 cumulative limit.

## Commands on Linux

Red before implementation (exit 101): `Key` reported `Extra(Input, 1)` and
no layout. Green in the combined run below.

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-plugin-clap --test vst3_layout production_default_reports_physical_ports_and_accepts_stereo_fallback
```

Final checks, all exit 0. Tests: library 28, `vst3` 3, `vst3_layout` 8;
the nested child test output is not counted twice. Cargo reported existing
unused workspace dependency warnings.

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-plugin-clap --lib --test vst3_layout --test vst3
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo clippy --locked -p rizz-plugin-clap --lib --test vst3_layout --test vst3 -- -D warnings
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo fmt --check -p rizz-plugin-clap
git diff --check
```

## Integration boundary

Merge this patch first. When bringing in `e4dadca`, retain this patch's
complete `src/vst3/{audio.rs,audio/tests.rs,component.rs,mod.rs}` under
`crates/rizz-plugin-clap` (including for clean textual merges). The adapted
Windows bus probe and COM checks are already included. Take Windows editor
changes separately. Keep the 14-class `RIZZ_VST3_LAYOUTS=1` fixture for
`vst3_layout` and the seven-class production fixture for Windows `vst3`
tests. The P2 fixture requires full-width inactive arrays, so the new
default scanner case uses its multi-bus classes only for discovery and
processes a declined stereo class. Re-run production multi-bus processing
with the Windows fixture and CR-006 core, host, cache and trust gates in place.

Not run here: integrated Windows additions (including parameter-cap bump),
native Windows probes, real plugins, full workspace/PowerShell gate, GUI,
hardware and persistence fault injection. The baseline host still has the
pre-CR-006 insertion gate. No new contracts or dependencies requested.
I did not access forbidden sources (§0.2).

## Post-integration review — `eacb397` (0.8.3)

The earlier integration boundary above describes the initial patch. This
follow-up used the merged CR-006 gates and all seven production classes.
Three additional **optional** cases bring `RIZZ_VST3_LAYOUTS=1` to 17 classes.

- `SetupWidth` changes output width 2 → 4 in setup without changing counts.
  `ActiveRole` changes main → aux in `setActive(true)` at the same width.
  Production re-reads physical audio widths, routed main roles and the
  instrument note input after negotiation, setup and activation. It compares
  all audio widths to the negotiated layout and checks event counts across
  activation. Failure after `setActive` deactivates and unwinds enabled buses
  in reverse order. `ActiveRole` rejects retries with buses left on; the test
  verifies that retry renders the expected signal under the allocator guard.
- `Remap` reports a new parameter ID with an edit pending. On rescan or
  activation, changed or unreadable ID tables permanently suspend that
  instance. Stale feedback is drained without forwarding, parameter metadata
  is cleared, and state, edits and checkout fail until **re-instantiation**.
  This avoids reinterpreting queued edits or replacing controls underneath an
  editor handler or processor. An ordinary restart cannot clear the latch.
  The test checks silence under the allocation guard, retirement, failed
  restart checkout, rejected edits and successful fresh-instance playback.

Red and green (same command): exit 101 before fixes, with both invalid
topologies accepted and stale checkout succeeding after retirement; then
exit 0, all three passed.

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-plugin-clap --test vst3_layout review_
```

Integrated Linux checks, all exit 0. Library 28 passed, one existing optional
mono CLAP test ignored (`RIZZ_MONO_PULSE`); `vst3` 9/9 and `vst3_layout`
11/11. Both fixture runs reported 11/11 (mode-specific tests return early
in the other configuration). Cargo still reports unused workspace entries.

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-plugin-clap --lib --test vst3 --test vst3_layout
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RIZZ_VST3_LAYOUTS=1 cargo test --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo clippy --locked -p rizz-plugin-clap --all-targets -- -D warnings
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RIZZ_VST3_LAYOUTS=1 cargo clippy --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml --all-targets -- -D warnings
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo fmt --check -p rizz-plugin-clap
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo fmt --check --manifest-path test-support/rizz-vst3-fixture/Cargo.toml
git diff --check
```

Risks: ID remaps are detected at UI rescan or activation. In-flight calls
cannot be revoked. Parameter order changes also require re-instantiation;
pending edits cannot be carried to a new instance. Extra metadata queries
are on the UI thread. Real-plugin compatibility with post-activation queries,
Windows probes, PowerShell/workspace gate, GUI and hardware remain unverified.
No contract, dependency or host-service changes. I did not access forbidden
sources (§0.2).

## Final activation review — `3146754` (0.8.3)

Both explicit policies now compare the post-`setActive` inspection with
the exact physical inventory, speaker masks and event counts used for table
construction. A failed query or mismatch unwinds activation before checkout.
`ActiveWidth` (optional class 18) changes the main output to mono on first
activation. Tests cover width and role changes under unset, `0` and `1`,
including successful retries after reverse deactivation.

`kParamIDMappingChanged` now invalidates the current parameter generation
and suspends processing in the UI callback itself. Before polling, the
regression checks silence under the allocator guard, refused edits and
state capture, and hidden stale parameters. Rescan and restart events still
reach the host. Re-instantiation is required even if a later enumeration
would return the same IDs. An already running native call cannot be revoked.

Red/green (same command): exit 101 before the fix, 2 passed and 3 failed:
strict accepted `ActiveRole`, extended accepted `ActiveWidth`, and pre-poll
output was five samples of 0.25. After the fix 5/5 passed, exit 0.

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-plugin-clap --test vst3_layout review_
```

Linux checks below exited 0. Host: library 28, `host_service` 14 (including
the stale VST3 role regression), `vst3` 9, `vst3_layout` 13 passed; two
existing tests ignored (mono CLAP fixture and Xvfb editor). Optional fixture
reported 11/11 with mode-specific early returns. Existing Cargo workspace
dependency warnings remain.

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-plugin-clap --lib --test vst3 --test vst3_layout --test host_service
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RIZZ_VST3_LAYOUTS=1 cargo test --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo clippy --locked -p rizz-plugin-clap --all-targets -- -D warnings
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RIZZ_VST3_LAYOUTS=1 cargo clippy --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml --all-targets -- -D warnings
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo fmt --check -p rizz-plugin-clap
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo fmt --check --manifest-path test-support/rizz-vst3-fixture/Cargo.toml
```

Explicit policies fail closed if an active plugin refuses inspection.
Native Windows/real-plugin behavior, hardware and the full workspace gate
were not verified here. I did not access forbidden sources (§0.2).
