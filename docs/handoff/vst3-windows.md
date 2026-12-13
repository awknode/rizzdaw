# 0.7.1 · VST3 native integration

Base: Windows release `3f91b69` (`v0.7.0`). Preview: `preview/0.7.1-vst3`.
Review `docs/changes/CR-draft-T-170.md` first. Root Cargo files are integrator
owned. In a clean integration worktree based on the preview, apply the exact
proposed resolution before locked commands:

```powershell
git apply --check docs/changes/T-170-cargo.patch
git apply docs/changes/T-170-cargo.patch
git diff -- Cargo.toml Cargo.lock
cargo test --locked -p rizz-plugin -p rizz-plugin-clap
cargo test --locked -p rizz-engine --test live_instrument
cargo test --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml
cargo test --locked -p rizz-persist --features fault-injection
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

The patch changes workspace versions to 0.7.1, adds `vst3` and
`com-scrape-types`, and reuses `libloading`. On acceptance commit both root
files and number the CR. Run with an isolated Cargo target. The fixture
tests build a separate test-only module; do not ship it in the installer.

## Native checks

* Run the editor attachment/resize/close test on Windows, then open a
  third-party effect and instrument, including a separate edit controller.
  Test scaling at 100%, 150% and across monitors, plugin-initiated resizing,
  close/reopen and closing the session with the editor open. Check gestures,
  undo/redo, generic controls, bypass and latency changes while playing.
* Scan native defaults, a folder with spaces and a bundle outside defaults.
  Check both CLAP and VST3 variants of the same name. Confirm failed modules
  can be retried, missing/changed modules preserve bytes and unapproved
  instruments do not load. Test stale cache after an upgrade.
* Play MIDI, release, loop, seek and stop; print a remembered patch, reopen
  `.rizz`, enable the instrument and compare the result. Render via CLI
  with and without explicit trust. Check audible output, device-rate change,
  project switching and repeated shutdown under a debugger.
* Record plugin names, bitness, versions, actual negotiated format and any
  unsupported layout. Review licensing and third-party notices before packaging.
  See `docs/vst3.md` for supported scope and known limits.
