# T-202 · M2 live page demand (Linux)

**Done** for the eight-track starvation finding, [CR-008](../changes/CR-008.md),
R-RT-01/02 and R-ENG-01/04/06. Base `f997ce1`, red `10d387c`, fix `dbdd565`.
Artifacts: `crates/rizz-engine/{src,tests}/stream_source.rs` and this evidence.

## Reproduction and correction

Eight generated 48 kHz stereo Float32 WAVs (96,000–96,007 frames; distinct
content hashes) fill the 16-slot live window at sample 0. At sample 480 the
16,384-frame lookahead touches 24 pages. Span order gave five tracks three
pages each, the sixth one and the final two none. Pumping after `Busy` exposed
**960 missing source frames** at sample 480, `failed: true`, zero queue
pressure and zero recoveries. The regression now requires successful pumps.

The worker visits all spans for the next plan block, including a wrapped
loop head, before filling spare slots with
near then farther prefetch. Only speculative capacity overflow is skipped.
Actual read errors still surface. Offline demand is entirely mandatory.
No change to callback code, queues, lease retirement or page limits.

- All 88 allocation-guarded 480-frame blocks matched both resident channels
  exactly, including page crossings and seeks to 65,400 and 7,950 with a
  zero-frame boundary and refill. Zero missing frames, queue pressure,
  recoveries or sticky failure. Pool: 32 pages (2,097,152 PCM bytes), at most
  32 leases and pinned pages across windows, high-water one read, zero
  outstanding after each pump, no pool pressure or failures.
- At 7,950 the next block requires 16 pages. Live prime passed with 32 pool
  pages and returned `Busy` with 30. A 15-page offline render returned `Busy`
  before touching either output. Existing deliberate stall, recovery, failed
  read, stop/return, loop, seek and plan replacement tests passed.

## Checks run

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo test --locked -p rizz-engine --test stream_source live_eight_tracks
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo test --locked -p rizz-engine --test stream_source --test rt_safety
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo clippy --locked -p rizz-engine --all-targets -- -D warnings
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo fmt -p rizz-engine -- --check
git diff --check f997ce1
```

1. Exit 101 on the original worker as above; exit 0 after initial fix.
2. Final code: exit 0, 8 stream and 19 RT tests passed, two RSS probes ignored.
3. Exit 0. Cargo reported four pre-existing unused workspace dependencies
   during tests and Clippy.
4. Exit 0.
5. Exit 0.

## Large live blocks · follow-up review

Base `0ff9657`, red `803581a`, fix `66ad1b7`. A 32,768-frame plan playing
one generated 96,000-frame WAV lost **16,384 frames** on the first callback
with a 32-page pool. A six-page pool incorrectly accepted the same prime.
Both prime and refill had capped mandatory demand at two pages of timeline.

The worker now uses `max(max_block, 2 * PAGE_FRAMES)` for both live paths,
requiring the entire plan block. Offline still requests exactly its segment.
Page and queue limits and callback code are unchanged.

- With 32 pool pages, allocation-guarded blocks at samples 0, 32,768 and
  123 (seek and refill) matched the hard-left fixture sample for sample.
  No missing frames, pressure, recovery or failure.
- With six pages, three live slots cannot cover four pages: prime returned
  `Busy`. Retrying the same plan with eight pages succeeded. Advancing one
  frame then required five slots. Refill reported `Busy` and published four
  pages; only the last frame was silent. The sticky failure and one missing
  frame were observed, with eight leases, 524,288 PCM bytes and no pending I/O.

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo test --locked -p rizz-engine --test stream_source live_large_block
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo test --locked -p rizz-engine --test stream_source --test rt_safety
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo clippy --locked -p rizz-engine --all-targets -- -D warnings
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo fmt -p rizz-engine -- --check
git diff --check 0ff9657
```

First command: exit 101, both regressions failed before the fix. Remaining
commands: exit 0, 10 stream and 19 RT tests passed, two RSS probes ignored.
The same four pre-existing unused workspace dependency warnings appeared.

**Not run:** Windows workspace gate (`powershell` unavailable), app/CLI,
RSS probes and hardware checks. **Risk / next:** manually pumped Linux tests
do not measure worker scheduling under device load. Slow refills, callbacks
larger than the prepared window and excessive demand can still starve. Repeat integrated
device checks before rollout. **Contract changes / dependencies:** none.

**Clean-room attestation:** I did not access forbidden sources (§0.2).
