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
