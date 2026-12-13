# T-163 · repository hygiene

From T-163, with Cargo commands prefixed by `bash /tmp/opencode/rd-env env
CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR=/dev/shm/f163 RUST_TEST_THREADS=1`:

```sh
python3 tools/check-assets.py --base origin/main
python3 tools/check-cpal.py
python3 tools/branch-review.py > docs/evidence/T-163-branches.md
UPDATE_SNAPSHOTS=1 xvfb-run -a cargo test --locked -p rizz-ui --test shell
xvfb-run -a cargo test --locked -p rizz-ui --test shell
cargo test --locked -p rizz-audio-io --test hygiene
```

All exited 0. The update variable was passed via `env` only when creating
the new references. Reviewed a downscaled contact sheet of ten Vulkan images
before committing. All ten renderings are compared at the same settings as
Windows. The Linux path is `crates/rizz-ui/tests/linux-references`; Windows
retains `tests/snapshots` and native visual authority. Check other drivers
independently. Review diffs before updating any platform's references.

Negative control in a temporary `git init -q`: `git add x` with 2,000,000
zero bytes and `git commit -qm baseline`, then `python3 <absolute-check-assets.py>`
passed. Re-staging with one extra byte failed (exit 1, rejected object
`8fa792f31d3c34b42fcee16a6d4ce5e5ec7d3629`). Both workspace gates exercise
the Python checks via `rizz-audio-io/tests/hygiene.rs`. Run from a Git checkout
with Python 3 (`py -3` on Windows); use `--base` separately to inspect even
intermediate commits. See [assets policy](../assets-policy.md).

[Remote inventory](T-163-branches.md) is a snapshot at `3c6704b`. Fetch and
regenerate before review; patch equivalence alone cannot demonstrate that a
change wasn't later reverted. No deletion commands. Validate Python launcher,
checkout line endings and native snapshots on Windows.

## Isolated integration run at `0e74b81`

In the `rd-env` environment, with `CARGO_TARGET_DIR=$PWD/target`, three
build jobs, `RUST_TEST_THREADS=1` and the standalone Inspire journeys lock:

```sh
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
xvfb-run -a bash scripts/check-linux.sh
xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --features gui --locked -- --nocapture
cargo build --locked --release -p rizzdaw-cli
cli="$CARGO_TARGET_DIR/release/rizzdaw-cli"
for p in link mcp create pulse mix-map live-midi afterglow sound; do python3 -B scripts/check-$p.py --cli "$cli"; done
python3 -B examples/factory/generate.py "$cli" --check --render
python3 tools/check-renders.py "$cli"
```

All exited 0, including the workspace gate with Linux images, formatting,
strict Clippy, persistence faults, dependency policy, cleanroom, builds,
16 journeys, eight probes, factory byte/render checks and six 48 kHz PCM24
showcase hashes (512/4096), unchanged levels and zero clipping.
