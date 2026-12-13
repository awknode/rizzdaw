# T-165–170 · VST3 integration, Linux x86_64

Base `3f91b69` (Windows v0.7.0). T-165 `73d60fe` module/controller,
T-166 `38f2efc` discovery, T-167 `288055a` fixture, T-168 `979b7cc` processor,
T-169 `341431e` Win32 view/gestures. T-170 integrates these pieces, including
the shared processor, state and engine tests at `2d1d073`, desktop at
`6a253a1` and CLI at `a2338f3`. The task branches are components of this
preview; use the consolidated tree for integration tests.

The root resolution was staged **locally for testing** via
`git apply docs/changes/T-170-cargo.patch`. It is proposed for integrator
adoption alongside `CR-draft-T-170.md`. This step is required for `--locked`
and the tested 0.7.1 version. No changes to frozen `rizz-core` contracts.

## Basis

* [Steinberg module layout](https://steinbergmedia.github.io/vst3_dev_portal/pages/Technical+Documentation/Locations+Format/Plugin+Format.html)
  and [locations](https://steinbergmedia.github.io/vst3_dev_portal/pages/Technical+Documentation/Locations+Format/Plugin+Locations.html):
  resolve one native binary per bundle, retain its path/size/mtime, validate
  class identity in the isolated probe report. This is not a content hash.
* [Steinberg interfaces](https://github.com/steinbergmedia/vst3_pluginterfaces/tree/master/vst):
  `ivstcomponent.h`, `ivstaudioprocessor.h`, `ivsteditcontroller.h`,
  `ivstparameterchanges.h`, `ivstevents.h` plus `gui/iplugview.h` for
  lifecycle, bus negotiation, normalized queues and editor hosting.
* [Rust bindings](https://docs.rs/vst3/0.3.0/vst3/): COM pointers remain
  owned on the control side; the checkout borrows the active processor.
  The host preallocates audio, event and parameter storage. The allocation
  guard covers host allocations on this thread, not foreign allocators.

## Focused checks

From `rizzdaw-wt/vst`, `rd-env` is the local dependency setup (offline,
debug symbols and incremental compilation off, two jobs). Commands:

```sh
export CARGO_TARGET_DIR=/dev/shm/rizz-vst
bash /tmp/opencode/rd-env cargo test --locked -p rizz-plugin
bash /tmp/opencode/rd-env cargo test --locked -p rizz-plugin-clap --test vst3 -- --test-threads=1
bash /tmp/opencode/rd-env cargo test --locked -p rizz-engine --test live_instrument
bash /tmp/opencode/rd-env cargo test --locked -p rizzdaw-cli --test cli vst3_scan_container_recall_and_worker_render
bash /tmp/opencode/rd-env cargo test --locked -p rizzdaw --test instrument_print
bash /tmp/opencode/rd-env cargo deny --offline check licenses bans advisories
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/vst-msvc cargo clippy --locked -p rizz-plugin-clap -p rizz-plugin --all-targets --target x86_64-pc-windows-msvc -- -D warnings
```

All passed: 22 scanner/cache tests, three native VST3 integration tests,
four engine tests, the CLI test and two desktop print-worker tests. The
desktop child rejected the effect class as an instrument, wrote a patch and
produced exactly 25 silent and 75 automated stereo frames for the synth.
The synth → gain chain produced the
specified 0.25 left-only signal at frames 300..800 at blocks 64/127/512;
the CLI rescanned a bundle, reopened a `.rizz` with non-default state and
matched 0.25 × the dry mix over both channels for 96,000 frames at each of
64/512/4096. Tests also exercised explicit session trust, bad state retention,
stale module refusal, queued edits and host allocation guards. Dependency
policy passed. Windows-target Clippy is a cross-check, not native execution.

Independent Linux sanity check: built the published `vst3` 0.3.0 `gain`
example with `cargo build --offline --manifest-path <vst3-0.3.0>/Cargo.toml
--example gain` into `/tmp/opencode/vst-reference`, then
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/vst-reference-check cargo run --offline --manifest-path /tmp/opencode/vst-reference/Cargo.toml`.
The temporary harness placed the example in a native bundle, scanned and
instantiated class `6e33225254224a00aa69301af318797d` with a separate
controller, set parameter 0 to 0.25 and asserted exact ±0.25 stereo output
for 128 frames of ±1 at 48 kHz. Passed. No example code or binary shipped.
After `150b432` moved latency measurement after activation and removed a
redundant processor state reload during split controller initialization,
the independent gain check, all three VST3 integration tests and
Windows-target strict Clippy passed again. On that source,
`cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`,
`git diff --check 3f91b69` and `python3 tools/check-assets.py --base origin/main` passed.

## Workspace checks

`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/rizz-vst RUST_TEST_THREADS=1 xvfb-run -a bash scripts/check-linux.sh`
first caught an intermediate `&&ComPtr<IEditController>` type error during
the split-controller change. `150b432` uses the borrowed controller interface.
The first run passed formatting, Clippy, persistence fault injection,
dependency policy and cleanroom; its workspace test compilation failed.

The complete rerun at `150b4328dbdaa9d83677ba431e9edf560b96cc8e` with the
proposed Cargo patch **passed** (exit 0). Formatting, strict workspace
Clippy, workspace tests, persistence fault injection, cargo-deny and
cleanroom each returned 0. The workspace reported **1,107 passed, 0 failed,
16 ignored** (excluding filtered child reruns). The separate persistence
run with fault injection enabled reported **76 passed, 0 failed**. These
counts describe Linux only; the ignored tests are not counted as passes.

## Limits

See `docs/vst3.md` and `docs/handoff/vst3-windows.md`. Native Windows GUI,
physical audio, listening, commercial-plugin compatibility and sustained
load remain unverified. Processing is in-process; a defective plugin can
crash or stall the application. The control-side fallback intentionally
retains a graph if its UI owner is destroyed before processor retirement.
No foreign plugin binaries, proprietary DAW assets or extracted material
were added.
