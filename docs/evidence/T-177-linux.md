# T-177 · Linux implementation handoff

The session exposes `Session::library_ui` for the integrator's window. The
catalog projects the live registry. Scans, individual failure retries and
missing-instance retries use the existing host. Presets use the v1 persistence
codec. Session A/B and mixed-chain snapshots hold bounded state, with fresh
IDs on append. Project replacement clears comparison, copy and review data.
See [workflow and limits](../flow-plugins.md).

## Design references

- SPEC §§0.2, 2–3, 4.7, 5.3; STATUS; [host scope](../vst3.md).
- Public CLAP [feature vocabulary](https://github.com/free-audio/clap/blob/main/include/clap/plugin-features.h)
  and [state extension](https://github.com/free-audio/clap/blob/main/include/clap/ext/state.h):
  category tags are metadata; state includes more than parameters and belongs
  to the main-thread plugin. A restore checks the class and tries a temporary
  instance before committing a preset or copied plugin. A later runtime
  failure still uses the normal placeholder and undo path.

## Verification scope

`PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check apps/rizzdaw/src/session.rs`
exited 0 (includes the library submodules). No Cargo build, Clippy, tests,
desktop run, native plugin run, Windows gate or listening check here. Disk
budget and desktop integration are coordinated by the integrator.

Suggested integration checks (not run here):

```sh
cargo test -p rizzdaw --lib session::library::tests
cargo build -p rizz-test-plugin
RIZZ_LIBRARY_FIXTURE="$PWD/target/debug/librizz_test_plugin.so" cargo test -p rizzdaw --lib live_effect_snapshot_recall_and_chain_copy_keep_distinct_instances -- --ignored
```

The regular tests cover search intersections and persistent ID favourites,
stale files, duplicate IDs, instruments, preset compatibility and validation,
stale targets, undo, independent chain IDs, reset and missing-state retention.
The ignored fixture test exercises real CLAP insertion, live state round-trip
and chain duplication. Point the variable at the actual build output when
using a shared target directory.

Desktop checks still needed: combine filters on a populated registry, verify
destination changes and cancellation, try scan failure/retry and rejected
project state separately, listen to A/B and undo on a track and Master, and
verify the VST3 path and native dialogs on both platforms. Plugin-reported
metadata, scan file stamps and a successful trial restore are not guarantees
of safe or deterministic native code.
