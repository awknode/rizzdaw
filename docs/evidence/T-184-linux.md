# T-184 · H1 callback measurement — Linux

Base `87327959d0398a707e6cd34f948da75589afded9`, red `743e7d6`,
initial candidate `041b8b25450d086c52eff7cbce83cc8df06f3094`, review fixes
`fc72817`. The 128 → 480 → 256 fake-device run has three callbacks, 864 frames,
min/max 128/480, last 256, **no fixed size**. The old `actual.buffer` alone
could not distinguish this from a fixed 256 stream. The new `actual.fixed_buffer`
is null for mixed, empty, interrupted, zero-size or overflowing measurements.
Check `actual.null` independently: a fixed null timer is not hardware.

## Second review · 5481725

Renderer panics publish the faulting generation before releasing the slot.
The injected panic invalidated both the original and same-generation probes;
after `try_reprepare` a fresh probe measured fixed 256 without reopening.
Fatal device reports remain sticky for the stream. State-machine SHA-256:
`1e1347a11d52e8c8ea7f0364d2e92ad224064e9351492fd9efe3a92068e5e97f`.

Reran the suite and release diagnostic commands below: exit 0, **60 passed,
0 failed, 1 ignored** in the suite; diagnostic 1 passed. `git diff --check`
and `bash /tmp/opencode/rd-env rustfmt --edition 2024 --check crates/rizz-audio-io/src/lib.rs crates/rizz-audio-io/tests/state_machine.rs` exited 0.
Same setup, raw off/on/Δ ns per callback, median paired Δ **247.95 ns**
(~0.00465% of one period; shared-host noise still limits comparisons):

```text
434.29  682.25 247.95
162.86  577.06 414.20
185.67  356.84 171.17
263.69  353.68  89.99
145.50  744.37 598.87
434.47  657.76 223.29
467.28 1209.92 742.64
```

## Review fixes · fc72817

- `callback_frames.skipped` counts busy-slot silence separately on device and
  null drivers. A forced 480-frame collision during installation followed by a
  measured 256 yields `[256,1]`, one skip and **no fixed size**. Only rendered
  callbacks contribute frames/service. Engine baseline reads now run inside
  installation's exclusive slot. Skip counts start at the bind-time atomic load;
  asynchronous backend xruns use their own baseline load through shutdown.
- A fatal device report after the last poll is sticky on the generation retained
  by the probe. The regression checks interrupted status after drop; the soak
  final guard rejects the report. Clones replayed after open failure, rejected
  negotiation, play failure and controller drop returned silence, with no xrun,
  timing or fatal contamination. Callbacks activate at play and retire before
  stream teardown. These tests use forced ordering, not hardware scheduling.
- Same Cargo prefix as below: `cargo test --locked -p rizz-audio-io --lib`
  before edits: 21 passed, exit 0. `cargo test --locked -p rizz-audio-io`
  after edits: **59 passed, 0 failed, 1 ignored** (31 state machine), exit 0.
  `bash /tmp/opencode/rd-env rustfmt --edition 2024 --check crates/rizz-audio-io/src/lib.rs crates/rizz-audio-io/tests/state_machine.rs apps/rizzdaw/src/audio/soak.rs`
  and `git diff --check` exited 0. New state-machine fixture SHA-256:
  `937d55de8e6eedb945d1c3ba848574ae65a2f745b64e527fd1d5b3575ca37a06`.
  Desktop verification remains with the integrator. The release overhead
  numbers below are for the initial candidate only; see the second review above for the rerun.

## What is measured

Microsoft's [IAudioRenderClient::GetBuffer](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiorenderclient-getbuffer)
describes writable space as capacity less queued padding. The pinned CPAL
0.18.2 [WASAPI implementation](../../vendor/cpal/src/host/wasapi/stream.rs)
computes available frames this way and hands that packet to the output
callback. Count the actual interleaved frames once, before subdividing into
engine calls. Neither the requested size nor this service interval measures
physical round-trip latency.

- Opt-in via `--soak` / `AudioIo::try_measure`. Ordinary playback doesn't
  install a probe. The control thread allocates 8,193 additional exact frame
  bins (65,544 bytes of counters) and binds a fresh probe to one generation.
  A new driver or fault reprepare interrupts it, even when rate and device
  are unchanged. Generation numbers are local to the controller, not device
  identifiers. Use a fresh probe after reconnect. Invalid device and unplug
  tests exercise null fallback; hardware soak refuses it. The fake tests also
  cover reconnect, stale callbacks and 48 → 44.1 kHz replacement.
- RT: preallocated atomic increments/extrema, existing Instant pair, checked
  bin lookup and integer comparison `ns * rate > frames * 1e9` in u128.
  No heap operations, locks, logging, I/O, histogram scans or formatting in
  collection. The allocation guard covers alloc/realloc/free for direct
  callbacks with and without measurement, including overflow. Probe binding,
  retirement and summary construction run off RT. No driver scheduling or
  probe counter updates are included in bridge service time. Only callbacks
  reaching the bridge are timed; busy-slot silence isn't a measured render.
