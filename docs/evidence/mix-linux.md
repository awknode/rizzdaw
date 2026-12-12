# Mix Map · Linux integration · 2026-12-12

Candidate `be6997f9d273e6d47d5429169bad0ae8d696ff00` on `preview/mix` includes
Studio, Live and T-64 through T-73. See [design decisions and usability
review](../mix-map-design.md) and the [illustrated guide](../mix-map.md).

## Integration checks

Use the pinned toolchain and [Linux environment](../linux-development.md).
These checks used `CARGO_NET_OFFLINE=true CARGO_PROFILE_DEV_DEBUG=0
CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2 WGPU_BACKEND=vulkan`.

| Command | Outcome |
|---|---|
| `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` | Passed. Ordinary test plugin, without the opt-in instrument. |
| `xvfb-run -a bash scripts/check-linux.sh` | Exit 1. Workspace: 683 passed, 7 GPU comparisons failed. Formatting, strict Clippy, all 75 persistence fault-injection checks, offline dependency policy and clean-room checks passed. |
| `cargo test --locked -p rizz-engine` | 115 passed after the combined audio fixes. Includes the callback allocation guard and timing regressions. |
| `cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture` | All 14 journeys passed in 35.35 s. Seeded the standalone lock from the root lock, then ran `cargo metadata --offline --manifest-path tests/journeys/Cargo.toml --format-version 1` before testing. |
| `python3 scripts/check-mix-map.py` | Passed. Identical PCM24 files at 64, 512 and 4096 frames per block. Muting all paths silenced the song. Moving a card and routing a single track through a centered 0 dB group both preserved the output bytes. |
| `python3 scripts/check-live-midi.py` | Passed at 120 BPM / 48 kHz and 93 BPM / 44.1 kHz, including timing, pitch and block invariance. |
| `python3 scripts/check-afterglow.py` | Passed. Original 384,000-frame stereo PCM24 SHA-256 `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`. |
| `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` | Exit 127 on Linux: `powershell` unavailable. Native Windows gate remains mandatory before a merge. |

The mix probe renders independent edits. Peak absolute sample differences
relative to Afterglow Mix were 0.58076 (group mute), 0.05099 (echo send),
0.04630 (room send), 0.06176 (ducking), 0.10729 (volume) and 0.02763 (pan).
These checks establish signal changes, not subjective listening quality.

The seven `rizz-ui --test shell` GPU comparisons that failed on Linux are
the same cases as in [Live](live-linux.md): both demo sizes, both gallery
sizes, devices dock, empty main window and palette/shortcuts. No reference
images or thresholds changed. Review the new Mix Map button and command
palette entry on the local Windows GPU before integration.

## T-69 and native interaction checks

`target/debug/rizzdaw --help` lists the new startup option. Run:

```sh
target/debug/rizzdaw --null-audio --mix-map examples/afterglow/Afterglow-Mix.rizz.json
```

Using Xvfb, temporary profiles and copies of the song, with native input:

- At 1440×900, selected Chords and played the song. The [capture](../screenshots/mix-map.png)
  shows live meters, the volume curve, playhead and both paths to the output.
  Renamed Rhythm to Groove with Enter and verified the new name in the
  Chords destination menu. Esc returned to the arrangement.
- During integration, dragged Chords to Rhythm, undid the connection and
  observed its direct output restored. In another run, patched it again and
  added a fifth volume point. A `.rizz.json` source requires Save As; the
  native file chooser was unavailable in this headless session. For the
  in-place test, used a disposable copy with a `.rizz` filename (input format
  is detected by contents). After returning to the arrangement and using
  Ctrl+S, verified the binary container held the group ID, the original room
  send and the new point at tick 8655. The CLI reopened the saved project
  and rendered 384,000 stereo frames at 48 kHz. Reopened the same container
  in the final native app and confirmed both the route and five-point curve.
  Changed Chords back to Final mix using the menu without dragging; its
  Small room copy and the edited curve stayed intact.
- At 1280×720, checked the empty-state prompt. With 35 tracks including
  long names, verified the first four cards were visible on open and Fit
  showed the whole graph. At that scale the overview is for navigation;
  zoom in or select a card by name to edit it.

## Findings and limits

The [independent review](T-68.md) reproduced four problems. [T-70](T-70.md)
fixed solo leakage and stale delay replay. [T-71](T-71.md) fixed compensated
lane timing and the wet Stop fade. The group-level probe caught a separate
3.01 dB drop, fixed in [T-64](T-64.md). The persistence regression in
`crates/rizz-engine/tests/patch_persistence.rs` checks that a compatibility
side map cannot restore a deliberately disconnected route.

No `rizz-core` contract changes or new third-party packages. The engine now
uses the existing workspace `serde` dependency directly. I did not access
forbidden sources (§0.2).

Outstanding: local Windows verification, device performance and listening,
third-party plugin and physical hardware checks, high-DPI review and the
first-time participant exercise in the design notes. See [handoff](../HANDOFF.md).
