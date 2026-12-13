# T-159 · capture startup observability (requires Windows verification)

The pre-fix inventory is [T-158](T-158-cpal-review.md). At the first 100 ms of
delivered frames, the old gate could hide genuine loss. A discontinuity with
an observed forward jump from the preceding packet's expected end now follows
the normal Xrun path immediately. The test uses device frames, not QPC time.
`TIMESTAMP_ERROR` invalidates that packet's position, including for the next
comparison. On restart both position history and the delivered counter reset.
After the window even a zero-position flag is reported. Ambiguous startup
flags increment a relaxed process-lifetime counter. It is read in Record's
input settings and live status, including monitor-only starts. It is neither
a lost-frame estimate nor a per-take counter. No new logging, locks or
allocation on the callback; normal Xrun delivery still uses CPAL's existing
error path. A driver omitting flags, an invalid clock, or actual loss before
the first observable packet can't be reconstructed from these fields alone.

Linux commands (Cargo and rustc via `bash /tmp/opencode/rd-env`):

```sh
rustc --edition=2021 --test vendor/cpal/src/capture_start.rs -o /tmp/opencode/f159-policy
/tmp/opencode/f159-policy
CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_JOBS=1 cargo check --locked -p cpal --target x86_64-pc-windows-msvc
python3 tools/check-cpal.py
python3 tools/check-cpal.py --crate /tmp/opencode/f158.crate
git diff --check
```

All exited 0: one policy test; MSVC target **type check only**; 75 pristine
and seven pinned files. No native execution. Separately verify a slow and
a fast endpoint, restart counters, true packet loss inside and outside the
window, loaded recording, strict mode, diagnostics visibility, teardown,
device invalidation and a wired alignment reference. See also T-158's
independent findings. Follow-up: repeated the cross-check after introducing
shared RAII ownership of the command event. The last owner closes it after
the last wait/signal, including failed construction and self-drop. Verify
with Get-Process HandleCount under repeated rejected opens. This addresses
the command-event part of findings 4/5 only; other teardown risks remain.

### Packet lifetime follow-up

Guard nonempty acquired packets until ReleaseBuffer. On timestamp failure
or callback unwind, return the input frames or submit silent output. Never
retry a failed release. Treat successful zero-frame input as empty, not as
an initialized packet. SILENT uses an aligned, preallocated scratch buffer;
borrow the COM service on each wake. This addresses the inherited packet
paths identified in T-158. Invalid timestamp semantics still need native
tests: the device position is excluded from gap inference, but CPAL's public
timestamp has no validity bit.

```sh
printf '#[path="%s/vendor/cpal/src/host/wasapi/packet.rs"] mod packet;' "$PWD" | bash /tmp/opencode/rd-env rustc --edition=2021 --test - -o /tmp/opencode/f159-packet
/tmp/opencode/f159-packet
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_JOBS=1 cargo check --locked -p cpal --target x86_64-pc-windows-msvc
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_JOBS=1 cargo clippy --locked -p cpal --target x86_64-pc-windows-msvc -- -D warnings
python3 tools/check-cpal.py
python3 tools/check-cpal.py --crate /tmp/opencode/f158.crate
```

Two mock-release tests passed (failed release, early error and unwind); MSVC
target check and Clippy passed. The revised manifest verified 74 pristine
files and nine local pins with and without the crate archive. Exercise actual
empty success, SILENT, 24-bit conversion,
invalid clock, device removal between acquisition and release, and specific
ReleaseBuffer failures with a Windows test double. A Linux closure test does
not execute COM calls or measure teardown latency.

### Default endpoint notification follow-up

T-158 finding 3: callbacks now only set atomic reason bits and wake the worker.
The worker consumes coalesced reasons and classifies the change with its own
enumerator. A removal alone with a valid default is ignored; a default change
with a valid replacement invalidates the stream. Endpoint lookup failure
still reports unavailable. The callback owns the event through a shared
signal object, including on registration failure. Failed unregister retains
one callback reference and its event until process exit: a deliberate leak
on this failure path given that registration itself doesn't AddRef. Check
handle counts under normal and injected failures separately.

Re-ran the packet section's MSVC-target `check` and `clippy` commands on
Linux, both exit 0. No native timing results. The owner-thread endpoint
lookup is outside processing a packet but can still stall the stream on
device churn. Test unrelated device removal, default/no-default transitions,
concurrent drop, failed SetEvent and registration rollback. Verify quiescence
after successful unregister. This does not resolve endpoint activation across
apartments, the shared device-discovery cache or unbounded teardown.

## Isolated integration run at `f129ab0`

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
python3 /tmp/opencode/foundation-showcase.py "$cli"
```

Gate exit 1: nine shell tests compared Linux output to Windows images
before T-163. No other failures: formatting, strict Clippy, persistence
faults, dependency policy, cleanroom, builds, 16 journeys, eight probes
and factory byte/render checks passed. The local driver equivalent to
T-163's `tools/check-renders.py` verified all six 48 kHz PCM24 showcase
hashes (512/4096), unchanged levels and zero clipping.
