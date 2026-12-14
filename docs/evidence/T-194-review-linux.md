# T-194 review fixes · Linux

**Status:** done for the two engine findings (CR-008; R-RT-01/02,
R-ENG-01/04/06). Base `b903a33`, red tests `12538b8`, fix `e4052c0`.
Artifacts: `crates/rizz-engine/{src/{engine,stream_source},tests/stream_source}.rs`.

**Reproduction and result** (generated stereo Float32 WAV, 48 kHz, 512 frames,
allocation-guarded callbacks):

- Deleting one input muted the healthy track (0 instead of 0.021484375).
  Live updates now publish verified pages before reporting the first error.
  Only the missing 238 frames of the upper clip are silent; the lower layer
  returns at frame 750, with one recovery next block. Preparation and export
  still require all pages; the failed export block leaves both channels intact.
- Stop completed its 240-frame fade inside the block. Immediate Play lost
  512 frames even after worker refill. Observing the final seek serial before
  requesting the return window gives zero misses and exact first-block replay.

**Checks run:**

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-engine --test stream_source live_read_failure live_stop_return
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-engine --test stream_source -- live_read_failure live_stop_return
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-engine --test stream_source --test rt_safety --test transport --test routing_time
git diff --check b903a33
```

1. Exit 1: Cargo rejected two filters before `--`.
2. Exit 101: corrected fixture ownership (E0507), then reran: exit 101,
   both assertions failed as above before production changes.
3. Exit 0: 40 passed (7 stream, 19 RT, 10 transport, 4 routing), 0 failed,
   2 ignored RSS diagnostics. Four existing unused workspace dependency warnings.
4. Exit 0.

**Not run:** full gates, RSS probes, app/CLI, Windows or hardware (focused
Linux tests only). **Contract changes / dependencies requested:** none.
**Risk / next:** integration must keep pumping after page errors; `failed`
is cumulative. Changed bindings require fresh verification. Review before
integration; rollback by preparing a resident plan and retiring the paged one.

**Clean-room attestation:** I did not access forbidden sources (§0.2).
