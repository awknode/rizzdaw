# T-178 · Production tools and integration checks

Baseline `61017ba`. Commands run under `bash /tmp/opencode/rd-env env
CARGO_TARGET_DIR=/dev/shm/series` with the proposed T-170 Cargo patch
applied locally. Version labels here are milestone targets; see CR-draft-T-178.

* `cargo test --locked -p rizzdaw --lib media::bounce` — passed. A frozen
  track with an opaque future clip field and external device blob survives
  serde, thaw and undo. An old worker cannot apply twice.
* `cargo build --locked -p rizz-test-plugin` followed by
  `RIZZ_LIBRARY_FIXTURE=/dev/shm/series/debug/librizz_test_plugin.so cargo test --locked -p rizzdaw --lib session::library -- --include-ignored`
  — six passed, including capture/recall and chain duplication with a real
  CLAP module. Initial compile failures during wiring (missing module,
  private editor field and an unreferenced library panel) were resolved.
* With `CARGO_TARGET_DIR=/tmp/opencode/series-msvc`, `cargo clippy --locked
  -p rizz-plugin-clap --all-targets --target x86_64-pc-windows-msvc --
  -D warnings` passed after merging transport. Adding `-p rizz-engine`
  to a `--lib` cross-check was blocked by missing Microsoft `ml64.exe`.

## Staged integration

With the environment above:

* `cargo test --locked -p rizzdaw --lib project_menu_opens_production` passed
  after disambiguating the new Plugin library tab from the Plugins button.
* `cargo test --locked -p rizz-engine --test effect_lanes --test live_instrument --test routing_time --test rt_safety` — 32 passed on the combined engine.
  The `session::lanes` desktop test filter matched zero tests; it only compiled.
* `cargo test --locked -p rizzdaw --lib session::arrange` — five passed,
  including duplication with independent automation device IDs.
* `cargo test --locked -p rizzdaw --lib stretch` initially failed on constant
  samples at a marker boundary. Interpolating the difference and pinning the
  endpoint fixed the rounding error. All six passed without changing the test.
* `cargo test --locked -p rizzdaw --lib groove` — eight passed including
  preview and grouped undo.

## Rack and cross-feature testing

* `cargo test --locked -p rizzdaw --lib session::rack` — four passed:
  strict preset handling, undo/redo and reopen, key and velocity boundaries,
  parallel summation at 64 and 256 frames, and rendered macro changes.
* `cargo build --locked -p rizzdaw-cli -p rizz-test-plugin` and
  `RIZZ_FLOW_BIN=/dev/shm/series/debug cargo test --locked -p rizzdaw --lib session::lanes -- --include-ignored`
  — both new automation tests passed. One checks punched intervals and flat
  holds. The other scans the CLAP gain fixture, freezes an automated track
  through the CLI subprocess, checks the gain jump on frame 24,025 of
  48,000 on both channels, saves the container, reopens and restores the
  device and lane. These supersede the empty desktop lane filter above.
* Repeated the `rizz-plugin-clap` MSVC-target lint command after the native
  automation permission changes. Passed. This was a Linux cross-check only.

Windows approval still requires native builds, host sync with external
effects, instrument trust after reopening, device switching and listening.