- `callback_frames.bins` gives nonempty `[frames,count]` pairs. Above 8192,
  `overflow` counts callbacks; extrema, service and frame totals still include
  them. `service_ns / (frames / rate * 1e9)` gives the load fraction. The
  synthetic 3/5/1 ms vector at 48 kHz gives 9 ms / 18 ms = 50% and one
  whole-callback miss. A 256-frame callback misses at 5,333,334 ns but not
  5,333,333 ns. An exact 10 ms for 480 frames is on time.
- `counter_deltas` distinguishes backend xruns (timer lateness on null),
  engine xruns (possibly per sub-block), bridge deadline misses, missed plans
  and master clips. The legacy `xrun_count` and `xruns_ms_delta` still track
  combined backend + engine increments. These observations can overlap; do
  not sum them as distinct dropouts. Status snapshots bracket installation
  and shutdown; polling can coalesce events and does not correlate them to
  individual callbacks. No new R-PERF-04 verdict is inferred from exit 0.

## Reproduction and checks

Shared Linux x86_64 VM, kernel 6.12.113+deb13-cloud-amd64, AMD EPYC 7742,
rustc 1.100.1. Each Cargo line below used prefix
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/c184 CARGO_BUILD_JOBS=1`.

```sh
cargo test --locked -p rizz-audio-io
cargo test --locked -p rizz-audio-io --test state_machine measured_sizes
cargo test --release --locked -p rizz-audio-io --test probe_overhead -- --ignored --nocapture
bash /tmp/opencode/rd-env rustfmt --edition 2024 --check crates/rizz-audio-io/src/lib.rs crates/rizz-audio-io/tests/{alloc_guard,probe_overhead,state_machine}.rs apps/rizzdaw/src/audio/soak.rs
git diff --check
git diff --check 8732795..HEAD
```

- Suite baseline exit 0: 51 passed, 0 failed/ignored. Red focused command
  exit 101: E0599 missing `summary`. Candidate suite exit 0: 56 passed
  (21 unit, 5 allocator, 1 hygiene, 1 ALSA virtual, 28 state machine), 0 failed,
  1 ignored diagnostic; the ALSA child is counted once. Four pre-existing
  unused workspace dependency warnings. Formatting and diff checks exit 0.
- An initial asynchronous release build saw an in-progress signature change
  (E0061, exit 101); discarded. Reran against base crate sources with just the
  diagnostic added, then against candidate: exit 0 each, one passed each,
  zero ignored. Deterministic synthetic fixture; no external media. Final
  SHA-256 `tests/probe_overhead.rs` under `crates/rizz-audio-io`:
  `9dc2869cd541e61fed14b58c8233ad597fdb9f251e364d8eaefb498cefe196b1`;
  `tests/state_machine.rs`:
  `97ddd7bd0732df8051aa768072fd4876fca5a67d24acf249d4c36614c2992e99`.

Raw diagnostic stdout values below, **ns per callback**, release, stereo
F32 at 48 kHz / 256, constant samples, fake backend, direct real callback,
10,000 warm-ups then 100,000 timed iterations per cell, alternating order
(off first for odd pairs). Setup excluded. Base on = previous timing probe;
candidate on = full H1 probe. No generated target or separate log retained.

| Pair | Base off | Base on | Δ | Candidate off | Candidate on | Δ |
|---|---:|---:|---:|---:|---:|---:|
| 1 |1049.80|1845.78|795.98|302.46|838.62|536.16|
| 2 |671.77|2216.63|1544.86|1123.05|1240.84|117.79|
| 3 |788.03|919.77|131.74|1160.83|1879.54|718.71|
| 4 |651.49|976.42|324.93|167.16|775.29|608.12|
| 5 |771.35|1052.95|281.60|522.79|1330.77|807.98|
| 6 |518.62|845.55|326.93|1283.09|1792.29|509.20|
| 7 |928.96|851.26|-77.70|1297.45|1263.53|-33.92|

Median paired overhead: old probe 324.93 ns; H1 536.16 ns (~0.010% of a
5.33 ms period). Negative pairs and large spread indicate scheduler noise;
power mode uncontrolled. These measurements cannot resolve the incremental
cost reliably or predict device stability.

Desktop build, `audio::soak` tests and actual JSON run assigned to the
integrator. No workspace gates, Clippy, persistence tests, Windows/MSVC,
WASAPI hardware, physical unplug, latency, ten-minute 48 kHz / 256 fixture
or hour soak verified here. H2 should use a quiet capable endpoint and check
the entire histogram. Disable collection by omitting `--soak`; to roll back
the patch revert the implementation and its red test together.
