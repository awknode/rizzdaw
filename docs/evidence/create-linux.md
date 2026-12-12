# Create preview · Linux integration · 2026-12-12

Product candidate `2fb25e5` on `preview/create` includes the Mix candidate
`f0c33b6`. The [agent guide](../agent-guide.md)
describes the project workflow, [MCP guide](../mcp.md) covers local tool
access and [design notes](../create-design.md) record research and limits.

## Reproduction

Use [the Linux development environment](../linux-development.md) with the
pinned toolchain, offline dependencies, `CARGO_PROFILE_DEV_DEBUG=0`,
`CARGO_INCREMENTAL=0`, `CARGO_BUILD_JOBS=2` and `WGPU_BACKEND=vulkan`.
For the standalone journeys seed `tests/journeys/Cargo.lock` from the root
lockfile, then `cargo metadata --offline --manifest-path tests/journeys/Cargo.toml --format-version 1`.

| Check | Outcome |
|---|---|
| `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` | Passed with the default test plugin. |
| `xvfb-run -a bash scripts/check-linux.sh` | Exit 1. Workspace: 709 passed, 7 GPU comparisons failed. Formatting, strict Clippy, 75 persistence fault-injection checks, offline dependency policy and clean-room checks passed. |
| `cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture` | 15 passed in 33.43 s, including the new recipe-to-native handoff. |
| `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` | Exit 127. Native Windows PowerShell unavailable on Linux. Run this gate on Windows before merging. |
| `python3 scripts/check-create.py` | Editable 32-note lead, four filter points, plan and failure isolation, revision and destination guards, reopen. PCM24 files identical at blocks of 64 and 4096 frames. Clearing the sweep changed the left channel by up to 0.12068. The starter-song check ran all 12 catalog examples in one batch, then reopened and rendered the variation. |
| `python3 scripts/check-mcp.py` | Passed local tool discovery, read-only restrictions, new song, file guards, dry runs, apply and reopen in the workshop and one level down. |
| `python3 scripts/check-mix-map.py` | Passed routing, wet effects, ducking, volume and pan, mute isolation, layout neutrality, unity grouping and block invariance. |
| `python3 scripts/check-live-midi.py` | Passed pitch, timing and deterministic rendering at 120 BPM / 48 kHz and 93 BPM / 44.1 kHz. |
| `python3 scripts/check-afterglow.py` | Original PCM24 identical at 64/512/4096 frames, SHA-256 `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`. |

The seven failures match [Mix preview](mix-linux.md): both demo sizes,
both gallery sizes, devices dock, empty main window and palette/shortcuts.
No Windows reference images or thresholds changed. [T-80](T-80.md) found
inconsistent UUID selection and fallback to old audio after a clip move.
[T-81](T-81.md) covers the fixes and regression tests.

## Native observations

Real app windows, Xvfb and null audio with temporary profiles. These are
visual and interaction checks; audio verification above used exported files.

- At 1440×900 chose **Generate → Arpeggio → Minor → Drift**, selected bar
  three, created [the 32-note pattern](../screenshots/create-generator.png),
  and used Undo once. The previous empty roll was restored.
- Applied `examples/afterglow/moonrise.recipe.json` to a disposable Afterglow
  Mix copy. Opened the binary result with `--mix-map`, selected Lead and
  [Filter](../screenshots/create-filter.png), and observed playback across
  its four control points. In the arrangement, selected the lead clip and
  used **Load selected MIDI**. The [piano roll](../screenshots/create-roll.png)
  showed 32 notes, four bars, A minor and the Prism voice.
- `rizzdaw-cli new-song <fresh-folder> --bpm 105 --bars 4 --root 57 --scale minor --swing 22`
  returned an inspectable revision and three editable tracks. At 1280×720
  the desktop opened the resulting Song.rizz with waveforms and moving
  meters on Chords, Bass and Lead. PCM24 export produced 438,857 frames at
  48 kHz. The pre-Create CLI rejected `actions` as expected.

The Windows package script parsed successfully with the PowerShell parser
on Linux. Release packaging, the installed Windows client, hardware capture,
hardware MIDI, listening and Windows GPU acceptance remain unverified.
No changes to `rizz-core` contracts. The CLI uses existing workspace `serde`
and `blake3`; the optional bridge uses the Python standard library.
I did not access forbidden sources (§0.2).
