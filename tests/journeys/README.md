# T-30 journey harness

Run from the checkout root in PowerShell or bash. Refresh the binaries and
seed the stand-alone test package's **local** ignored lock on each checkout
or change to the workspace dependencies. The root lock stays read-only.

```sh
cargo build --locked --target-dir target -p rizzdaw-cli -p rizz-test-plugin
cp Cargo.lock tests/journeys/Cargo.lock
cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target
```

The runner uses `target/debug` for the native CLI and test plugin. It writes
to unique subfolders of `target/journeys` and removes them on success. Set
`RIZZ_JOURNEYS_KEEP=1` and append `-- --nocapture` to the test command to
keep the generated fixtures and print their locations. No third-party audio,
plugins, shell utilities, physical device or global plugin cache required.
