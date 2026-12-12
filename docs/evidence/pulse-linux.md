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
