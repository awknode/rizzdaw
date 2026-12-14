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

The worker visits all spans for the next plan block (within the existing
lookahead), including a wrapped loop head, before filling spare slots with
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

**Not run:** Windows workspace gate (`powershell` unavailable), app/CLI,
RSS probes and hardware checks. **Risk / next:** manually pumped Linux tests
do not measure worker scheduling under device load. Slow refills, oversized
callbacks and excessive immediate demand can still starve. Repeat integrated
device checks before rollout. **Contract changes / dependencies:** none.

**Clean-room attestation:** I did not access forbidden sources (§0.2).
