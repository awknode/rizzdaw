# T-187 P3 review repair — CLAP host note ports

Base `8b62178`, red `77c179c`, repair and ABI test `047b844` on
`task/T-187-P3-review`. Linux x86_64 (Debian 13), Cargo 1.100.1, offline,
one job. Scope: R-PLUG-06 note callbacks in live and headless print hosts.

## Finding and repair

Both hosts registered `clack-extensions` 0.2.0 `HostNotePorts`. Its
`src/note_ports/host.rs:74–78` passes `&&clap_host_note_ports` to
`RawExtensionImplementation::new`. That constructor erases the address it
receives, and `HostExtensions::register` returns it unchanged. The plugin
would see a data address in the first callback slot and no second slot.
Inspection of the other registered host tables in the same version found
single references for params, latency, state, GUI (live only) and audio ports.

The compile-time regression checks that one past the two C callback slots
is in bounds, without loading either slot. The new local `repr(C)` table
uses `*const clap_host` and `extern "C"` callbacks, with the matching host
type for Clack main-thread dispatch. The dynamically loaded Pulse fixture
queries `clap.note-ports` during init and calls **both** callbacks for each
host and rescan mode. It requires only the native CLAP dialect. The test
observes each instance before a new layout probe can clear its flag: NAMES
leaves ports valid, ALL invalidates them. Only the two test host names opt
into this probe. No processor or dependency change.

## Commands and outcomes

From the worktree root, prefix **each** Cargo command below with
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 `.

| Command | Result |
|---|---|
| `cargo -Vv` | 0; `x86_64-unknown-linux-gnu` |
| `cargo test --locked -p rizz-plugin-clap --lib --no-run` | Red: 101, E0080 (initial combined check stopped at live; separate constants in `77c179c` failed on **both**, 16-byte offset vs 8-byte allocation). No invalid call. After table repair: 0. |
| `cargo test --locked -p rizz-plugin-clap --lib instrument::live_and_print_note_ports_abi -- --exact` | 0; 1 passed, 0 failed/ignored, 23 filtered |
| `cargo fmt -p rizz-plugin-clap -p rizz-test-plugin --check` | Initially 1 (assert formatting); corrected and reran, 0 |
| `cargo clippy --locked -p rizz-plugin-clap --lib --tests -- -D warnings` | 0 |
| `cargo clippy --locked -p rizz-test-plugin --features instrument --lib -- -D warnings` | 0 |
| `cargo test --locked -p rizz-plugin-clap --lib instrument::` | 0; 7 passed including the ABI test and dense print allocation guard, 0 failed/ignored, 17 filtered. Negative state cases logged short buffer and invalid state. |
| `git diff --check 8b62178` | 0 |

Cargo reported existing unused workspace dependencies (`anyhow`, `clap-sys`,
`raw-window-handle`, `realfft`). `sha256sum target/rizz-test-plugin-build/instrument/debug/librizz_test_plugin.so`:
`406d32356f52e0e9b95823c9b2584ad7cd814d6b32daaef8b876616f7867e50a`.
Disposable `target` was 134 MiB before cleanup. No binary retained.

Focused Linux checks only. Windows, external plugins, full gates and combined
layout matrix pending integration. Keep the local registration until an
upstream replacement passes both checks; reverting to the base restores
the unsafe registration for either layout policy.
