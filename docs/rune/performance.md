# Comparative measurement protocol

Run matched release builds on the same host, project copy, audio device,
sample rate, buffer, monitor and DPI. Alternate order across six or more
pairs. Preserve raw samples and failures. Compare first usable frame, idle
CPU/GPU and RSS growth, p50/p95/p99 input-to-display, layout, paint and GPU
submission, telemetry updates, scroll and zoom at 10k clips, callback load
and xruns. Split cold and warm runs. Targets: 8.33 ms at 120 Hz, 16.67 ms
at 60 Hz, idle CPU below 2%, no added dropouts. Check wakeups when stopped.
Software and headless timing cannot establish hardware GPU performance.

## Linux development build: mixed-rate project loading

Stock dev exceeded a 120 s capture timeout on both Paper Lanterns and Neon
Cathedral. A longer run completed. The common expense is preparing a 48 kHz
resident cache from lower-rate media. A test on `4d04ef1` used the same
engine, input files, default null audio and software Vulkan with only
`--config 'profile.dev.package.rizz-media.opt-level=2' --config 'profile.dev.package.rubato.opt-level=2'`.
One sequential process-to-exit pass (`--snap --tree --scale 1 --size 1280x720
--settle`, with output paths) took Night Market 4.34 s, Afterglow Mix 2.23 s,
Gravity 6.63 s, Paper Lanterns 17.43 s, Neon Cathedral 15.18 s. These include
PNG encoding and teardown; they are **not** first-frame or release results.

An independent harness compared stock and optimized dev PCM after decoding and
resampling six whole WAVs (8, 12, 16.2, 18, 19.2 and 22.05 kHz → 48 kHz).
`cmp` matched all 29,367,388 bytes, SHA-256
`5fd29f8ca8a3dc6dc40af8e4f0d2753e13027e9274f0e351cf7e30e64d6187fb`.
Resample-only aggregate in that single run: 71.181 s → 2.197 s. Six inputs
cover the mismatched rates, not all 92 files. The two package overrides are
now nested dev profile settings. Loading remains synchronous. See the
[Windows harness](windows-bench.md) for the next independent comparison.
