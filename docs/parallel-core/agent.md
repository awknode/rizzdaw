# A + L · Review one audible change safely

Read [coordination](README.md), [verification](verification.md), [agent workflow](../agent-guide.md), [MCP boundaries](../mcp.md) and [mastering](../mastering.md). Preserve the current file recipe, existing clients and default read-only behavior. New capabilities below are proposals. The first vertical slice is a gain adjustment on one editable clip, with an audible comparison and one undo step.

## A1 — One typed musical operation

Own new parity fixtures under `apps/rizzdaw-cli/tests/` and narrow changes in `apps/rizzdaw-cli/src/agent/{catalog,edit,batch}.rs`. Compare the CLI private-copy `with_gain_db` path with `apps/rizzdaw/src/session.rs`, `crates/rizz-ui/src/model/controller.rs` and `crates/rizz-core/src/edit/mod.rs`. The desktop already has `EditCommand::SetClipGain` and batch history. Reuse them.

Propose one typed operation descriptor with stable target ID, units, valid range, silence representation, preconditions and change summary. Conversion from existing file selectors stays at the CLI edge. Share validation and deterministic before/after semantics through an approved existing common layer. Keep policy at the edges. No global rewrite or shortcut around frozen/read-only tracks. A new public contract goes through a CR. Preserve v1 file revision, unknown fields, empty/no-op handling, sibling output and no overwrite.

Build an independent golden table: valid boost/cut, silence, boundary values and just outside, wrong type, nonfinite, duplicate names, nonexistent target, stale input and an invalid second edit. Compare file recipe, menu and command outcomes on the same snapshot. Compare semantic fields and media references, not incidental timestamps. After parity, add one operation family per review, starting with pan, fades and note velocity. Catalog entries must prove preview, apply, undo and save/reopen.

## A2 — Desktop proposal lifecycle

Own new `apps/rizzdaw/src/link/proposals/` and tests. Integrator leases controller/editor wiring and registers a separate versioned capability. Read `link/{protocol,server}.rs`. Keep v1 status and optional transport working. No live mutation from the network worker. Keep desktop permission for proposals distinct from transport, file writes, review rendering and instrument trust.

1. Expose a bounded, paged, redacted selection snapshot only after explicit local opt-in. Use opaque stable IDs, current value, units, allowed range, session epoch and monotonic edit generation. Exclude paths, audio, tokens and plugin state. Editor replacement changes epoch. Every relevant mutation, undo and redo advances generation, including changes returning to the same document pointer. Cover fast-path edits and in-progress gestures or mark busy.
2. Submit a typed request with operation ID, epoch, expected generation, target and requested value. Validate on a snapshot. Bind ID to canonical payload and session. Same request returns its existing receipt, conflicting reuse fails. Bound queued bytes, outstanding proposals and retained receipts. Refuse expired IDs rather than silently re-executing them. Return pending immediately and poll status. Respect 16 KiB desktop lines, 750 ms socket timeout, two-second client deadline and session expiry. Never hold a connection for human review.
3. Show track/clip, old → new dB, affected span and local Accept/Reject. The UI thread rechecks pairing, permission, expiry, generation, target, gesture, modal, recording, read-only and freeze state. Use one batch and normal rebuild. Report applied document revision separately from engine adoption. Mark pending audio or rebuild failure honestly. No partial edit on validation failure. No silent rebase. User input wins.
4. Reject, disconnect, timeout, reopen or revoked permission cancels pending work and clears private state. No disk write, plugin reload or implicit save. Keep operation data out of the callback. With two proposals on one revision the first valid acceptance invalidates the other.

Test edit → undo → stale accept, duplicate after lost response, simultaneous proposals, expired/replaced pairing, operation-ID conflict, busy recording, malformed input, partial and oversized frames, full queue, cancelled preview, save/reopen and one undo. Verify no changes on refusal. Disable the new capability to return to the existing Link surface.

## A3 — Bridge and human audition

Integrator owns `scripts/rizz-mcp.py`, `scripts/check-mcp.py` and activation. Builder owns new desktop review view and end-to-end fixtures by lease. Negotiate capability explicitly on both ends. Advertise only available operations, never relax older clients. Bind review to the exact proposal and baseline. Integrator extracts the L2 native range renderer to a private shared module through the normal CR process, or uses a desktop render child on private before/after snapshots. Never route an unsaved edit through a stale file. Audition before/after from the same musical position at matched monitor loudness where measurable, show trims and allow an untrimmed check. A pure gain edit may disappear under matching, so demonstrate the gain in the full mix. Listen without mutating the live project, adding history, executing external modules or changing export gain. Unsupported preview remains clearly unavailable.

