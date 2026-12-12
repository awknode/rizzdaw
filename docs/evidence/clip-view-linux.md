# Clip View · Linux integration · 2026-12-12

Base: Sessions `0b31b4b`. Candidate: `preview/clip-view`. See the
[walkthrough](../workspace.md) and [design priorities](../clip-view-design.md).

## What the integration exercises

- [T-122](T-122.md) and [T-123](T-123.md): the native app projects the current
  document into UI geometry. The cache is queried on the GUI thread; no
  callback work, audio decoding, persistent schema or core contract change.
  Night Market yields 28 rolls and 24 beat previews. Its remaining 18 clips
  use waveforms. Unsupported or over-budget metadata falls back to audio.
- [T-124](T-124.md), [T-125](T-125.md), [T-126](T-126.md): one display
  preference, one editor dispatcher. Workspace tests click the strip and
  open a drum clip with Ctrl+E while viewing waveforms. They transpose all
  19 Glass keys notes using the compact roll menu, confirm that the timeline
  stays unchanged until Update, then verify the transposition, undo and redo.
- T-128: `studio/song_head.rs` converts sample positions to source time for
  selected, matching clips. Frame boundaries are half-open. Synth timing
  follows project tempo; a beat print uses native duration; the sampler
  already includes the clip trim. The arrangement cursor is paint-only and
  is not an overdub start position. This is a display aid, not device sync.
- [T-127 review](T-127.md) → [T-129](T-129.md) selection and nudge tests,
  [T-130](T-130.md) text and palette ownership, [T-131](T-131.md) modal and
  floating-window drop tests, [T-133](T-133.md) labelled drum controls.

## Checks

Linux dev profile, Vulkan under Xvfb, null audio. Screenshots are native
window captures. At 1440×900 checked the mixed timeline, Lantern call,
Arcade, Glass tide, waveform switch and the Afterglow Live melody. At
1280×720 checked the drum drawer, command palette and View menu.

- `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` passed.
- `xvfb-run -a bash scripts/check-linux.sh` at `4c13b74` (same code as
  `a4c282d`, with the workspace test targeting the lower Edit menu):
  **842 passed**, excluding three duplicate child summaries, 15 ignored,
  seven GPU comparison tests failed. Formatting, strict Clippy, all 75
  persistence fault-suite tests, dependency policy and clean-room scan passed.
  The script exits 1. Linux vs Windows references: both demo sizes, devices
  dock, empty window, both gallery sizes and palette/shortcuts. The new
  Ctrl+E row also shifts the right column of the shortcut sheet. Inspected
  the 1280×720 candidate: the row and keys are visible. Review the intentional
  change on Windows. No reference images or thresholds were modified.
- `xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target --locked --features gui -- --nocapture`: 16 passed.
- Ran `python3 scripts/check-NAME.py` for `link`, `mcp`, `create`, `pulse`,
  `mix-map`, `live-midi` and `afterglow`: seven passed.
- Follow-up T-135: `cargo test --locked -p rizz-ui --lib`: 94 passed.
  Reproduced Ctrl+Plus failing while Ctrl+Equals zoomed; after integration,
  three presses of each gave the same zoomed section in the native app.
- Follow-up T-134 at `42429f5`: rebuilt, `cargo fmt --all -- --check` and
  `cargo clippy --locked --workspace --all-targets -- -D warnings` passed.
  `xvfb-run -a cargo test --locked -p rizzdaw --lib --test workspace`:
  138 library and six workspace tests passed, four ignored. Recaptured the
  drawer headers: Lantern call and Arcade both start at bar 5, beat 1.
- `python3 website/build.py`: 70 generated files. Playwright Chromium
  exercised ten lessons, 32 inline screenshot placements, five listening
  cues, four demos and responsive navigation. A cue timed out once with
  the simple local HTTP server; the full run passed with MP3 range serving.

## Windows handoff

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
returned 127 here (Windows PowerShell unavailable). Run the native gate
before merging. Check the [handoff](../HANDOFF.md), including physical
devices, screen readers, Explorer drops and scaled displays. No release
approval or hardware verification is implied.
