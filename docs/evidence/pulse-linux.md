# Pulse preview · Linux integration · 2026-12-12

Built from Create `1b81eae`. See the [user walkthrough](../pulse.md),
[engineering references](../pulse-design.md) and [Windows handoff](../HANDOFF.md).
Use the pinned Rust toolchain with `CARGO_NET_OFFLINE=true`,
`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_INCREMENTAL=0`, `CARGO_BUILD_JOBS=2`
and `WGPU_BACKEND=vulkan` as in the previous candidate.

## Sound and timing

- Opened Afterglow Mix at 120 BPM in a native 1440×900 Xvfb window with
  null audio. Used MIDI Studio → Drums → Print to Arrange. Compared the
  resulting WAV with `rizzdaw-cli beat pulse <new.wav> --bpm 120`.
  Both 768,068-byte files had SHA-256
  `e74e0aae9f387ea6c2e5e824f13364d6cba31dda171d14df4a512698968b49c9`.
  The [drum capture](../screenshots/pulse-drums.png) is from the running app.
- Generated 3-second stereo PCM16 tones at 48 kHz with Python's `wave` and
  `math.sin`. Compared `rizzdaw-cli analyze <file.wav>` with
  `ffmpeg -nostats -i <file.wav> -filter:a ebur128=peak=sample -f null -`.
  Sample peak is the largest decoded sample; no true-peak claim.

| Signal | RizzDAW LUFS | Reference LUFS | Sample peak dBFS | Correlation |
|---|---:|---:|---:|---:|
| 1 kHz, 0.10 amplitude | −19.99 | −20.0 | −20.00 | +1 |
| 440 Hz, 0.35, reversed right | −9.80 | −9.8 | −9.12 | −1 |
| 60 Hz, 0.60 | −8.03 | −8.0 | −4.44 | +1 |
| Silence | null | −70.0 floor | null | null |

## Session takes

Ran the native app against a local PulseAudio null sink and monitor via
ALSA. Fed an Afterglow render as virtual microphone input. With Punch at
one bar, two passes, count-in off and 120 BPM, the recording completed
at four seconds. Both mono float WAVs contained 96,000 frames at 48 kHz.
Their peaks were −5.38 and −5.72 dBFS. Two entries appeared in the session
picker, and the last complete pass was imported. This checks splitting on
one input stream, not acoustic latency, device synchronization or backing
loop alignment. The earlier manual-stop trial was terminated during capture
and is excluded from the pass measurements.

After T-91, repeated the virtual recording and captured the corrected
[take picker](../screenshots/pulse-takes.png). Both WAVs were 384,068
bytes. The geometry tests now check accessible labels as well as overlap.

## Human to agent

In Afterglow Mix, selected Lead and chose **Ideas → Open filter**. The
original copy button did not reach the X11 clipboard; enabling the optional
clipboard backend conflicted with dependency policy. T-95 replaced the
button with **Save recipe…**. No dependency or policy change was retained.
In the running app under Xvfb, used a temporary stand-in for the Zenity
picker to supply `Lead idea.json` as the destination. The app wrote the
recipe and `rizzdaw-cli plan examples/afterglow/Afterglow-Mix.rizz.json
"Lead idea.json"` returned `dry_run: true`, `changed: true`. The cutoff
action targeted Lead's UUID with 300 Hz at tick 0 and 16,000 Hz at 3840.
This exercised the actual Save button and file writer, not a real OS picker.

## Integrated checks

Product candidate `418d33c`; subsequent changes cover guides, captures
and the catalog regression probe. Run in the Linux environment above:

| Command | Result |
|---|---|
| `cargo test --locked -p rizzdaw -p rizz-test-plugin --features rizz-test-plugin/instrument --test instrument_print` | One isolated child test passed during T-92 integration, before T-95. |
| `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` | Passed with the ordinary fixture. |
| `xvfb-run -a bash scripts/check-linux.sh` | **Exit 1**. Workspace tests: 750 passed, seven GPU comparisons failed. Formatting, strict Clippy, 75 persistence fault tests, offline dependency policy and clean-room guard passed. |
| `cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture` | 15 passed in 33.84 s. Seeded the standalone lockfile from the workspace and ran `cargo metadata --offline --manifest-path tests/journeys/Cargo.toml --format-version 1` first. |
| `python3 scripts/check-pulse.py` | Passed. Side Street −19.37 LUFS, −4.91 dBFS. Verified swing, slice, output guards, phase and a 107 BPM four-bar mix. |
| `python3 scripts/check-mcp.py` | Passed. Includes writing a beat, attaching it to a new project and inspecting the four on-grid clips. |
| `python3 scripts/check-create.py` | Passed with all 13 catalog actions in one batch, including a beat. The 124 BPM example emitted a source-length warning: one bar is 92,903.23 frames at 48 kHz; rounding absolute bar boundaries can request one frame beyond the 92,903-frame WAV. Playback clamps to available audio. |
| `python3 scripts/check-mix-map.py` | Passed: routing, mute isolation, layout neutrality and block invariance. |
| `python3 scripts/check-live-midi.py` | Passed at both 48 and 44.1 kHz. |
| `python3 scripts/check-afterglow.py` | Passed: 384,000 stereo frames, identical PCM24 at 64/512/4096. |
| `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` | **Exit 127**, native Windows PowerShell unavailable. No merge. |

GPU failures: demo and gallery at both sizes, devices dock, empty main
window and palette/shortcuts. Windows references and thresholds are intact.
The Studio strip changed, so review the actual visual differences on Windows.
Physical recording, MIDI hardware, third-party CLAP listening, the native
save dialog, an installed MCP client, release packaging and reference
performance remain unverified. See [handoff](../HANDOFF.md).
