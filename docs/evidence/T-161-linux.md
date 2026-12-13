# T-161 · startup automation and device measurement

Linux only. The existing welcome screen is part of the empty arrangement;
skip it for a project argument or `--no-start-dialog`. `--recovery=ask` is
still the interactive default. Use `defer` for unattended launches: it keeps
the offers on disk. `restore` takes the newest offer instead of the supplied
project if available; `discard` deletes only the newest and defers the rest.
Use a disposable profile for destructive tests. The headless `--soak` path
never opens the GUI profile or executes third-party plugins.

## Measurement semantics

Measure from the first live playing state with an installed timing probe.
The actual bridge interval includes rendering, scratch clear and device format
conversion, excluding driver scheduling, the callback wrapper and the timing
counter updates. The callback adds to preallocated atomic counters; no JSON,
memory query, allocation, I/O or logging there. Histogram bins are integer
microseconds (last bin ≥100 ms), nearest-rank percentiles, separate maximum.
Mean load is total measured time divided by the duration of the delivered
frames. `actual.buffer` is the final observed frame count, not a claim of
constant callback size. `xruns_ms_delta` records elapsed ms and change in the
combined engine + backend counters at control polls (~20 ms, coalescing
possible). A missed deadline and device xrun can count separately. Device
loss, format replacement, fault, stalled callback or unapproved plugin fails
the run. Reports are created exclusively. Device behavior needs WASAPI.

## Linux commands

From this worktree, prefix each command with `bash /tmp/opencode/rd-env`,
using `CARGO_TARGET_DIR=$PWD/target` for builds. Debug, concurrent with other
builds and tests on a four-CPU VM; these are **not** R-PERF-04 results.

```sh
cargo test --locked -p rizz-audio-io
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
cargo test --locked -p rizzdaw --test recovery_safety
cargo test --locked -p rizzdaw --lib audio::soak
target/debug/rizzdaw --soak examples/afterglow/Afterglow.rizz.json --null-audio --minutes .02 --rate 44100 --buffer 512 --report /tmp/opencode/f161-short.json
python3 tools/audio-matrix.py examples/afterglow/Afterglow.rizz.json --app target/debug/rizzdaw --null-audio --minutes .01 --out /tmp/opencode/f161-matrix2
```

All above exited 0. An initial foreground matrix hit the tool's 120 s timeout
after three cells. The rerun completed all eight with observed frames/rates
matching requests. Xrun counter changes for ascending buffers: 44.1 kHz
15/5/3/3, 48 kHz 13/3/3/0. Single 44.1 kHz smoke run: 51,712 frames,
2 increments, 7.57% mean load. Endpoint changes at the same rate now also
invalidate a run; repeat on Windows with two physical outputs.
