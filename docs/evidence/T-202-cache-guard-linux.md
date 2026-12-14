# T-202 P4 · Shared scan-cache quarantine (Linux)

Base `eacb397`, `task/T-202-cache-guard`. R-PLUG-01, CR-006.

`scan-plugins` discovers platform defaults and `CLAP_PATH`. The desktop can
also discover folders added in Settings. Both save the same profile cache.
`scan_with_cache` correctly prunes to its supplied file list, but the CLI
previously saved that subset as if it covered every desktop folder. The next
scan of an omitted failed file would treat it as new.

The [regression](../../apps/rizzdaw-cli/tests/cli.rs) seeds a disposable
profile with a quarantined CLAP file, a pending VST3 Retry and a separate
in-scope Retry. It runs the shipped CLI, checks its diagnostics and totals,
reloads the shared cache and counts probes on a subsequent wider scan. The
second scan uses a recording probe; the test does not require a GUI or
third-party binaries.

[CLI fix](../../apps/rizzdaw-cli/src/scan.rs): snapshot failures before the
normal scan. Only append a failure for persistence if the pass has no result
for that path and its absolute path/size/mtime still match. This preserves
both Retry states without undoing an in-scope Retry. The check reads file
metadata only; cached paths do not become search roots, child-probe inputs or
load permissions. No omitted success is restored. The summary and failure
messages describe only the CLI pass. The shared scanner, cache migration,
policy generations and audio path are unchanged.

## Checks

Run from the worktree. Cargo prefix unless noted:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1
```

| Command after prefix | Outcome |
| --- | --- |
| `cargo test --locked -p rizz-plugin` | Baseline: 26 unit + 6 cache-policy passed, 1 ignored timing diagnostic. |
| `RIZZ_MAIN_ONLY=0 cargo test --locked -p rizz-plugin --quiet` | 26 + 6 passed, 1 ignored. Includes migration, stale/current policy, quarantine and startup versus requested scan. |
| `RIZZ_MAIN_ONLY=0 cargo test --quiet --locked -p rizzdaw-cli --test cli scan_plugins_preserves_gui_quarantine_without_reporting_or_retrying_it -- --exact` | Red (`d5be9b1` test on base): exit 101, `locked.clap` missing instead of `Failed { retry: false, … }`. Green: 1 passed, 12 filtered. Subsequent wider scan: 1 cached, 1 explicit Retry. |
| `RIZZ_MAIN_ONLY=0 cargo test --locked -p rizzdaw-cli --test cli` | All 13 passed, including real CLAP and VST3 fixture scans and renders. |
| `cargo clippy --quiet --locked -p rizzdaw-cli --bin rizzdaw-cli --test cli -- -D warnings` | Passed. Cargo emitted four existing unused workspace dependency warnings. |

`bash /tmp/opencode/rd-env cargo fmt --check -p rizzdaw-cli` and
`git diff --check eacb397` passed. CLI builds gated on more than 5 GiB
free on `/`. Targeted Linux checks only; no full workspace/Windows gate,
interactive desktop, concurrent cache-writer or installed-plugin verification.
