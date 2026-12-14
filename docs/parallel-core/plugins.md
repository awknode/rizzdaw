# P · Make existing plugins usable in a stereo song

Read [coordination](README.md), [verification](verification.md), [host scope](../vst3.md), [Windows evidence](../evidence/windows-vst3-071.md), SPEC R-RT, R-ENG-05/06 and plugin requirements. Paths below are relative to `crates/rizz-plugin-clap/src/` unless qualified. Preserve main-thread component and editor ownership, audio-processor transfer, isolated scan/print children, instrument consent, missing-plugin placeholders and state limits. A scan result is not proof of successful processing.

**First outcome:** open a stereo song with an effect that advertises an optional key input and a synth with optional outputs. Render their main stereo paths, retain automation and restore on reopen. Routing the extra ports is a separate milestone.

## P1 — Layout policy and fixtures

Own new `crates/rizz-plugin/src/layout.rs`, `test-support/rizz-vst3-fixture/src/` and `test-support/rizz-test-plugin/src/` fixture cases. Integrator registers modules. Start from `vst3/component.rs`, `vst3/mod.rs`, `instance.rs`, `crates/rizz-core/src/plugin_api.rs`. Submit a minimal shared policy contract to the integrator. Keep format-specific storage private. Preserve existing serialized IDs.

- Capture an ordered, bounded inventory per direction with physical index, stable ID where supplied, role, channels, default state, available event input and precision. Return usable main ports, dispositions for every other port and a structured reason when unsupported. Do not collapse scan/probe failure into unsupported layout. Reject negative counts, overflow, impossible widths, unsupported precision, multiple ambiguous mains and unbounded plugin-reported storage before allocation. Propose explicit per-direction and total sample budgets with boundary tests in the CR.
- Synthetic cases: stereo passthrough, stereo plus optional input, synth with aux-only audio input and notes, synth with extra outputs, changed layout on state load, unsupported mandatory extra, invalid count, activation failure and unchanged stereo fallback. Each fixture checks indices, channel arrays and silence, writes distinct deterministic signals per output, and exposes a nonzero latency case. Test safe rejection, complete rollback and reactivation. Keep old fixtures available unchanged.
- Deliver a shared expected-results table for both builders. Freeze the private contract before parallel dispatch of P2/P3. Test against an independent oracle, not values read back from the new policy.

## P2 — VST3 adapter

Own `vst3/{mod,component,audio}.rs`, `vst3/audio/tests.rs` and VST3 integration tests. Coordinate standalone print wiring in `instrument/vst_print.rs`. Preserve native editor attach sizing on Windows.

1. Classify the instrument from main audio roles, event support and class information. A synth with only auxiliary audio inputs can still be a synth. Inspect and negotiate all buses while inactive. Re-query actual arrangements after state restore and negotiation, including a declined request. Use only a verified stereo main, correctly activate note input and supported buses, deactivate unused ones, and unwind partial activation in reverse order. If layout changes during use, request off-thread renegotiation or suspend with a clear reason.
2. Allocate complete, stable bus tables before processing. Preserve counts, physical indices, channel counts and correctly sized channel-pointer arrays even for inactive buses. Null sample addresses only where the inactive-bus contract permits. Silence flags alone never justify invalid active buffers. Never truncate to the mixer width. Re-query latency after activation, trigger PDC recompilation on changes.
3. On the combined preview preserve sample-zero context, event offsets, PPQ, automation splits, seek, stop fade, short loop wrap, sample-rate and tempo changes, stopped monitoring and print tails. Do not replace T-171 or change legacy untimed providers. Test the actual native checkout, print and render paths. Keep host code allocation-free under the guard.

Public contracts: [component buses](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/master/vst/ivstcomponent.h), [audio buffers and arrangements](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/master/vst/ivstaudioprocessor.h), [musical timing](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/master/vst/ivstprocesscontext.h).

## P3 — CLAP adapter

Own `instance.rs`, `processor.rs`, `instrument.rs` and new CLAP tests, excluding P2's VST3 submodule. Preserve enumeration order, flags and port IDs through probing. Verify main index zero where flagged. Handle missing optional activation support explicitly. When neutral unused inputs and discarded outputs are supported, keep all required buffers valid and clear them each block. For deactivated ports obey constant-mask and neutral-sample rules. Never use VST3 null-pointer semantics here. Restore activation after a rescan and revalidate state, instrument classification and live/print guards. Reject an unsafe layout explicitly.

Test extension present/absent, refusal, repeated activation, short blocks, stale output poisoning, note input with optional audio input, automation, instrument printing, state recall and T-171 steady time across loop/seek. See [ports](https://github.com/free-audio/clap/blob/main/include/clap/ext/audio-ports.h), [activation](https://github.com/free-audio/clap/blob/main/include/clap/ext/audio-ports-activation.h), [process](https://github.com/free-audio/clap/blob/main/include/clap/process.h).

## P4 — Cache, browser and end-to-end compatibility

Own `crates/rizz-plugin/src/cache.rs`, scan/registry tests and desktop plugin catalog integration by lease. Check `apps/rizzdaw/src/session/library/catalog.rs` on Flow. Old cache entries can skip unchanged plugins even after a format bump. Track probe-policy generation. Re-probe previously successful but unsupported entries once on a requested rescan. Keep failures quarantined until explicit retry. Preserve class identity, duplicate handling, path checks and consent. Report main-only, fully routed, unsupported reason or probe failure separately. Never authorize a module merely because it became usable.

Test cold/warm caches, stale success, failed quarantine, deleted and moved modules, duplicate names, expired consent, missing plugin save/reopen, restored automation and rollback to the previous policy. For each available licensed installation record version, layout, scan, instantiate, non-silent main processing, editor where supported, reopen, print and CLI export individually. Re-test the extra-input and multi-output cases in the Windows evidence. Record unavailable cases honestly. Do not redistribute binaries or presets.

## P5 — Follow-on routing, gated by an accepted design

Own a route proposal and new isolated routing fixtures. Integrator owns document, schema and shared graph wiring. Map one external key input to an existing track first, then expose one secondary instrument pair as an explicit return. Specify stable identity across rescans, cycle rejection, disconnected defaults, solo/mute, freeze, undo, older readers and missing ports. Reuse the internal side input and delay machinery in `mix.rs`, `plan.rs::connect` and `render.rs`. Current internal channel side input does not provide plugin auxiliary buffers. Extend edge latency and lifetime for both outputs. Prove impulse alignment on unequal-delay branches, no duplicated dry signal, cycle refusal and round trip. Unsupported graphs stay on the existing path. Do not enable with worker execution until I4 revalidates these new edges.

## Verification

```sh
cargo test --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml
cargo test --locked -p rizz-plugin -p rizz-plugin-clap
cargo test --locked -p rizz-engine --test live_instrument --test transport --test rt_safety
cargo test --locked -p rizzdaw --test instrument_print
cargo test --locked -p rizzdaw-cli --test cli
```

Run relevant fixture builds and preview-only checks from the linked Windows handoff on the combined source. Gather per-format evidence independently. Ship main-only after P4 verifies both formats. To roll back, select strict stereo policy, invalidate only the derived capability results and retain session bytes and quarantine.
