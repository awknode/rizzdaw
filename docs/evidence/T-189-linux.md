# T-189 · A2 · Link clip gain proposals · Linux

Base `ff01ac7`, red `90c25a1` (new transport-only negotiation refusal;
red inferred from old parser, not executed separately), candidate `53411fd`.
Builder inspection and integrator verification. See [wire contract and A3 examples](../changes/CR-009.md).

## Integrated verification

From the complete `core` worktree at `6ef5a8f` and again at `fe60e21` source,
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/core CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo test --locked -p rizzdaw --lib link::`
passed 13 tests, 0 failed, 0 ignored. The second run took 21.27 s on the
shared VM. It includes the two independent review repairs: a snapshot UUID
and exact selection comparison bind subsequent pages to the same generation;
write-side EOF is required for the new proposal frames before UI dispatch.
Regression tests cover a changed selection on page two and a second packet
after a complete line. A real loopback client and UI harness verified reject,
accept, replay, one undo, redo and reopening at −3 dB. Existing v1 playback
clients retain the original framing. MCP and audible preview belong to A3.

## Design and compatibility

- [MCP tools, 2025-06-18](https://modelcontextprotocol.io/specification/2025-06-18/server/tools)
  recommends human confirmation. A2 keeps that decision on the desktop, outside
  the wire grammar. Select clips, start Agent Link with **Allow clip gain
  proposals**, then **Review gain** → **Reject** or **Accept gain**. The banner
  captures the request ID; dispatch after local input checks the still-active
  pairing, arrangement, modal and recording guards, controller generation,
  selection and shared CR-011 planner. One inspector batch, normal end-frame
  flush. Receipt distinguishes submitted plan from confirmed engine adoption;
  no adoption acknowledgment exists. No gain audition (A3).
- [RFC 8259 §§4,6](https://www.rfc-editor.org/rfc/rfc8259.txt): reject duplicate
  fields, check numbers before narrowing, reserve `"-inf"` for silence.
  [RFC 9110 §9.2.2](https://www.rfc-editor.org/rfc/rfc9110.txt) informed the
  lost-response policy by analogy; Link uses TCP lines, not HTTP. Retain
  canonical typed payloads with receipts; never reapply an expired ID.
- v1 status, optional playback, pairing file and saved files keep their shapes.
  Disable by disconnecting and pairing with the new box unchecked. No permission
  inheritance from transport. Revert `53411fd` and `90c25a1` together for code
  rollback. Runtime fallback and MCP compatibility await testing.

## Checks and performance bounds

Linux, offline debug build, no debug info, one job, shared VM. Command:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/c189 CARGO_BUILD_JOBS=1 cargo test --locked -p rizzdaw --lib link::
```

Started during implementation. Exit **101**: pre-existing `app/previews/tests.rs`
uses `include_bytes!` on `examples/night-market/Night Market.rizz.json`, absent
in the sparse checkout. Four existing unused workspace dependency warnings.
A second invocation timed out at 300 s waiting for the build lock. No test
binary ran; no pass, failure or ignored counts available. Materialized the
tracked fixture with `git sparse-checkout add '/examples/night-market/Night Market.rizz.json'`
without editing its content. Available `/dev/shm` then below the assigned 2 GiB
minimum (1,607,065,600 bytes before cleanup), so no further build; removed
only `/dev/shm/c189`. Integrator to run focused checks with fixture present.

`bash /tmp/opencode/rd-env rustfmt --edition 2024 --check apps/rizzdaw/src/link.rs apps/rizzdaw/src/session.rs`,
`git diff --check`, `git diff --cached --check`: exit 0. Full gates, clippy,
Windows, devices, plugin projects, frozen/read-only journeys, native dialogs,
rebuild fault injection and bridge not exercised on this lease.

Tests provided: real loopback + null audio + egui buttons, gesture and local
undo, pending and retained capacity, conflicting/replayed/expired IDs, two
edits on one baseline, recording guard, malformed/partial frames, redacted
17-clip pages, save/reopen, and existing status/transport/disconnect tests.
Generated mono 48 kHz fixture: 24,000 little-endian PCM16 samples of 256,
sample-byte SHA-256 `bf9f73793971204feb64adb77ec7b7939ef21fd4c0b7d9fb7f2c1986bf053d89`
(computed independently from repeated bytes `00 01`). Temporary files only.

Static bounds, no measured timing claim: existing worker retains at most eight
16 KiB inputs and queues one typed command. No human wait on the socket.
Review retains ≤128 fixed-size receipts, ≤4 pending for ≤120 s. Each page
returns ≤16 items; rejects selections above 256. UI still clones selection via
UiModel and scans tracks/clips for stable IDs; large-project cost unmeasured.
No proposal data, parser or socket enters the audio callback. No raw timing
artifacts or hardware results.
