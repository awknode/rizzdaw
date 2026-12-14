# T-171 — Linux plugin sync checks

Sparse Linux worktree, local root Cargo patch supplied by the integrator.
Commands below ran with this prefix:
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/n171 CARGO_BUILD_JOBS=1`.

- `cargo check -p rizz-plugin-clap` passed during development.
- `cargo test -p rizz-engine -p rizz-plugin-clap --lib --test live_instrument --test transport --test rt_safety --test instrument --test vst3` passed: engine 41 unit, 5 live, 10 transport, 19 RT; plugin 21 unit, 3 print, 3 VST3 (102 total; excluding a nested child rerun).
- `cargo fmt -p rizz-engine -p rizz-plugin-clap -p rizz-test-plugin --check` passed.
- `cargo clippy -p rizz-engine -p rizz-plugin-clap --lib --test live_instrument --test transport --test rt_safety --test instrument --test vst3 -- -D warnings` and `cargo clippy -p rizz-plugin-clap --tests -- -D warnings` passed. Cargo reported existing unused workspace dependencies.
- Initial combined `cargo clippy -p rizz-engine -p rizz-plugin-clap --lib --tests -- -D warnings` flagged the platform-dependent SDK enum cast. After documenting the Windows cast, retry with `-q` reached the absent `examples/afterglow/Afterglow-Mix.rizz.json` in `patch_persistence.rs`. Full engine all-tests lint and Windows workspace gate remain unverified.

The CLAP monitor fixture sends process-start beats and seconds back as
stereo audio. In an allocation-guarded offline block starting at sample
6050 (48 kHz, 120 BPM), the 6000–6100 loop wrapped at frame 50 to beat
0.25 / second 0.125. A carried processor then observed a 90 BPM seek to
tick 720 as beat 0.75 / second 0.5. The instrument fixture checks time
availability, beat/second consistency and steady sample progression in
live and standalone prints. The VST3 COM processor double checks 44.1 kHz
cycle bounds, stopped time, chunk offsets, nullable fallback and note PPQ.
These are fixture results; no commercial plugins or hardware were tested.
