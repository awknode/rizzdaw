# T-202 · integration checks (Linux, in progress)

Worktree `core`, debug settings `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_NET_OFFLINE=true`, pinned toolchain, separate Cargo outputs. Shell prefix for Cargo below: `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/core CARGO_BUILD_JOBS=1` (initial baseline and stamp check used 2 jobs). Logs under `/tmp/opencode/` on this host. Four unused workspace dependency warnings predate this work. Do not use this busy VM for device acceptance.

## Serial reference and counterexamples

`8732795` pristine baseline: `cargo test --locked -p rizzdaw --lib audio::soak` passed 1. Q1 baseline [reproduction](T-181-linux.md) uses `arch-Q1`, `/dev/shm/c181`. Isolated `core` candidate CLI `901438c` built with `cargo build --locked -p rizzdaw-cli`. First synthetic run passed. Independent review found two false passes in the original checker: low-level single-channel shifts and signed-zero silence. After repair `9bd41d1`, the same candidate passed 70 renders and 140 comparisons:

```sh
bash /tmp/opencode/rd-env python3 tools/render-parity.py /dev/shm/core/debug/rizzdaw-cli /dev/shm/core/control-2 --revision 901438cb3abe1846823e0e0500bf00eaaf5c29aa --profile dev-debug0 --generated-only --plugin /dev/shm/c181/debug/librizz_test_plugin.so --baseline /dev/shm/c181/quick
```

This checks the harness across separate builds, before I1 integration. Index-vs-scan audio and search measurements are [separate](T-180-linux.md). Review found no blocking order or ownership defect. Same-content swaps alone cannot prove adoption, and near-dense schedules may still visit most of the tree. Keep the default scan.

## Desktop edit identity and operation

T-202 owns `crates/rizz-ui/src/model/controller.rs`, the application edits in `apps/rizzdaw/src/session{.rs,/arrange*}` and Inspector, plus integration documentation. [ADR 03](../architecture/core-decisions.md) explains why returning to the same `Arc` after undo is not sufficient proof of freshness. `8e826f8` adds the regression before implementation. Its first build waited behind the desktop build and ran **after** the implementation landed; no observed compiler failure claimed. One duplicate invocation timed out on the target lock. `cargo test --locked -p rizz-ui --lib model::controller` passed 7; `cargo test --locked -p rizz-ui --lib proposal_generation` passed again after switching the deprecated atomic call to `try_update`. One relaxed stamp update per document mutation, none on the audio path. Disable callers to roll back; no serialized field.

`cargo test --locked -p rizzdaw --lib -- session::arrange audio::soak` passed 8 at the `0f4ddb5` source (initial invocation without `--` rejected by Cargo). The Arrange test drives a real batch across two clips, finite endpoints, silence, refusal and exact snapshot undo. Inspector review identified overflow into silence, rounding across the ceiling and filtering equal clips before checking frozen tracks. `9000260` addresses these in the desktop adapter before narrowing or no-op removal. Keep file selectors, policy and publication at the respective edges. [CR-006](../changes/CR-006.md) is application-only.

`cargo test --locked -p rizzdaw --lib -- session::arrange audio::soak app::inspector` passed 10 at `9000260` source, including simulated Inspector keystrokes for all three range counterexamples. `git diff --check 8732795..HEAD` exited 0 at `980267e`.

## Timing

Original soak tests passed 2 after `041b8b2`. Independent review required busy-slot invalidation, sticky faults after the last poll, retirement of retained callbacks and a baseline taken under the slot. Second review confirmed the four fixes and identified a fault persisting across successful reprepare. See [H1](T-184-linux.md) for the additional generation regression, isolated test count and release probe.
