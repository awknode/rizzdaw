# Compose integration · Linux

Candidate `preview/compose`, based on Windows-verified `v0.1.0` (169bf1b)
and the published 0.1.0 website changes through d418239. The tested code
includes 16 feature worktrees and two cross-feature integration passes.
The [workflow guide](../compose.md) includes native Linux screenshots.

## Results

- `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin`: passed.
- `xvfb-run -a bash scripts/check-linux.sh`: **exit 1**. Format, strict
  all-target workspace Clippy, fault injection, dependency policy and
  clean-room checks passed. The workspace test run failed only in
  `rizz-ui --test shell`: seven GPU comparisons (both demo sizes, both
  gallery sizes, empty window, devices dock and palette/shortcuts).
  The same comparison names failed on Linux before Compose. Do not infer
  pixel equivalence from that fact. Review on Windows; no reference or
  threshold changes were made here.
- 201 desktop library tests passed, four ignored; 135 UI library tests,
  19 arrangement interaction tests, nine workspace journeys, 14 engine
  playback tests and three live instrument integration tests passed.
  The native Test Pulse fixture exercised authorization, scheduled notes,
  controls, playback, keyboard release and reopening without retained consent.
- `xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --features gui --locked -- --nocapture`:
  16 passed. The initial invocation lacked `target/debug` in this worktree;
  pointing that directory at the shared build output resolved it.
- `python3 scripts/check-NAME.py --cli ../signal/target/debug/rizzdaw-cli`
  passed for afterglow, link, mcp, mix-map, pulse, create and live-midi.
  The creation probe's original exact catalog check detected three new
  actions. The integrator updated the probe to run all 17 before checking
  the resulting song. Afterglow still renders identically at 64, 512 and
  4096 frames per block (SHA-256 `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`).
- Inspected the inspector at 1280×720 and the piano roll at 1440×900 using
  Vulkan, Xvfb, `--null-audio` and `Afterglow-Live.rizz.json`. Checked
  keyboard clip selection and opening Glass keys with Ctrl+E.

Cargo commands used the local Linux dependency environment and a shared
`CARGO_TARGET_DIR` under `../signal/target`; changed application, UI, plugin
and engine packages were cleaned before combined verification.

## Outstanding

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
returned 127 on Linux (powershell unavailable). Run on native Windows before
merging. Physical MIDI, third-party instrument compatibility, wired timing,
WASAPI recording, listening tests and scaled-display accessibility still
require hardware checks. No new release tag or binaries were published.
