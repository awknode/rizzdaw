# T-193 P4 · layout cache and catalog — Linux

Base `ecb309d`, independent red `61c020a`, implementation `6de5d6e`,
`task/T-193-P4`. Linux x86_64 debug tests, one build job. Targeted plugin
checks only; independent review and combined P2/P3/P4 gate pending.

## Control paths and rollback

* [Cache](../../crates/rizz-plugin/src/cache.rs): retain v1 and the exact
  path/size/mtime key. An additive `probe_generations` map records each
  successful module independently, including after cancellation. Absent is
  legacy; strict = 1; only `RIZZ_MAIN_ONLY=1` selects generation 2. See
  [Rust var_os](https://doc.rust-lang.org/std/env/fn.var_os.html),
  [Serde default](https://serde.rs/field-attrs.html#default) and
  [CR-007](../changes/CR-007.md). No callback or project schema work.
* Desktop `Plugins::new` uses startup discovery: new or changed files and
  explicit retries only. Settings and Library Rescan use `ScanService` with
  policy refresh, as does CLI `scan-plugins` via `scan_with_cache`. Both
  share the decision in `ScanCache`. Reprobe unchanged stale unsupported
  successes once per policy transition, including ambiguous untagged legacy
  VST3 `None`. Fully routed modules stay warm. A multi-class module is one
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
