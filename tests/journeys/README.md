# T-30 journey harness

Run from the checkout root in PowerShell or bash. Refresh the binaries and
seed the stand-alone test package's **local** ignored lock on each checkout
or change to the workspace dependencies. The root lock stays read-only.

```sh
cargo build --locked --target-dir target -p rizzdaw-cli -p rizz-test-plugin
cp Cargo.lock tests/journeys/Cargo.lock
cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target
```

The runner uses `target/debug` for the native CLI and test plugin. It writes
to unique subfolders of `target/journeys` and removes them on success. Set
`RIZZ_JOURNEYS_KEEP=1` and append `-- --nocapture` to the test command to
keep the generated fixtures and print their locations. No third-party audio,
plugins, shell utilities, physical device or global plugin cache required.

Use `-- j7 --nocapture` for the kill cases alone, or `-- j5` for the test
CLAP round trip. The first test command prunes the local lock to the
package's dependencies. On subsequent runs use `--locked` before `--`.

```sh
cargo fmt --manifest-path tests/journeys/Cargo.toml --check
cargo clippy --manifest-path tests/journeys/Cargo.toml --target-dir target --locked --all-targets -- -D warnings
```

## Scope

- `journeys.rs`: J-1 two worker imports, real edit commands and paced null
  output; J-3 background save, independent CLI loads, reopen and re-save.
- `playback.rs`: J-2 fast-path mixer and device changes, meters and scope;
  J-4 gesture, clipboard, undo, redo, plan swaps; J-6 live `Play` PCM vs
  CLI WAV at 64/512/4096 frames. Direct callback calls are allocation guarded.
- `plugin.rs`: J-5 CLI scan, cache, insertion, half-gain and state recovery,
  Windows editor smoke, and the plugin portion of J-3/J-6. CLI render uses
  `NoPlugins` in this checkout, so the wet render is through the real CLAP
  host, DSP, media and engine, checked against half a plugin-free CLI render.
- `recovery.rs`: J-7 child processes run `save_atomic` and `write_autosave`.
  A parameter codec pauses verification after temp sync and before rename.
  The parent kills each writer via `Child::kill`, verifies the staged and
  committed files, then starts a **fresh** discovery and restore process.
  Times are controlled; the app's autosave timer and dialogs are separate.

These are headless checks. See [manual script](MANUAL.md) for the Windows
GUI, hardware and listening passes, and [T-30 evidence](../../docs/evidence/T-30.md)
for measured coverage and gaps. This standalone manifest is not included
in the root `cargo test --workspace`.
