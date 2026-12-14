# T-202 · VST3 fixture reconciliation (Linux)

Base `a03c54d`, release reference `e4dadca` (Windows CR-006). The fixture
selects its inventory at build time:

- **Default: seven release classes.** Gain, Synth, Sidechain, Multiout, Mono,
  Wide and Auxes keep their IDs, order, parameters and state tags. Sidechain
  and Auxes are effects. Multiout is an instrument with one note input, no
  audio inputs and three stereo outputs. It needs instrument approval and
  notes for live audio. Only output 0 plays. Mono refuses stereo; Wide reports
  33 input buses. Every audio bus starts active. The host must deactivate
  auxiliaries and supply zero-channel entries with null channel tables at
  their original indices. The fixture rejects auxiliary activation.
- **`RIZZ_VST3_LAYOUTS=1`: 14 classes.** Gain, Synth and the 12 optional
  probes retain their original order. These probes require explicit bus
  decisions and full-width channel tables even on inactive auxiliaries.
  Switch changes from effect to instrument on negotiation; the release
  Multiout has a fixed role. No fixture-specific host exception is needed.

## Checks

From the worktree root, each line below used the prefix
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1`.
All exited 0 on Linux x86-64.

```sh
cargo fmt --manifest-path test-support/rizz-vst3-fixture/Cargo.toml -- --check
cargo clippy --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml --all-targets -- -D warnings
RIZZ_VST3_LAYOUTS=1 cargo clippy --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml
RIZZ_VST3_LAYOUTS=1 cargo test --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml
cargo test --locked -p rizz-plugin-clap --test vst3_layout
cargo test --locked -p rizzdaw-cli --test cli vst3_scan_container_recall_and_worker_render
```

Both fixture runs reported 11 passes. Four tests are shared; three release
and four optional tests return early outside their mode. Release checks
include independent input/output deactivation, invalid inactive tables and
sample-offset note playback. Seven host layout tests passed in their isolated
child builds. The shared CLI test passed with the default module, including
state recall and render comparisons at blocks 64, 512 and 4096.

Native Windows, the full gate and the release host's `--test vst3` remain
for integration. The pre-merge Linux `vst3.rs` still asserts two classes;
use the release tests and constants with the seven-class default. The host
must preserve the two distinct inactive-bus conventions above.
