# Live preview · Linux integration · 2026-12-12

Combined product candidate `a0e5a53` based on Studio `4482953`, with T-53
through T-63. The [design notes](../live-design.md) link the protocol,
timing and signal processing references. The [guide](../studio.md) shows
the integrated controls. These checks do not establish Windows acceptance.

## Reproduce

Use the [Linux environment](../linux-development.md), the pinned compiler,
`CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2
CARGO_NET_OFFLINE=true` and `WGPU_BACKEND=vulkan` for the Mesa runs.

| Check | Result |
|---|---|
| `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` | Passed. |
| `xvfb-run -a bash scripts/check-linux.sh` | Exit 1. Workspace: 652 passed, 7 GPU comparisons failed. Formatting, strict Clippy, all 75 persistence fault-injection checks, offline dependency policy and clean-room checks passed. |
| `python3 scripts/check-live-midi.py` | The Studio baseline failed the live case as intended. The Live CLI synthesized A4 at 120 BPM / 48 kHz and A3 at 93 BPM / 44.1 kHz. Matched note boundaries and byte-identical PCM24 at 64/512/4096 frames. Invalid and future data played the proxy. |
| `python3 scripts/check-afterglow.py` | Original song unchanged. All block sizes: 384,000 frames, PCM24 SHA-256 `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`. |
| `cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture` | All 14 passed in 33.98 s. Seed the standalone lock from the root, then run `cargo metadata --offline --manifest-path tests/journeys/Cargo.toml --format-version 1` before the first locked run. |

The seven failures are the same `rizz-ui --test shell` cases listed in
[Studio Linux evidence](studio-linux.md): both demo sizes, both gallery
sizes, devices dock, empty main window, and palette/shortcuts. No reference
images or thresholds changed. Recheck on the native Windows GPU.

## Native observations

Xvfb at 1440×900, temporary profiles, real application windows and pointer
events. The capture and browser tests used CPAL through the ALSA Pulse
plugin and two local PulseAudio null sinks. These are virtual devices.

- Loaded **MIDI · Glass keys** in `Afterglow-Live.rizz.json`, added a 20th
  note and updated the clip. It created a fresh 384,000-frame stereo proxy.
  The [review](T-60.md) found four edge cases. Follow-ups address loop phase
  and polyphony during tempo changes ([T-61](T-61.md)), unused revisions
  blocking export ([T-62](T-62.md)), and replacing drafts ([T-63](T-63.md)).
- **Print CLAP…**: built the opt-in fixture with `cargo build --locked -p
  rizz-test-plugin --features instrument`, placed the resulting shared
  library under a disposable `.clap/Pulse.clap`, then ran `rizzdaw-cli
  scan-plugins`. One file scanned, one descriptor. Loaded Afterglow's
  19-note synth clip, chose Test Pulse and confirmed a new fifth track.
  Repeated after the review fixes; both WAVs were finite, 384,000 stereo
  frames, SHA-256 `2a46ab2486bec3086169cfbc510b0e9b78f198128d800a8c3eea0792a66a5c41`.
  `cargo test --locked -p rizzdaw -p rizz-test-plugin --features
  rizz-test-plugin/instrument --test instrument_print` also passed. Rebuild
  the ordinary test plugin without feature flags before running journeys.
- **Count-in**: a one-bar visual countdown with a virtual feed produced a
  mono take. A separate run with continuing click and an idle feed reported
  an ALSA `snd_pcm_avail_delay` I/O error and did not publish a take. This
  needs device verification. See [T-55](T-55.md) for timing and isolation tests.
- **Sampler**: the generated demo showed 120 BPM. Fit region at half a beat
  printed exactly 12,000 stereo frames at 48 kHz. [T-57](T-57.md) covers
  additional tempos, pitch preservation and stereo links.
- **Files**: searched `break afterglow` across four files in a nested folder,
  auditioned the one matching result, imported it with **+** and undid the
  new track. The track count changed from four to five and back to four.

## Remaining checks

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
returned 127 on Linux. Run it on Windows before merging. Recheck the
[hardware scenarios](../studio-acceptance.md), native third-party instrument
compatibility and [WASAPI ownership](T-52.md). No listening or reference
performance result is claimed. No core contract changes. I did not access
forbidden sources (§0.2).
