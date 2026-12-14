# T-202 — host guard (Linux, base `eacb397`)

R-PLUG-01/02/04. Both native loaders require a unique class ID and the
registry descriptor in its own current, successful scan entry. The host checks
the file on the control thread before loading native code. CLAP checks the
live factory role before creating the class and the actual instance descriptor
before accepting state. Rejected restores keep the original bytes in a missing
slot. Effects need no new approval; instrument consent remains per instance,
ID and file. No public API, audio callback or persistence changes.

## Commands and results

From `arch-host-guard`, each cargo test/clippy command below used the prefix
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1`.

- `cargo test --locked -p rizz-plugin-clap --test host_service`: red (`59a9fae`),
  exit 101, 10 passed / 3 failed / 1 ignored. Registry-only insertion worked,
  the replacement reached native lookup (`NotFound`), and a mislabeled Pulse
  restored state. An intermediate build failed E0599, corrected to
  `plugin_shared_handle()`. Green (`11412be`): 13 passed / 1 ignored.
- `cargo test --locked -p rizz-plugin-clap --lib --test instance --test instrument --test scan --test vst3 --test clap_layout --test vst3_layout`:
  62 passed / 2 ignored at the CLAP fix (28 lib, 9 instance, 3 instrument,
  5 scan, 9 VST3, 8 VST3 layout; mono and CLAP layout matrices require
  external fixture configuration).
- `cargo test --locked -p rizz-plugin-clap --test host_service current_vst3_instrument`:
  red twice, exit 101. Invalid bytes reached envelope parsing, then a real
  captured synth blob reached post-load validation (`StateError` rather than
  `Missing`, regression `dd5ee6b`).
- `cargo test --locked -p rizz-plugin-clap --test host_service`: final green
  (`d372249`), 14 passed / 0 failed / 1 ignored (Xvfb editor).
- `cargo test --locked -p rizz-plugin-clap --test vst3 --test vst3_layout`:
  final 9 + 8 passed, including CR-006 multi-bus effects and instruments.
- `cargo clippy --locked -p rizz-plugin-clap --all-targets -- -D warnings`:
  passed before and after the VST3 guard. Cargo reported existing unused
  workspace dependencies `anyhow`, `clap-sys`, `raw-window-handle`, `realfft`.
- `bash /tmp/opencode/rd-env cargo fmt --check -p rizz-plugin-clap` and
  `git diff --check eacb397`: passed.

## Integration follow-up

After merging the `0030401` candidate, `2fd053b` replaces the interim
`d372249` diagnostic comparison with an explicit expected role. The host and
instrument-print child check the negotiated VST3 role before attaching the
controller or restoring state. Regression `dd5ee6b` is retained.

From `arch-host-guard` with `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/core-role-guard CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1`:

```sh
cargo fmt -p rizz-plugin-clap -- --check
cargo test --locked -p rizz-plugin-clap --test host_service --test vst3 --test vst3_layout --test instrument
cargo clippy --locked -p rizz-plugin-clap --all-targets --no-deps -- -D warnings
```

All exited 0, 37 tests passed with one ignored editor check. Log:
`/tmp/opencode/core-guard.log`.

## Integration risks

- `FileKey` is path/size/mtime, not a digest or an atomic open. A change
  preserving metadata or racing the loader can still run native code.
- Linux fixtures only. Native Windows/MSVC, commercial plugins, the full
  workspace PowerShell gate (`powershell` unavailable), and the separate
  persistence fault-injection suite were not run here.

I did not access forbidden sources (§0.2).