Require protocol round trips, tool discoverability, opt-in isolation, stale receipts, revocation and undo. Follow the [MCP tool specification](https://modelcontextprotocol.io/specification/2025-06-18/server/tools). Reuse repository error and size conventions. The new proposal channel cannot authorize itself or approve an edit.

## L1 — Evidence before recommendations

Own new `crates/rizz-engine/src/analysis/review.rs` and deterministic tests. Keep work offline. Reuse `analysis.rs` and `analysis/loudness.rs`. Define a versioned, bounded report with snapshot identity, algorithm version, rate, half-open frame interval and musical ticks, stable source IDs, signal tap, units, valid duration, warning flags and unavailable reasons. Keep measured audio separate from symbolic note facts.

- Report sample peak, clipped frames or samples with explicit units, RMS, existing gated LUFS when valid, stereo correlation and short-window levels. Preserve null readings. Never label a sample peak as true peak. See [BS.1770-5](https://www.itu.int/rec/R-REC-BS.1770-5-202311-I/en) and [EBU Tech 3341](https://tech.ebu.ch/publications/tech3341) for metering definitions. Do not claim standards conformance from a tone test.
- For possible overlap use aligned windows on individual tracks, sum channel powers rather than cancelling opposite phases, and compare only coincident active windows. Initial experimental configuration: 2,048-frame Hann window, 512 hop at 48 kHz, document normalization, bin-to-Hz mapping, activity threshold and coverage. Record timing and strongest shared bands. Cap track pairs and output count. Calibration fixtures establish thresholds before advice. A shared band is evidence to audition, not a diagnosis.
- From actually scheduled note onsets summarize density, velocity range, repeated phrases and timing differences in ticks and milliseconds. Include swing, groove and tempo semantics. Do not infer audio pitch from written notes. No overall taste score or automatic mix changes.

Tests: silence, short or fully gated segment, hard pan, polarity inversion, mono, known peak, simultaneous same-frequency tones, alternating tones with the same average spectrum, disjoint bands, aligned/shifted onsets and repeated motifs. Verify no overlap flag for separated activity except documented window boundaries. Add hand-calculated expected values and tolerances. Keep the feature out of the live callback.

## L2 — CLI range review

Own new `apps/rizzdaw-cli/src/review/` and CLI tests. Integrator connects parser/help. Read `src/project.rs`, `src/render.rs` in that app and `crates/rizz-engine/src/offline.rs`. Define a proposed `review` action for a saved revision, selected IDs and [start,end) musical range. Existing `render --range` specifies duration from zero. Do not overload it.

- Start native-only. Inspect every external slot including instrument, track, disabled and master before host construction or restore. Ordinary CLI render may restore effects without instrument trust. Reject unsupported dependencies with a reason. Enforce budgets before decoding: source bytes, decoded frames, duration including pre-roll, selected tracks, passes, memory and cancellation. Verify actual content digests, no source modifications.
- Use the real offline path from origin, discard preceding output and trim exactly to the requested frames. Do not seek into an uninitialized effect. Compare a selected range with the same slice of a full Float32 render including sustained MIDI, delayed return, automation and boundary events. Cap excessive pre-roll with a clear failure. No silent truncation.
- Prefer isolated pre-master track taps while preserving sidechain context. First milestone can report mix only plus independently rendered dry tracks labeled as such. Solo passes can change returns, keys and nonlinear dynamics. Mark unsupported comparisons instead of claiming their sum recreates the master. Test cancellation and media replacement during analysis.

## L3 — Bounded review over MCP

Integrator owns bridge scripts after A3. Builder owns new CLI workshop-policy tests and report fixtures. Current bridge deliberately omits project rendering. Add a separately enabled read-only review capability only after boundary review. If the workshop cannot be confined or a dependency cannot be verified, keep CLI-only. Explicitly prohibit arbitrary commands, plugin execution, automatic saves and out-of-workshop assets. Check **all nested references** under existing workshop rules, including absolute, linked or redirected media. Use stable validated handles or an immutable private snapshot and recheck revision on publication. Do not return workstation paths or raw audio. Keep existing 1 MiB protocol and 30-second subprocess limits. Terminate and clean up on timeout.

Cache reports only within the session, for example ≤16 entries and ≤4 MiB total with eviction. Key by exact revision, verified media digests, scope and IDs, range, sample rate, block, engine build, algorithm and settings. Revalidate dependencies on hits. Bypass unknowns. Test equal-size changed media, moved assets, hard limits, stale edits, cancellation, bad paths, timeout, cache invalidation and revocation. Disable the capability without changing ordinary CLI or MCP use.

## Verification

```sh
cargo test --locked -p rizz-engine --lib analysis
cargo test --locked -p rizzdaw -p rizzdaw-cli -p rizz-ui
cargo build --locked -p rizzdaw-cli
python3 scripts/check-mcp.py --cli /absolute/path/to/rizzdaw-cli
```

Substitute the actual built executable. The [combined journey](verification.md) must demonstrate one reviewed edit and the musician's ability to discard it.
