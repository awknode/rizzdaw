# Comparative measurement protocol

Run matched release builds on the same host, project copy, audio device,
sample rate, buffer, monitor and DPI. Alternate order across six or more
pairs. Preserve raw samples and failures. Compare first usable frame, idle
CPU/GPU and RSS growth, p50/p95/p99 input-to-display, layout, paint and GPU
submission, telemetry updates, scroll and zoom at 10k clips, callback load
and xruns. Split cold and warm runs. Targets: 8.33 ms at 120 Hz, 16.67 ms
at 60 Hz, idle CPU below 2%, no added dropouts. Check wakeups when stopped.
Software and headless timing cannot establish hardware GPU performance.
