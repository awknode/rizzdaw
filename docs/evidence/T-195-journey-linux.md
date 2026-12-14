# T-195 · Night Market desktop journey · Linux

Base `9ab2d76`, test `f2256e5`. Passed on the integrated desktop at `f168fff`.
This exercises the null driver and inspects rendered buffers; listening and
device checks remain with Windows.

## Coordinator results

With `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/core CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1` before each Cargo command:

```sh
cargo test --locked -p rizzdaw --lib -- night_market_paired_gain_journey session::library:: --nocapture
cargo test --locked -p rizz-plugin --test cache_policy
cargo clippy --locked -p rizzdaw --lib --tests --no-deps -- -D warnings
```

All exited 0 (`/tmp/opencode/core-journey-p4.log`): 8 desktop passes,
1 ignored, 5 cache passes, strict desktop Clippy clean. For Glass tide the
untrimmed master measured −27.53121 LUFS before and −27.91990 LUFS after.
Monitor trims were −0.38869 and +0.00000 dB; residual RMS was −53.55126 dBFS.
`git diff --exit-code 9ab2d76 -- examples/night-market` exited 0.

## Reproduce

In a checkout containing `examples/night-market/` run:

```sh
cargo test --locked -p rizzdaw --lib night_market_paired_gain_journey -- --nocapture
```

The test creates a disposable directory with a private profile, project JSON
and 38 copied WAVs. It checks media resolution under that directory, uses a
real loopback pairing with transport disabled and drives local egui controls
on the null driver. The client negotiates `clip_gain.v1`, selects the first
Glass tide by stable ID `5a72f376-08cd-5688-806c-ce502f8e551f`, and proposes
−3 dB absolute from −2 dB. An unsaved master edit from +3.5 to −2.5 dB
distinguishes the desktop baseline from the file.

Assertions cover rejection without edits, stale receipt after a −4 dB local
edit and undo, fresh proposal, Before/After selection, matching toggle,
acceptance, identical replay, one undo, redo, sibling save and reopen.
The test compares raw A/B against separate engine renders of the baseline,
accepted and reopened documents (master, 48 kHz stereo, 512-frame block,
ticks `[0,3840)`, 96,000 frames, absolute sample error ≤1e−6). It checks
nonzero residual, displayed trims and actual scaled samples, and a matched
integrated-level difference below 0.01 LU. `--nocapture` prints raw LUFS,
monitor dB trims and residual RMS dBFS. No audio artifact is retained.

## Static evidence

- `git sparse-checkout add '/examples/night-market/'` → 0. Read-only fixture
  inspection found 38 bare-name WAV references, all present.
- `sha256sum 'examples/night-market/Night Market.rizz.json' examples/night-market/glass-tide.wav` → 0:
  `37ca8816bb0d8f980e212ce43ce771388ad50b0a4d2639e900714841d165b996`
  and `9bbc4fdc37f30e656379d7c18783929a85a7e030969b2a7ba92dbe76d9cd5080`.
- `git diff --exit-code 9ab2d76 -- examples/night-market` → 0.
- `PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check apps/rizzdaw/src/link/proposals/preview.rs` → 0.
- `git diff --cached --check 9ab2d76` → 0 for the test and registration.
