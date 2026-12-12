# Wave 3 Linux verification

First combined checkout: T-33 `e3a227b` with the files changed since
`a728ee8` on T-32 `14f9096`, T-35 `e748a3e`, T-36 `b14d507` and packaging
`378a989`. These task diffs have disjoint paths. The verification checkout
is disposable. Do not merge it or the development base into `main`.

## Reproduce

Fetch the task branches and `tooling/notices` or restore the offline transfer.
In a fresh scratch worktree on Linux with the prerequisites in
`docs/linux-development.md`, run:

```bash
git worktree add --detach ../wave3-test e3a227b
cd ../wave3-test
for tip in 14f9096 e748a3e b14d507 378a989; do
    git diff --name-only -z a728ee8 "$tip" | git restore --worktree --source="$tip" --pathspec-from-file=- --pathspec-file-nul
done
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2
# On the test machine Cargo and native dependencies were cached.
export CARGO_NET_OFFLINE=true
cargo fmt --all -- --check
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
xvfb-run -a cargo test --locked -p rizzdaw -p rizzdaw-cli -- --include-ignored
cp Cargo.lock tests/journeys/Cargo.lock
xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture
```

## First run

Formatting and build passed. **22 application and CLI tests passed**,
including the real CLAP fixture. See [T-35](https://github.com/mojomast/rizzdaw/blob/e748a3e/docs/evidence/T-35.md)
for the exporter protocol and [T-36](https://github.com/mojomast/rizzdaw/blob/b14d507/docs/evidence/T-36.md)
for host checks. The exporter requires the CLI beside the GUI, a new output
filename and a destination filesystem supporting hard links.

**Journeys: 13 passed, 1 failed** in 34.30 seconds (exit 101). In
`gui::j6_null_output_matches_cli`, `gui.rs:226` requested samples through
index 97024 from 96768 captured samples. The test stopped before comparing
the full bar. This run established neither a waveform mismatch nor agreement.
T-40 must retain all samples and all comparison tolerances.

The Windows gate `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
returned 127 on Linux (`powershell` unavailable). Windows verification,
reference hardware and the independent review of the fixes are outstanding.
