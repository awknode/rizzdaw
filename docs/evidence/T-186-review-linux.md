# T-186 · P2 review repairs (Linux x86-64)

Review base `131e669`, red tests `cbb3c69`, repair `9cc92d1`. Independent
P2 review follow-up, Rust 1.100.1, unoptimized, one build job. Original
in-tree VST3 fixture only. The layout suite launches isolated children and
exercises strict default and `RIZZ_MAIN_ONLY=1` independently.

## Reproduction and recovery

The layout test command below exited 101 on the red commit (3 passed, 4
failed). All seven passed after repair:

| Case | Before | After |
| --- | --- | --- |
| `Restart` during an edit | Before UI poll, the old checkout rendered nine samples at 0.25. | The callback sets the existing atomic suspension flag. The next segment is silent, the edit remains pending, poll reports restart, and after retirement and renegotiation the added input has a table and gain is 0.25. Rendering is allocation-guarded. |
| `Restart` inside `setActive` | Checkout succeeded with invalidated tables. | Activation unwinds, checkout fails and a retry with the new input renders at 0.75. |
| `Switch` declines and replaces its audio input with notes | Scanner reported effect, `MissingMain(Input)`. | Final inventory determines the role. The host requires instrument consent and plays a note at sample 1 under the allocation guard. |
| `Feedback` emits one point per sample | Largest host allocation request was 2,097,152 bytes. | Poll still applies the controller value (0.25 at sample 512); the print child discards notifications each block. Largest request was 819,200 bytes, the stereo result for 200 × 512 frames at 40 kHz. This is a single-allocation measurement, not RSS. |

Suspension applies at the next segment check; it cannot cancel a native call
already in flight. UI thread ownership, retirement and the RT path are unchanged.
Strict mode still refuses extra buses; unset `RIZZ_MAIN_ONLY` to select it.

## Checks

Exact commands from the worktree root (exit 0 except the red run above;
zero ignored tests). Workspace Cargo reported four existing unused manifest
dependencies. The fixture test ran with the optional cases enabled.

```bash
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RIZZ_VST3_LAYOUTS=1 cargo test --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml # 8 passed
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-plugin-clap --test vst3_layout -- --test-threads=1 # red then 7 passed
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-plugin-clap --lib vst3:: # 13 passed, 10 filtered
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-plugin-clap --test vst3 # 3 passed
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo clippy --locked -p rizz-plugin-clap --lib --test vst3_layout -- -D warnings
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RIZZ_VST3_LAYOUTS=1 cargo clippy --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml --all-targets -- -D warnings
bash /tmp/opencode/rd-env rustfmt --edition 2024 --config skip_children=true --check crates/rizz-plugin-clap/src/{vst3/{component,editor,mod},instrument/vst_print}.rs crates/rizz-plugin-clap/tests/vst3_layout.rs test-support/rizz-vst3-fixture/src/{lib,controller,layout,processor,tests}.rs
git diff --check 131e669
```

Fixture SHA-256 (`librizz_vst3_fixture.so`, disposable `target/` removed after checks):

- Layout: `6752f10eda581d773276baa07986ea2006356719656b03911de562afd1823eb9`
- Legacy: `9f7cacf61f2693a358d4c727c568b54d0b3c83e8f705446d16655bd670bc4377`

Targeted checks only. Full gate, integrated engine/app/CLI, Windows native
editors, real plugins and device checks remain for integration. No contract or
dependency changes. I did not access forbidden sources (§0.2).
