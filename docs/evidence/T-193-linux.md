# T-193 P4 · layout cache and catalog — Linux

Base `ecb309d`, independent red `61c020a`, implementation `6de5d6e`,
`task/T-193-P4`. Linux x86_64 debug tests, one build job. Targeted plugin
checks only; independent review follow-up below, combined P2/P3/P4 gate pending.

## Control paths and rollback

* [Cache](../../crates/rizz-plugin/src/cache.rs): retain v1 and the exact
  path/size/mtime key. An additive `probe_generations` map records each
  successful module independently, including after cancellation. Absent is
  legacy; strict = 3; only `RIZZ_MAIN_ONLY=1` selects generation 4. See
  [Rust var_os](https://doc.rust-lang.org/std/env/fn.var_os.html),
  [Serde default](https://serde.rs/field-attrs.html#default) and
  [CR-007](../changes/CR-007.md). No callback or project schema work.
* Desktop `Plugins::new` uses startup discovery: new or changed files and
  explicit retries only. Settings and Library Rescan use `ScanService` with
  policy refresh, as does CLI `scan-plugins` via `scan_with_cache`. Both
  share the decision in `ScanCache`. Reprobe **every** stale successful
  module once per policy transition, including ambiguous untagged legacy
  VST3 `None`. Current-generation modules stay warm. A multi-class module is one
  probe. File failure, reason and retry survive policy switches; a changed
  fingerprint is a different file. Deleted paths leave the cache as before.
* The [scan child](../../crates/rizz-plugin/src/scan.rs) inherits the
  environment and records its generation before calling native code. Its v1
  report adds `probe_generation`. Missing/wrong generation on success fails
  closed: install matched binaries and Retry. Do not mix scanner versions.
* Rollback: unset `RIZZ_MAIN_ONLY` and restart with matching binaries.
  Before any rescan, cache deserialization disables stale effective layouts
  including in raw entries used by `instrument::candidates` and print child
  verification. Class IDs remain for ambiguity checks. Request a rescan for
  current strict reasons. Do not delete the cache. Older executables unaware
  of the tags need a strict rescan with this build before downgrading.
* [P2](T-186-review-linux.md) and [P3](T-187-linux.md) emit effective ports
  and reserved tags. The desktop catalog separates fully routed, main only,
  unsupported with reason and failed class probes. File failures still live
  in Scan & quarantine. A scan cannot prove activation or authorize a session.
  `trusted_instrument` resolves a unique current file; the host separately
  checks the instance approval, ID and file. Library insertion still requires
  review and rechecks the file on commit. CLI instrument trust remains explicit.

## Checks

Each Cargo command from this worktree prefixed with
`bash /tmp/opencode/rd-env env CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR=$PWD/target`.
Exit 0 unless specified. Four pre-existing unused workspace dependency warnings.

| Command | Result |
| --- | --- |
| `cargo test --locked -p rizz-plugin --test cache_policy` | Red exit 101: both failed; zero legacy probes instead of two and zero after opt-in instead of one. First green 2 passed. |
| `cargo test --locked -p rizz-plugin --quiet` | Intermediate 29 then 30 passed; final 31 passed, 1 ignored layout timing diagnostic. Excludes nested subprocess counts. |
| `cargo test --locked -p rizz-plugin-clap --test host_service scan_service_scans_in_worker_and_isolates_crashes -- --exact` | During development 1 passed, 9 filtered; includes real isolated crash. |
| `cargo test --locked -p rizz-plugin-clap --test host_service --test vst3 --quiet` | Twice including final: 9 + 3 passed, 1 X11 editor ignored. Includes rejected state, missing placeholder and VST3 effect automation/recall. Negative CLAP case logged invalid state. |
| `cargo clippy --locked -p rizz-plugin --all-targets -- -D warnings` | Passed including final. |
| `cargo fmt -p rizz-plugin` and `cargo fmt -p rizz-plugin --check` | Passed. |
| `bash /tmp/opencode/rd-env rustfmt --edition 2024 apps/rizzdaw/src/session/library/{catalog,tests}.rs` | Passed. |
| `bash /tmp/opencode/rd-env rustfmt --edition 2024 --config skip_children=true --check apps/rizzdaw/src/plugins.rs apps/rizzdaw/src/session/library/{catalog,tests}.rs` | Passed. |
| `git diff --check`, `git diff --check ecb309d`, `git diff --check ecb309d..HEAD` | Passed. |

Synthetic cache tests use disposable files and original descriptors, including
strict → main-only → strict subprocesses (`0`, `1`, `true`), warm reload,
partial refresh, quarantine/retry, deleted files, negative class verdicts and
startup vs requested workers. No native adapter enabled by these policy tests.
SHA-256 (raw builds in disposable `target/`, removed; no separate logs):

```text
c6f9a70fdb8894bee7d67ceba83aa2087d0cb86e319e90aa030570594f678034  crates/rizz-plugin/tests/cache_policy.rs
fcb05a668454899b5a1f9f21104615d3f0cd6244bd59125c89e3e5b7a4170e83  CLAP normal
7561ddfba094cbf3f6537ce8ef5e7c1b27b1d821ae8e6ebb886fcde59e903081  CLAP crash_on_scan
58e79c2a3fc253ed25fb97dae988ba6ef94e8653bf18682d89312d8ecd4e5f0a  CLAP no_state
9f7cacf61f2693a358d4c727c568b54d0b3c83e8f705446d16655bd670bc4377  VST3 legacy
```

## Integration pending

Coordinator: build desktop and CLI together. Run `cargo test --locked -p
rizzdaw --lib session::library`, `cargo test --locked -p rizzdaw --test
instrument_print` and `cargo test --locked -p rizzdaw-cli --test cli`.
Desktop tests added for verdicts, duplicate names/IDs, moved file, expired
consent and re-adoption have not run here. Exercise missing-plugin save/reopen,
automation, authorized print/export and rollback with both optional-layout
fixtures. No installed licensed modules tested; every scan/instantiate/editor/
non-silent processing/reopen/print/export cell in the [Windows matrix](windows-vst3-071.md)
needs a fresh result, particularly extra inputs and multiple outputs. Workspace
gates, fault injection, journeys, hardware and Windows checks deferred per
assignment. Keep strict default pending review.

## Independent review follow-up

Base `60cf261`, red `2bfadb4`, repair `a7623b1`. All three review findings
reproduced. Earlier results apply to the first implementation.

* The CLAP scan child now uses `Ports::print` for instruments, with the
  same inactive host and one instance. It checks the native note dialect,
  main role, type and bounds, preserving `[1]` for a lone mono main. Desktop
  `instrument::candidates` already accepts that shape. The live picker and
  `trusted_instrument` require `[2]`; the live instance rejects mono. The
  test checks actual discovery, cache, authorization refusal, live load
  refusal and 605 printed stereo frames (600 at 1.0, five at 0.125 on both
  channels). No ABI change. See CLAP [audio ports](https://github.com/free-audio/clap/blob/main/include/clap/ext/audio-ports.h)
  and [note ports](https://github.com/free-audio/clap/blob/main/include/clap/ext/note-ports.h).
* Generation 1/2 results and unversioned successes are stale. A stereo
  channel count alone does not establish CLAP main/type/note validity.
  On strict rollback a VST3 result negotiated under generation 2 or 4 is
  disabled before rescan even if no extra ports remained to tag. The first
  requested scan revalidates all stale `EntryStatus::Ok` files, including
  ones containing class-level errors. File-level `Failed` stays quarantined.
  No startup policy refresh, implicit consent or default change.

For the standalone mono test, copy only `test-support/rizz-test-plugin/src`
to `target/pulse-mono/src`. In that disposable copy's `instrument.rs` set
`channel_count: 1` and `AudioPortType::MONO`, replace the `let right = ...;`
line with `assert!(iter.next().is_none());`, iterate `(frame, l) in
left.iter_mut().enumerate()` and delete `*r = -*l;`. Use the fixture manifest
in that disposable directory with explicit version `0.7.1`, edition `2024`,
both Clack versions `=0.2.0`, remove remaining workspace-inherited package
fields and replace `[lints]` and its contents with `[workspace]`. No tracked
fixture or manifest edits. SHA-256:

```text
2fe11355d9f1547fca88e3d844e1084a3e5f4f1e88dbd81a50837eceb301cdd6  target/pulse-mono/src/instrument.rs
3317462531d7b00f04104421bbf3c1c06ecb63d57e9e0d98516dce46eb65ded2  target/pulse-mono.clap
eeb34be2f4881b60a73f723d4c1d6d68f4c3198c5905d903990be223fb4ce1ab  crates/rizz-plugin/tests/cache_policy.rs
```

Same Cargo prefix as above, including before the mono environment assignment.
Exit 0 unless specified; subprocess counts excluded. Disposable target removed.

| Command | Result |
| --- | --- |
| `cargo test --locked -p rizz-plugin --test cache_policy --quiet` | Red exit 101: 3 passed, 2 failed (skipped legacy stereo and one of two transition probes). Green 5 passed. |
| `cargo build --offline --manifest-path target/pulse-mono/Cargo.toml --features instrument` then `cp target/debug/librizz_test_plugin.so target/pulse-mono.clap` | Built and copied. |
| `RIZZ_MONO_PULSE=$PWD/target/pulse-mono.clap cargo test --locked -p rizz-plugin-clap --lib mono_scan_keeps_print_only_instrument -- --ignored --exact` | Red exit 101: outputs `[]` instead of `[1]`. Green 1 passed. |
| `cargo test --locked -p rizz-plugin --quiet` | 31 passed, 1 ignored timing diagnostic. |
| `cargo test --locked -p rizz-plugin-clap --test scan --test instrument --test vst3 --quiet` | 5 + 3 + 3 passed, zero ignored. |
| `cargo fmt -p rizz-plugin -p rizz-plugin-clap --check` | Passed. |
| `cargo clippy --locked -p rizz-plugin -p rizz-plugin-clap --lib --tests -- -D warnings` | Passed. |
| `git diff --check 60cf261` | Passed. |

Desktop/CLI integration and broader gates still assigned to coordinator.
Untagged negotiation tested with synthetic cached results; native optional
layout suites, Windows and external modules not rerun in this follow-up.
