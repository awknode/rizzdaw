# Studio preview · Linux integration · 2026-12-12

Candidate `1ba0ff6` on `preview/studio`, built on `6ea0dac`. Documentation and
screenshots added after verification. This was a native Linux development run,
not the Windows merge gate. No merge into `main`.

## Reproduce the checks

Follow the [Linux setup](../linux-development.md). The run used the pinned
Rust toolchain and cached dependencies and advisory database, with
`CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2
CARGO_NET_OFFLINE=true WGPU_BACKEND=vulkan`. The Xvfb run used Mesa.

| Command | Observed result |
|---|---|
| `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` | Exit 0. |
| `xvfb-run -a bash scripts/check-linux.sh` | **Exit 1.** Format, strict workspace Clippy, 75 persistence fault-injection checks, offline cargo-deny and clean-room checks passed. Workspace: 616 passed, 7 failed, all in the GPU comparison suite. |
| `python3 scripts/check-afterglow.py` | 384,000 stereo frames at 48 kHz. PCM24 files at 64, 512 and 4,096 frames/block all hashed to `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af` (SHA-256). |
| `cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture` | 14 passed in 33.15 s. Seeded the local lock with `cp Cargo.lock tests/journeys/Cargo.lock` and resolved it with `cargo metadata --offline --manifest-path tests/journeys/Cargo.toml --format-version 1` before the locked run. |
| `pwsh -NoProfile -File scripts/package.ps1 -NoticesOnly -Offline -Destination target/studio-licenses-checked` | Exit 0 on the Studio dependency graph. Notices include midir and midly. This did not stage a release build. |

The failed tests were `snapshot_demo_main_window_1280x720`,
`snapshot_demo_main_window_2560x1440`, `snapshot_devices_dock_1280x720`,
`snapshot_empty_main_window_1280x720`, `snapshot_gallery_1280x720`,
`snapshot_gallery_2560x1440` and `snapshot_palette_and_shortcuts`. This is
the same failing set as the [earlier Linux run](wave3-linux.md). No golden
files or comparison thresholds changed. Recheck on the reference GPU.

## Native session

The test drove the debug GUI with xdotool on a 1440×900 Xvfb display and a
fresh disposable profile. PulseAudio ran two isolated 48 kHz stereo null
sinks. The ALSA Pulse plugin presented one as the output and the other sink's
monitor as the default input. This exercised CPAL streams with no physical
microphone. To reproduce, render the demo with the CLI, open a copy of
Afterglow, start a mono take and play the rendered WAV into the feed sink
using `paplay --device=feed`. Stop manually; the precise length will vary.

1. **Record** produced 201,728 mono samples (4.20 s) and a fifth track.
2. **Sampler → Load last take → Detect transients → Fill** produced
   [16 mapped pads and a populated bar](../screenshots/studio-sampler.png).
3. **Print to Arrange** added [a sixth track](../screenshots/studio-prints.png)
   with 96,000 stereo frames at 48 kHz (one bar at 120 BPM). The take and
   printed WAV contained finite samples with absolute peak 0.59668.
4. In another session, drew [12 notes](../screenshots/studio-roll.png) and
   printed a two-bar synth WAV. Verified the revised modal shows velocity
   controls and input preferences, and long take names fit in the mixer.

The [app tests](T-48.md) cover saving and restoring a draft, printing,
undo, sampler routing and null audio. [T-44](T-44.md) and [T-46](T-46.md)
record responses to the [independent review](T-52.md), including MIDI queue
boundaries, overflow reporting, channel resets and stream-buffer teardown.

## Open verification

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
could not run (exit 127, no Windows PowerShell). An exploratory Linux-hosted
`cargo check --locked --target x86_64-pc-windows-msvc -p rizzdaw` stopped
at zstd-sys without MSVC `lib.exe`. Run the [Windows and hardware checks](../studio-acceptance.md)
before integration. WASAPI service release-thread ownership and saturated
backend diagnostic handling remain review items. No physical device, MIDI
controller, listening, sample-clock sync or latency acceptance is claimed.

No frozen core or schema contract changes. I did not access forbidden sources (§0.2).
