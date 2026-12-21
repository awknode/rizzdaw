# T-30 journey harness

Run from the checkout root in PowerShell or bash. Refresh the binaries and
use the standalone package's committed lockfile. The root lock stays read-only.
Build **both debug artifacts first** from this revision: the CLI executable
and the default-feature `rizz-test-plugin` shared library (on Windows,
`debug/rizzdaw-cli.exe` and `debug/rizz_test_plugin.dll` under the target
directory). The test dependency alone can produce just an rlib. A release
build, layout variant or stale scanner is not a substitute.

```sh
cargo build --locked --target-dir target -p rizzdaw-cli -p rizz-test-plugin
cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target
```

With the T-22 application library present, add `--features gui` to include
seven more tests driving the actual `RizzApp`:

```sh
cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture
cargo clippy --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui --locked --all-targets -- -D warnings
```

The GUI tests use egui_kittest's in-memory window at 1920×1080, independent
`AppPaths::under` profiles and `AppOptions { null_audio: true, .. }`. They
use ordinary build artifacts for the plugin scanner. No native file chooser
is opened: paths are provided via startup options or `session.save_as`.
Use `-- gui::` after the feature flag to select the app checks alone. Allow
over 30 seconds for the app kill case: it waits a full autosave interval.

The runner uses `target/debug` for the native CLI and test plugin. For an
isolated build, export one absolute `CARGO_TARGET_DIR` for the whole batch
and omit `--target-dir target` in all commands. The runner looks up binaries
under that root and resolves the fixture directory before creating media.
This lets `C:/...` and `C:\...` target spellings use the same Windows media
paths, with exact document equality still checked after saving. By default it writes
to unique subfolders of `target/journeys` and removes them on success. Set
`RIZZ_JOURNEYS_KEEP=1` and append `-- --nocapture` to the test command to
keep the generated fixtures and print their locations. No third-party audio,
plugins, shell utilities, physical device or global plugin cache required.

J-5 copies the library into its case and invokes `scan-plugins --isolated-file
<absolute-module> --cache <absolute-private-cache.json>` twice. Use only a
disposable cache: this mode prunes other entries. Expect one probe, then one
cache hit and the same single fixture. GUI cases use `isolated_clap_files`
with that copy or an empty list, including on reopen and rescan. Unrelated
files in settings, the module directory or the child `CLAP_PATH` are deliberate
negative controls. No system CLAP or VST3 installation is needed.

Use `-- j7 --nocapture` for the kill cases alone, or `-- j5` for the test
CLAP round trip. Use `--locked` before `--`.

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
  Windows editor smoke, and the plugin portion of J-3/J-6. This journey
  compares the CLAP host's wet output against half a plugin-free CLI render.
  The CLI also renders projects with scanned CLAP effects; its [integration
  tests](../../apps/rizzdaw-cli/tests/cli.rs) cover wet WAV output directly.
- `recovery.rs`: J-7 child processes run `save_atomic` and `write_autosave`.
  A parameter codec pauses verification after temp sync and before rename.
  The parent kills each writer via `Child::kill`, verifies the staged and
  committed files, then starts a **fresh** discovery and restore process.
  Times are controlled.
- `gui.rs` (`gui` feature): Covers the real composition root, including file
  drops, pointer drags, mixer and device fast paths, shortcuts, unsaved guard,
  CLAP controls and state, and null playback scope vs CLI renders.
- `gui/handoff.rs`: apply the Moonrise recipe using the real CLI, open the
  resulting binary project in the native app, restore the pattern in the
  piano roll and verify the filter points and clean session after Mix Map.
  The Radio Walk test creates a song and beat, applies the rack and audio
  actions, then clears and restores the drum draft through the Studio controls.
- `gui/crash.rs`: Ctrl+S through `RizzApp` after two completed autosaves
  (one explicitly requested, one timer-driven). The parent observes the
  worker's real temporary file before killing the child. A fresh app
  restores via the recovery dialog, saves, and reopens after a clean exit.

See [manual script](MANUAL.md) for the Windows
GUI, hardware and listening passes, and [T-30 evidence](../../docs/evidence/T-30.md)
for measured coverage and gaps. This standalone manifest is not included
in the root `cargo test --workspace`.
