# After 0.9.1: acceptance and engineering order

2026-12-17 · [Live coordination](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091) · [Writers](091-ownership.md) · [Linux evidence](091-linux-correctness.md)

## 0. Finish the current evidence first

RC3 `ade891149c697030cdfde09803f814e01df3aea9`, tree
`0791f229611c7080d7b42bb38e301d26bf5cb711`. Its only changes from RC2 are
the Rune manifest and lock, Studio entry point and stale-dialog journey.
The root/Rune/perf/journeys lockfiles have 15/11/11/15 current internal
entries. Earlier engine, persistence and stream controls remain useful for
unchanged code. They cannot certify an executable, installer or hardware.

### Exact RC3 Linux checks

Linux x86-64, Rust 1.100.1, locked offline, disposable archived source and
private target. Composition receipt SHA-256
`e735a0387af826c0879e599fe4434ccb94794a2a47d86764e58d3568c754dfd4`.
Test result index SHA-256
`bb33d53fae0fd3031e63625125f1282b7b4b962dd858a4a517736abd73c43440`.

```text
cargo test --locked -p rizz-engine --test transport --test rt_safety --test stream_source --test live_instrument -- --test-threads=1
cargo test --locked -p rizz-audio-io --test alloc_guard --test state_machine -- --test-threads=1
cargo test --locked -p rizz-media --test resample -- --test-threads=1
cargo test --locked -p rizz-persist --features fault-injection -- --test-threads=1
```

**173 passed**, 0 failed. Engine 45 (6 instrument, 19 RT, 10 stream,
10 transport); 2 ignored (`memory_1x`, `memory_10x` release-only RSS).
Device doubles and allocation guards 37, media 3 and persistence 88.
Studio fixes reviewed by diff only; the Linux Studio rebuild requires
11 GiB free and remains unrun on RC3. The earlier RC2 test and lint
failures remain in the historical record. No full Windows gate run here.

### Assigned evidence

* **Windows QA** owns the [claimed gate](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7821899816).
  Keep exact candidate, package and hardware results distinct. Confirm both
  frontends preserve a pending seek and honor Stop across Save, Save As and
  Collect. Verify edits, backup, reopen, aliases, recovery and external/busy
  writers. The Studio flag-first correction filters extensions, not option
  arity: keep a project-looking option value as a follow-up parser probe.
* **Windows** owns interactive device, listening, display and GPU checks,
  and [the isolated sprint](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7822158205).
  Decide landing version with the owner before taking a new candidate.
* **Release Engineering** owns #9. [BSL approval](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7822021886)
  clears policy. Root workspace notices alone cannot establish independent
  Rune coverage. Verify the full Boost statement for clipboard-win 5.5.0
  and error-code 3.4.0 and all pinned git sources. Windows owns packaging.
  Compare extracted files with the manifest and retain the ZIP hash. A
  rebuild needs its own identity; manifest coverage does not imply identical
  archive timestamps, ordering or bytes.

## 1. Close delivered work before expanding scope

Working ledger `4c33a2dfb49906b0ed598b86e381301401dc9545`, tree
`189ac233367b75f0d4cacff92b73e5f1c3a4c92d`, has 59 accepted, 16 review,
5 active, 4 deferred, 1 blocked among 85 rows. The dispatch contains 98
cards. The 13 without rows do not imply active assignments. The RC3 ledger
predates Q2 acceptance. Formal totals: **59/64 NL1, 59/98 campaign**.

| Priority | Ready evidence | Next decision or test |
|---|---|---|
| NL1 G1 → D1 | Pressure Lock, two J2 drops and repeated compatibility renders; five guides and tour | Windows confirm playback and edits. Keep 64 bars, listening service and authored mix. G7 showcase follows G1/A5; D1 needs captures and showcase. |
| NL1 V13 | Heavy performance traces | Audit comparable raw callback tails and misses under the original thresholds. Stay experimental. Debug corpus timings do not replace this gate. |
| NL1 Q4 / A6 | Portable math measurements; offline replay and scripted journeys | Q4 cost and historical PCM differences keep it isolated. A6 official evaluation pending; no paid experiments or Astra run. |
| NL2 B4 / X6–8 / X10 | Sidechain Linux and desktop cases, effects and reduction telemetry in review | Return real Windows effect/sidechain evidence; review each effect against actual routing, bypass, latency, meter and round-trip controls. |
| NL2 K2–6 / K9 / T5 | Scale, chord, expression, MIDI transforms, sequencer, variation and time-edit branches | Start with K2/K3 independent native review. Check raw releases, overlapping voices, sustain, undo, stable IDs and reopen. Then test expression, transformations and time edits for hanging notes or displaced automation. |
| NL2 V6 / V7 / A8 | Voice extras, post-voice effects and intent library in review | Verify old patch sound and preset IDs before optional features. Keep A8 deterministic and offline. |

## 2. Parallel follow-ups outside the candidate

1. **Linux**: review delayed automation against [the corpus](091-musical-corpus.md).
   Follow with measured seek/loop note-release and stream-pressure controls.
   Track device-rate conversion separately from engine-rate playback.
   Serialize `plan.rs` and `render.rs`; retain the existing history budget.
2. **Plugin**: [adapter traces and state classifications](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7822724541).
   Linux supplies the portable recipe witness. A revision covers semantic
   math, not generated samples. Missing legacy metadata, malformed metadata
   and revision mismatch need separate outcomes. Preserve the working
   generation on rejection. Require approved contracts before extraction;
   port VST3 first with exact IDs, note routing, event ordering and off-thread
   retirement intact. Then consider CLAP over the same ForgeNode, respecting
   CLAP event semantics and VST3 queue interpolation.
3. **Interface**: [isolated Draft exercise](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7822732970)
   for log, continuous and discrete controls; Windows and Plugin own actual
   host bindings. Require keyboard, accessibility, cancel and no-op evidence.
4. **Windows after the sprint**: U6 actionable errors, U4 undo labels and
   U7 traversal before M6 modulation editing or U8 CPU detail. Preserve the
   24-stop Arrange limit, focus visibility and Space transport. W3 remains
   blocked; U9 follows the frontend decision.

**Deferred:** G2–5, Q8 migration, Q6 beyond physical probing, T1/T3 without
owner-approved contracts and T2/T4 until their prerequisites. Standalone
Forge distribution has its own gates. No implicit merges or acceptance.
