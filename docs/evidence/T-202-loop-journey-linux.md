# T-202 · Night Market automation, loop and freeze/thaw (Linux)

**Passed on Linux; independent review found no timing or isolation issues.** Base
`29eee5466805f99963e9b92a2ae4696dca2753d6`, [desktop test](../../apps/rizzdaw/src/session/lanes/tests/loop_journey.rs)
`579db9fb5775624e8bf43d55bdcc0a8f0c794fc3`. This extends [journey step 3](../parallel-core/verification.md#integrated-musical-journey)
alongside the [CLI review/export/missing-state test](T-202-plugin-journey-linux.md).

## Coordinator verification

At `4377298` in `arch-recheck`, the following command ran with prefix
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 RIZZ_CLAP_MATRIX=/tmp/opencode/journey-185549b RIZZ_FLOW_BIN=$PWD/target/debug`.
Exit 0: one passed in 13.74 s, 343 filtered out. Both controlled loop
checks, the entire printed stereo WAV comparison and thaw checks below
passed. Log: `/tmp/opencode/core-journey-4377298.log`.

* CLI SHA-256 `1a277bc972204e8f2ec6ab2d951bbe1ca4d3c4737cc225db947726b824cc868a`.
* Key SHA-256 `7e17353a1e026b8de8845e84209a042cb58fdd715837d8415c79a1f96c066383`.

Use the combined checkout's CLI and the original `RIZZ_CLAP_LAYOUT=key`
build of `rizz-test-plugin` from the CLI journey. Set `RIZZ_CLAP_MATRIX`
to the absolute directory containing that `key.clap` and `RIZZ_FLOW_BIN`
to the absolute directory containing `rizzdaw-cli`.

```bash
RIZZ_MAIN_ONLY=1 RIZZ_PAGED_PLAYBACK=0 RIZZ_PAGED_EXPORT=0 \
  cargo test --locked -p rizzdaw --lib -- --ignored --exact \
  session::lanes::tests::loop_journey::night_market_key_loops_freezes_and_thaws --nocapture
```

Require **one** executed test. Keep the command output, assertion diagnostics,
binary hashes and tested SHA with the coordinator's results. The staging
directory under the system temp folder is automatically removed, including
the private profile, plugin copy, print WAV and saved project. Base Git tree
IDs: `examples/night-market` `23df8a22fe67ae509b486201aca75d66fce44eea`,
`test-support/rizz-test-plugin` `9958d66fda8e73403c75c627343695b255231a03`.

## Assertions and scope

- Copy the session and 38 WAVs. Seed the private cache from a single child
  probe of `key.clap`, bypassing system discovery. Open the desktop session
  with null audio, select Glass canopy by stable ID and insert the main-only
  `org.rizzdaw.layout.key` effect. Commit a step on gain parameter 1 from
  0.5 to 0.25 at tick 961 (input frame 24,025 at 120 BPM and 48 kHz).
- Restore a captured copy on a separate host and controlled `OfflineRenderer`.
  Isolate the track, remove its sends, ducking and filter, and use center pan
  at 0 dB. A single 256-frame call starting at frame 23,975 crosses the
  `[959,963)` tick loop twice. Require position 24,031 and check both channels
  against the dry Glass tide samples with −2 dB clip gain and equal-power pan.
  The seven-frame delay must carry audio across both wraps. Repeat after thaw.
- Run desktop freeze through its CLI worker. Require one undo edit, one printed
  clip, unchanged routing and a real WAV in `Prints`. Compare all 2,688,000
  reimported stereo frames against the seven original four-bar clips with their
  gains and the lane step. Expect initial silence for seven frames and a step
  at output frame 24,032. Both comparisons use absolute error ≤1e-6.
- Save, reopen and thaw. Check original clips, device and instance IDs, nonempty
  plugin state, restored automation target and exact lane points. The isolated
  loop checks engine timing; hardware playback and listening remain separate.

## Builder checks

- `env PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check apps/rizzdaw/src/session/lanes/tests.rs apps/rizzdaw/src/session/lanes/tests/loop_journey.rs` → 0.
- `git diff --check` and `git diff --cached --check` → 0.
- No compilation, Cargo tests, Clippy or platform gates run here per resource
  allocation. No runtime result or ignored count measured by the builder.
