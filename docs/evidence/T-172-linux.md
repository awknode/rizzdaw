# T-172 · Linux worktree evidence

Scope: Flow effect lanes, R-P2-03 (constant-tempo parameter ramps), R-RT-01/02, R-ENG-05. See [usage and limitations](../flow-automation.md).

Commands in `next-lanes` on `task/T-172-lanes`:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/n172 CARGO_BUILD_JOBS=1 cargo test -p rizz-engine --test effect_lanes --test routing_time --test rt_safety
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/n172 CARGO_BUILD_JOBS=1 cargo clippy -p rizz-engine --lib --test effect_lanes --no-deps -- -D warnings
```

Final results: 4 + 4 + 19 passed, zero failures; Clippy exited 0. Cargo reported existing unused workspace dependency warnings. Earlier targeted test attempts hit a build-directory timeout and then an ambiguous test literal conversion; the redundant conversion was removed before the passing run.

- A parameter-reading built-in probe checks all 313 samples across a plan swap and two loop wraps, then a seek. The original fast-parameter block remains unchanged.
- A plug-in event probe checks two interleaved controls, high parameter IDs, steps, curved and linear interpolation, a 64-frame track delay followed by another 64 frames in the master chain, and block sizes 37 versus 4096. This tests the shared processor boundary, not an installed third-party binary.
- The allocation guard covers offline processing including a live monitor lease expiring at 12,000 samples at 48 kHz. Out-of-range overrides are rejected.
- A binary project round trip checks opaque metadata retention, unknown-version protection, duplicate detection, point replacement and non-finite rejection.

Desktop compile, gesture/undo smoke tests, native plug-in playback, CPU profiling and the full Windows gate were not run in this worktree. Integration check: call `Session::lanes_ui` from the workflow window; `Session::arm_lane` takes the descriptor slot for built-ins and native parameter ID for plug-ins. Test both track and master effects, undo after a drag and pass, then reopen the project. The native effect automation-permission flag is not available through the current generic host API.

No contract or dependency changes. I did not access forbidden sources (§0.2).
