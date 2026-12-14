# T-202 · Night Market optional-input journey (Linux/glibc)

**Passed the Linux review/export/missing-state checks.** Base `6d2c37c0403ee4488616c1d2cab6d46c9abd32e0`,
[test](../../apps/rizzdaw-cli/tests/plugin_journey.rs) `185549ba5076e6ab7f578dfa7c340f49c4a4764c`.
Independent static review at `b2976b3` found no blockers in the tested scope.
This covers part of [integrated journey step 3](../parallel-core/verification.md#integrated-musical-journey).

## Checks run by the builder

- `env PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check apps/rizzdaw-cli/tests/plugin_journey.rs` → 0.
- `git diff --check` and `git diff --cached --check` → 0 (test staged for the latter).

The coordinator reserved all builds and runtime checks due to resource limits.
No Cargo, workspace gates, Windows verification or audio runs here. One new
ignored test on GNU/Linux; no measured pass/fail/ignore counts or raw outputs.

## Coordinator results

From `arch-delivery`, with `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1`:

```bash
# At 185549b. The coordinator copied the built .so to $p/key.clap.
p=/tmp/opencode/journey-185549b
RIZZ_CLAP_LAYOUT=key cargo build --locked -p rizz-test-plugin
RIZZ_CLAP_MATRIX=$p TMPDIR=$p RIZZ_MAIN_ONLY=1 cargo test --locked -p rizzdaw-cli --test plugin_journey -- --ignored --nocapture
# At b2976b3, same fixture:
RIZZ_CLAP_MATRIX=$p TMPDIR=$p RIZZ_MAIN_ONLY=1 RIZZ_JOURNEYS_KEEP=1 cargo test --locked -p rizzdaw-cli --test plugin_journey -- --ignored --nocapture
cargo clippy --locked -p rizzdaw-cli --test plugin_journey --no-deps -- -D warnings
```

All exited 0. One test executed and passed in each run. The retained second
run is under `$p/night-market-6de66355-f738-4cf0-9b4d-2808c68766ec`.
The two project revisions differ because the test creates new IDs.

* Key BLAKE3 `a4602f53e7ef280910583c0d9152066b2b3cbb50e9dd3036750caf421825435c`.
* Second project BLAKE3 `9b15c67c0cc18924f2c591f08357956e428224c807e91bea55da54fa03e50579`.
* Dry WAV SHA-256 `da69c7f8de2983bca99ee393caae8bcb3b1d857596be58df47a270ab1f816318`.
* Wet WAV SHA-256 `1cd01054aa64fdb7c1f3060f79e8416b547614dcf319d89c666721212bfb77eb`.

## Reproduction

Run from the combined checkout on Linux with glibc loader diagnostics enabled.
Use only a local build of this tree's `rizz-test-plugin`. If `key.clap` already
exists in the trusted T-179 matrix, set `RIZZ_CLAP_MATRIX` to that absolute
directory and skip the fixture build and copy. Keep `RIZZ_CLAP_LAYOUT` scoped
to the fixture build.

```bash
set -e
export CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_JOBS=1
export RIZZ_CLAP_MATRIX="$(mktemp -d)"
RIZZ_CLAP_LAYOUT=key cargo build --locked -p rizz-test-plugin --lib
cp "$CARGO_TARGET_DIR/debug/librizz_test_plugin.so" "$RIZZ_CLAP_MATRIX/key.clap"
RIZZ_MAIN_ONLY=1 RIZZ_JOURNEYS_KEEP=1 cargo test --locked -p rizzdaw-cli --test plugin_journey -- --ignored --nocapture
```

Expect **one** executed test; zero tests is not evidence. Record the tested SHA,
exit status, assertion output and printed BLAKE3 fixture/project hashes. The
printed `night-market-<id>` directory under the system temp folder holds the
session, disposable profile, per-command `loader.<pid>` traces and WAVs. Failed
assertions retain artifacts; omit `RIZZ_JOURNEYS_KEEP` to clean up on success.
The test deletes only its private copy of `key.clap` for the missing case.
No production switch changes; omit the opt-in invocation to skip this test.

Source Git tree IDs at base: `examples/night-market` (project and 38 WAVs)
`23df8a22fe67ae509b486201aca75d66fce44eea`; `test-support/rizz-test-plugin`
`9958d66fda8e73403c75c627343695b255231a03`.

## Verified assertions

1. Probe only the copied `org.rizzdaw.layout.key` with the CLI child scanner.
   Require the main-only marker, capture the real half-gain state and save a
   master insert on a disposable copy of Night Market.
2. With a current, discoverable cache, `review` of ticks `[0,3840)` must return
   exit 2, `external_plugin` and empty stdout. The saved revision must match.
   Check glibc `LD_DEBUG=files` output separately from JSON stderr: require a
   loader trace and no `.clap` reference. The authorized render must trace the
   copied module path, including the worker process. This observes native module
   loading by this CLI, not whether an arbitrary cache file was read.
3. Explicit trusted cache, resident export, 48 kHz, 512-frame blocks, first bar.
   Compare 96,000 stereo Float32 frames with the plugin-free copy. Both must
   be finite; both dry channels must be audible. Expect seven frames of initial
   silence then half the dry signal delayed by seven frames, absolute sample
   error ≤1e-6 (R-PLUG-02; master latency is uncompensated). No offset search.
4. Remove the copied module, keeping the cache. Require the same review refusal,
   export exit 4 naming the unavailable plugin, no published WAV and unchanged
   project bytes. Separately restore the missing placeholder via the host,
   capture its opaque bytes, atomically re-save and reopen. Require identical
   device and instance IDs, plugin metadata and state (R-PLUG-04).

## Coverage still separate

- [Engine master transport test](../../crates/rizz-engine/tests/live_instrument.rs)
  `master_effect_observes_offline_seek_loop_and_tempo_recompile` uses the
  ordinary CLAP timing probe. [Effect lanes](../../crates/rizz-engine/tests/effect_lanes.rs)
  checks automation timing with synthetic processors.
- [CLAP layout matrix](../../crates/rizz-plugin-clap/tests/clap_layout.rs)
  `layouts` checks a timed gain event on Key and automated instrument prints
  on Aux/Multi. It requires the full matrix; this one-file setup is insufficient.
- The [desktop continuation](T-202-loop-journey-linux.md) checks automation,
  two controlled loop wraps and the complete freeze print on Glass canopy.
  Placeholder pass-through audio, GUI indication, physical playback,
  listening and non-glibc loader evidence remain unverified here.
