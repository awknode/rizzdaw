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
python3 scripts/audio-matrix.py examples/afterglow/Afterglow.rizz.json --app target/debug/rizzdaw --null-audio --minutes .01 --out /tmp/opencode/f161-matrix2
```

All above exited 0. An initial foreground matrix hit the tool's 120 s timeout
after three cells. The rerun completed all eight with observed frames/rates
matching requests. Xrun counter changes for ascending buffers: 44.1 kHz
15/5/3/3, 48 kHz 13/3/3/0. Single 44.1 kHz smoke run: 51,712 frames,
2 increments, 7.57% mean load. Endpoint changes at the same rate now also
invalidate a run; repeat on Windows with two physical outputs.

## One hour on the null driver

```sh
bash /tmp/opencode/rd-env target/debug/rizzdaw --soak examples/afterglow/Afterglow.rizz.json --null-audio --minutes 60 --rate 48000 --buffer 256 --report /tmp/opencode/f161-hour.json
```

Exit 0 after 3,600.002 s, debug implementation from `5047186` (before the
later same-rate physical endpoint change guard). Report SHA-256
`0a05bc7f5f1399d734b379893535a20d0805b8a9803c2b01aded9bf2961f78dc`.
The 361 readings of `/proc/self/status` VmRSS include the start and end:

| Elapsed min | 0 | 5 | 10 | 20 | 30 | 40 | 50 | 60 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| RSS bytes | 34,041,856 | 35,049,472 | 10,928,128 | 10,805,248 | 11,894,784 | 10,690,560 | 10,842,112 | 11,067,392 |

Peak 35,123,200 bytes; net change −22,974,464 bytes. No sustained RSS
increase evident. The drop during concurrent builds and heavy swap activity
is compatible with page eviction. RSS does not prove absence of leaks.
The report includes 601,735 stereo F32 callbacks × 256 = 154,044,160 frames
at 48,000 Hz. p50/p95/p99/max: 177 / 558 / 3,924 / 139,751.677 µs. Mean
bridge load 6.535%. **44,027 xrun increments** in 39,511 observation groups.
Verified the histogram total against frame count and the sum of event deltas
against the xrun counter. Only 3,209.25 seconds of audio advanced in an hour:
the null timer resynchronizes on missed deadlines. This run fails the xrun
budget; repeat the prescribed fixture on a quiet Windows device.

## Isolated integration checks

Linux build/gate at `c203eec`, continuation at `4b9d59d` after the
endpoint guard. The original local runner was interrupted when edited;
the continuation used the same worktree and its own existing target.
The initial build/gate predates the guard; see preview for combined tests.
Commands below show the expanded checks in the `rd-env` environment above,
`RUST_TEST_THREADS=1`, `CARGO_TARGET_DIR=$PWD/target`. Journeys used the
standalone lock from the Inspire worktree.

```sh
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
xvfb-run -a bash scripts/check-linux.sh
xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --features gui --locked -- --nocapture
cli="$CARGO_TARGET_DIR/debug/rizzdaw-cli"
for p in link mcp create pulse mix-map live-midi afterglow sound; do python3 -B scripts/check-$p.py --cli "$cli"; done
python3 -B examples/factory/generate.py "$cli" --check --render
cargo build --locked --release -p rizzdaw-cli
python3 /tmp/opencode/foundation-showcase.py "$CARGO_TARGET_DIR/release/rizzdaw-cli"
```

Builds, all eight probes and byte comparison of regenerated factory content
passed. Gate exit 1: formatting, strict Clippy, persistence faults, dependency
policy and cleanroom passed; nine shell tests compared Linux output against
the native Windows images before T-163. Journey J7 initially failed while
the running executable was relocated to make disk space. Repeating the same
journeys command with a stable target passed 16/16.

The local showcase driver (equivalent to T-163's `tools/check-renders.py`)
ran `render PROJECT OUT --pcm24 --rate 48000 --block N` then `analyze OUT`
for N=512 and 4096. All six full WAV hashes matched the Inspire references,
zero clipped samples. Both blocks: Gravity −16.06 LUFS / −1.60 dBFS, Neon
Cathedral −15.77 / −1.63, Paper Lanterns −16.98 / −1.60.
