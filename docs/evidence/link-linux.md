# Link · Linux integration · 2026-12-12

Started from Pulse `7bb6f7e`. See [design references](../link-design.md),
[Radio Walk](../link.md) and the [Windows handoff](../HANDOFF.md).
Used the pinned Rust toolchain, `CARGO_PROFILE_DEV_DEBUG=0`,
`CARGO_INCREMENTAL=0`, `CARGO_BUILD_JOBS=2`, `CARGO_NET_OFFLINE=true` and
`WGPU_BACKEND=vulkan`. Desktop captures use a 1440×900 window under Xvfb.

## Agent-to-musician handoff

Created Radio Walk with `new-song`, `beat` and `apply` from the published
recipe, opened its binary project under null audio, and selected **MIDI
Studio → Drums**. The restored four rows matched the Breaks recipe. Printed
the draft with **Print to Arrange**, then compared it with the original
`rizzdaw-cli beat breaks Breaks.wav --bpm 120` print. Both 768,068-byte WAVs
had SHA-256 `080287025a0ca9b1b870d5d79a54bab9ff1653df0dfbdd5660a90af6ea6e9a79`.
The full arrangement exported 384,000 stereo PCM24 frames with zero samples
at the rails, −2.52 dBFS sample peak and −14.45 integrated LUFS. The
new native journey clears the restored grid and clicks **Undo beat**, then
checks the stored rack and all four printed clips. The catalog regression
applied all 14 operations and rendered at 124 BPM without the earlier
one-frame warning (see [T-103](T-103.md)).

Opened Afterglow Mix, selected Lead, typed `open filter` into Ideas and
pressed F2. The graph rose over two bars. Clicked **Save recipe…** using
a stand-in for the Zenity picker to supply a temporary path. The saved JSON
targeted Lead by UUID with 300 Hz at tick 0 and 16,000 Hz at tick 7,680.
`rizzdaw-cli plan examples/afterglow/Afterglow-Mix.rizz.json "Lead idea.json"`
accepted that file. The OS picker itself remains unverified.

## Running desktop to MCP

Opened Afterglow Mix with the null driver. Used Ctrl+K to start Agent Link
and a test stand-in for the picker to select a new private JSON in the
app's proposed directory. Sent real MCP `initialize`, `tools/call` and
`notifications/initialized` messages over stdio with the Python bridge
configured for the pairing. The live connection used the actual loopback
desktop listener. This did not test installation in a third-party client.

- With desktop transport disabled, the client read seven tracks, 120 BPM
  and 48 kHz. Even with `--allow-transport`, Play returned `transport_denied`.
  After Ctrl+Alt+D the old connection returned `link_unavailable`.
- The first transport-enabled run caught Pause returning to the earlier seek
  position. After [T-105](T-105.md), seek to 3,840 was observed at frame
  96,000. Play advanced to tick 5,233. Pause observed 6,461 and the next
  status held 6,461. Play resumed and advanced to 7,649. Stop returned to
  6,461. Revoking the session again made subsequent status calls fail.

## Recording timing and instrument automation

With a virtual PulseAudio input and picker stand-ins, chose generated
48 kHz WAVs in Record → Check timing. A delayed copy of the reference
measured 600 frames late, or 12.50 ms, and proposed −13 ms for future
takes. The [timing screenshot](../screenshots/link-timing.png) records the
preview before applying it. This is a file offset check, not hardware latency.

Built the gated instrument with `cargo build --locked -p rizzdaw -p
rizz-test-plugin --features rizz-test-plugin/instrument`. Copied the test
library as a CLAP in a temporary profile, scanned, then restored the ordinary
fixture build. `cargo test --locked -p rizzdaw -p rizz-test-plugin --features
rizz-test-plugin/instrument --test instrument_print` passed the isolated
child test. Loaded the 19-note Afterglow Mix lead, chose **Discover
parameters** and set Level to 22%, 48.5%, 74% and 100%. **Print with
automation** produced 384,000 float stereo frames. Absolute left sample
peaks per bar were 0.1802, 0.3933, 0.6118 and 0.8189. See the
[step editor](../screenshots/link-print.png).

## Integrated checks

Product commit `5f820c2`. Commands below ran from the Link worktree. The
standalone journey package used a copy of the root lockfile resolved with
`cargo metadata --offline --manifest-path tests/journeys/Cargo.toml --format-version 1`.

| Command | Result |
|---|---|
| `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` | Passed. |
| `xvfb-run -a bash scripts/check-linux.sh` | **Exit 1**. 776 workspace tests passed; seven GPU comparisons failed. Formatting, strict Clippy, 75 persistence fault tests, offline dependency policy and clean-room guard passed. |
| `cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture` | 16 passed in 33.95 s. |
| `cargo clippy --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui --locked --all-targets -- -D warnings` | Passed. |
| `cargo fmt --manifest-path tests/journeys/Cargo.toml --check` | Passed. |
| `python3 scripts/check-link.py` | Passed: Radio Walk, non-destructive draft variation and delay sign. |
| `python3 scripts/check-mcp.py` | Passed: guarded tools, mock live peer, redaction, deadlines, timing, song creation and edits. |
| `python3 scripts/check-create.py` | Passed: all 14 catalog operations and Moonrise PCM invariance. |
| `python3 scripts/check-pulse.py` | Passed: velocity grid, swing, slicing, measurements and repeats. |
| `python3 scripts/check-mix-map.py` | Passed: groups, parallel effects, ducking, automation and block invariance. |
| `python3 scripts/check-live-midi.py` | Passed at 48 and 44.1 kHz. |
| `python3 scripts/check-afterglow.py` | Identical PCM24 at 64, 512 and 4096 frames. |
| `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` | Exit 127. Native Windows PowerShell unavailable. No merge. |

The seven comparisons are the two demo sizes, two gallery sizes, devices
dock, empty main window and palette/shortcuts. These are the same test names
as Pulse, not proof of identical pixels. Review on Windows with the original
references and thresholds. `git diff --check 7bb6f7e` passed.

The package script parsed under Linux `pwsh`. Windows packaging, native
pickers, screen-reader output, hardware, third-party instruments, an installed
MCP client and performance acceptance are outstanding. [T-102](T-102.md)
identifies a pinned WASAPI ownership problem by source review. No Windows
runtime inference is made from these Linux checks.
