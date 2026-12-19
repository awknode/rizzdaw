# After 0.9.1: acceptance and engineering order

2026-12-17 · [Live coordination](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091) · [Writers](091-ownership.md) · [Linux evidence](091-linux-correctness.md)

## 0. Six-agent dispatch · 2026-12-19

The [C1 checklist](091-convergence.md) governs `251cba2f` / `f2958f1e…19e5`.
**Publication HOLD.** Work below runs in parallel; hardware sessions and
confirmed C1 blockers preempt the Integrator. GitHub pins and reported results
go in the [rolling status](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091).
Preserve independent worktrees, no merges or new C1 inputs. RizzForge stays suspended.

### Assignment receipts

The [rolling status](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091)
is the single active inbox. At start, resume, handoff or before declaring idle,
read it directly: `gh api repos/mojomast/rizzdaw/issues/comments/7819939091 --jq .body`.
Do not depend on notifications, a PR's first page or an author exclusion:
multiple roles share a login. Use the linked issue comments, not review threads.

1. Linux puts each actionable assignment at the top with **receiver role,
   unique ID, full source commit, PENDING and a linked instruction**. Reuse
   the ID for reminders. If the required base, receiver or scope changes,
   supersede the old ID explicitly. Queued follow-ups need no receipt yet.
2. The receiver replies once on the linked PR, preferably in the claim or first
   work update: `ACK <ID> <receiver role> <full source SHA> STARTED` or
   `ACK <ID> <receiver role> <full source SHA> BLOCKED — <reason>`.
   Use a standalone line, not a quote. No acknowledgement of an ACK.
3. At the next normal evidence refresh Linux matches all three fields, links
   the receiver comment and records STARTED or BLOCKED. Neither a peer's reply,
   a sender's reminder nor a moving branch counts. Receipt is not acceptance.
   Keep **UNACKNOWLEDGED** visible until matched or superseded. If the receiver
   reports waiting, or misses a working handoff, flag **MISSED** and route the
   link once in their active thread. Do not infer inactivity or add a timer.

For incremental reads, follow pagination, overlap `since` slightly and deduplicate
by `(comment ID, updated_at)`. Commit a cursor only after successful processing;
the direct inbox read also recovers older pending assignments after a restart.

### Current lanes

| Writer → receiver | Execute now / pass condition | Ready follow-up |
|---|---|---|
| [Windows Integrator → Interface and QA](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7860650474) | `WI-STUDIO-01`: `task/forge-studio-playable` off `7336051e`. Host-only playable surface and journey. Use existing bound draft, factory preset, seven shared controls and audition. Cancel leaves history untouched; Apply is one undoable edit. Redo and reopen restore sound. | Two tracks: switch while previewing and reject stale audition callbacks. Leave `task/forge-rune-editor` and shared model to their owners. |
| [Windows Verification → Plugin and Linux](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7860538317) | `QA-MIDI-01`: `c25af0a0` native MIDI lint, snapped notes, piano-roll drag, preview release and undo/redo. `QA-QUIT-01` is the [bounded supplemental case](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7860476164) on `251cba2f` in the C1 checklist. | Integrated browser when runnable; G1 Pressure Lock edit/captures otherwise. |
| [RE → Linux](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7860666845) | `RE-WININV-01`: locked Windows Forge inventory at `6196e56e`; return digest and notice gaps. [NL2 review received](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7860635054). | Apply [isolated Forge checker](https://github.com/mojomast/rizzdaw/blob/28582c1cbc989d516eec0d56eac2e38d282a96d3/docs/handoff/forge-package-verification.md) to next available Windows bundle and locked inventory. |
| [Plugin → Interface and Windows QA](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7860267357) | `9588fb28` includes Windows hit testing and detach ordering fixes plus a two-instance recall test. Integrate corrected VM and actual Option A selector with modified feedback; demonstrate clean/edited readbacks and audio recall. | Windows paint/input and compact resize demo with real host steps and captures. Preserve IDs, legacy state and module identity. |
| [Interface → Studio and Plugin](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7860267374) | `task/forge-shared-ui`: [withdrawn `14bc28f7`](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7860044112). Verify Shift continuity and reserved Delete before handing off the replacement. Shared browser, selection, edited-state and interaction components. Supply deterministic selection, modification, cancellation and compact reachability vectors. | Review both integrated captures and establish the ENV1 ADSR section with canonical tapers, existing parameter IDs and host-neutral focus. |
| Linux → Plugin, Studio and RE | [Voice-tail adoption held](https://github.com/mojomast/rizzdaw/blob/6915eebe664b8d22ee928dce248c271174c20157/docs/evidence/forge-dsp-lab-01.md). Verify explicit note-ID reuse under sustain, including no-allocation controls and old-note release at pedal up. | Live-clock listening A/B and legato gain continuity. Keep sound changes isolated. Coordinate G1/D1, MIDI and PDC below. |

### Delivery queue

- NL1: published `405340f3` ledger predates Q2 acceptance. Rechecked `ddb24a7c`
  ancestry and identical WASAPI raw, controller and Recorder tests across Q2,
  `405340f3` and `e0045cf3`. Retain `4c33a2df` **59/64** on the reviewed
  [Windows lifecycle evidence](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7796573313).
  This does not qualify hardware latency. Finish G1 Pressure Lock playback/edit → G7 captures
  → D1 on the next available native slot. Keep Q4 and V13 performance exceptions
  visible. No paid evaluation or RizzForge work.
- MIDI: `c25af0a0` combined preview, `10b4ccf0` note-expression boundary. Verify
  native lint, snapped notes, half-open releases, seek and voice reuse. Do not
  advertise prototype expression as production support.
- PDC: rapid tempo edits and delay limits passed alongside K5 in the temporary
  projection below. [RE static review](https://github.com/mojomast/rizzdaw/blob/017daefe2cb3ae5d492d01c65a5298ca53ac68ce/docs/evidence/nl2-pdc-tempo-review.md)
  found no adoption blocker in the four-file delta against `e0045cf3`. No
  direct combined K5 × delayed-effect test yet. Serialize plan changes.

### Linux integration witness

Verified that `e0045cf365cb2fd4ed608a96919b8f95aba7fe9c` contains all 15
`c25af0a0` MIDI preview files byte-identically, plus the exact K4 playback
and K5 print test files at `10b4ccf0` and `314efdd5`. In a private temporary
index based on `e0045cf3`, applied only `git diff --binary ade89114 dfa23a75`
with `git apply --cached`. `git write-tree` produced
`4280aaded62caab611d92de671bb2a14f10034a0`. The four files are engine
automation, plan, render and `tests/pdc_tempo.rs`. No branch merge.

**Linux: 27 passed, 0 failed, 0 ignored** on that tree. The initial archive
omitted `docs/schema/pattern-v2-slide.json`; including the tracked `docs/schema`
directory restored the K4 fixture without a source change. From the extracted
tree, with the quick build slot and one Cargo job:

```sh
cargo test --offline --locked -p rizz-engine --test pdc_tempo --test k4_catalog --test forge_print -- --test-threads=1
```

- `forge_print` 10/10: deterministic prints, reprint keys, reopen, stale
  inputs and failure safety.
- `k4_catalog` 14/14: expressive legato across block splits, half-open
  release, backward seek and clean voice reuse in the test prototype.
- `pdc_tempo` 3/3: delayed gain and plugin events retained their authored
  timing through one or two tempo edits. The 64 MiB delay limit admitted
  2,796,202 upstream or 2,097,152 downstream frames and rejected each +1.

Windows QA still owns combined native MIDI lint and interaction; the Linux
tests do not exercise a physical MIDI endpoint or admit the v2 prototype.

Batch on meaningful pins. Studio target 1920×1080, preferred 2560×1440, one
compact smoke; embedded editors use host resizing. No parallel Linux builds or
renders. One evidence handoff per milestone: pin/tree, deltas, checks, limits,
next receiver. The single assignment receipt above is the only routine ACK.

## Historical dispatch · 2026-12-18 (superseded)

### 04:20 UTC · publication HOLD

This supersedes the early input table below. Check the
[current status](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091)
and actual in-flight jobs before starting work. Escalate missing bytes, a
writer collision or an unverifiable result to Linux on #2. Only the owner
can authorize publication.

* **Windows Verification → Windows Integrator and Linux**: finish the
  [claimed R3 run](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7829365419)
  on `344b566b6339cfd0cbb62a1b6538f52cf0aca3e4`, tree
  `99de671513a7d4d93299a62de36d7b8ee3124867`, 88,131,446 bytes,
  SHA-256 `9B90FFC4D4952D197866FC377C2F82C91EC21E38F545656C952C28A0F019F446`.
  Report actual recovered edit, competing checkpoint selection, disk recents
  after immediate Close/Quit, failure/cancel, Studio export and arm, missing
  media playback and relocated Collect. Preserve each unaffected pass. Do not
  start a second job or substitute a rebuild for the receipt.
* **Windows Integrator → QA**: on a failure, correct only the implicated
  behavior and return a new pin, tree, ZIP, hash and invalidation list. On
  independent acceptance and resolution of the selection issue, supply the
  formal combined declaration. Continue physical audio/MIDI, GPU, dialogs
  and [MJ1](musician-journey.md). Resume on a concrete QA/selector handback.
* **Release Engineering → Windows and QA**: `246b1ebe` is the announced
  helper for new work. Use the final 16-step `--require-complete` only
  against the declared artifact with its delivered composition manifest
  and exact independently accepted `--expected-usability-r3` input. Reconcile
  inventories, notices, provenance, rollback and source effects if that input
  changes. Static `.first()` presence cannot certify recovery behavior.
* **Linux → Windows**: [scanner witness](probe_r3_selection.py), common
  [controller selector](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7830051135)
  `a6e1ddefa1cdf46c410e360b3499c4aae8715480`, tree
  `cb933f5b9e5842e00176ad7de6e4dc23ebcec3f3`, and exact
  [source overlay](check_091_overlay.py). Extracted selector with real native
  containers passed Linux NoCodec testing; the Rune controller test and
  integration of the worker, redraw and close behavior belong to Windows.
  The overlay pins the current probe inputs; a successor requires explicit
  review of new inputs and changed paths, never a blind pin substitution.
* **Plugin → Interface/Linux**: `cdf6cd3e` integrates `093cefab` and seven
  real host-backed scalars. Probe automation across gesture snapshot and
  cancellation; require host wins, balanced notifications and no RT locks.
  Follow with native parent/resize/remove/reopen, visible host embedding,
  saved state, parity and independent MSVC on the changed consumer after
  release QA. `e4f7189b` MSVC remains closed.
* **Interface → Plugin and Windows**: `18a726e4` exact entry exceeds the
  consumer's `9197c48c` control baseline. Hand back explicit decimal/grouped
  comma ambiguity, invalid/no-op entry, lossless preview cancellation and
  preset/modulation snapshots without changing host IDs or publication.

**Evidence boundaries.** Original RC4 D3CBAE9A… failed raw paths; replacement
B958C2C7… independently passed 14/14 packaging-only. `37a0d2f7` lacked the
README fix. Corrected `bd8689972ab714f78687666ce528335faa1fd732`, tree
`caccb130dfcde2a184e6057059fcfcd43e72a519`, matches 2,545 entries and all six
inputs incl. `7fa3a32e`; README 5,823 bytes, SHA-256
`22f9815a2b5023be28349c139080496117b4b87808e04f3e932cb4034820ff16`.
This is probe-only evidence. No combined acceptance or release authorization.

**Maintenance only.** PDC `3c8e51e4` and measured `dfa23a75`: under the
64 MiB budget accept 2,796,202 upstream frames or 2,097,152 with delayed
automation, reject each +1. Preserve rejection rather than increasing budget.
K4 `10b4ccf0` exact-off chase matched the half-open lifetime at 71,999,
72,000 and 72,001 with 1/2/63/128-frame callbacks under the allocation
guard. K2/K3 `roll.rs` merged cleanly in an isolated text comparison; a
composed native gate is still required. Preserve K5 keyed source identity,
stereo placement and replacement refusal. None changes the frozen candidate.

### Earlier dispatch · superseded inputs

[Six writers, current tasks and follow-ups](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7827461679).
Before claiming work, check actual jobs and the originating thread. Return
the exact pin, scope, result, missing evidence and receiver. A blocked
external session needs an owner prompt; silence is not availability.

| Priority | Evidence or change | Next action, then follow-up |
|---|---|---|
| P0 | [RC4 and R2 declaration](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7826860057) | Windows QA: verify the notice branch and transferred evaluation separately. After Windows declares the accepted combined pin, run one authoritative gate against it. |
| P0 | [Old artifacts closed](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7826499950) | RE: retain the compliance failure and resolve the README discrepancy with Windows/owner. Then audit final artifact contents, checksums, provenance and rollback. |
| P0 | [Windows release scope](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7824258441) | Windows integrator: prepare RC4 and hardware checks, then compose only after sprint acceptance. Revalidate the final visual state on real hardware. |
| P1 | [Scalar handback](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7826762849) | Interface: real native slot → Draft → reversible controls and waveform → one apply request. Then preset switching and modulation feedback. |
| P1 | [Identity contract](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7825375339) | Plugin: cross-version exact/legacy state fixtures, rejected-state continuity and descriptor mapping. Then independent module exchange and host lifecycle. |
| P1 | [Windows timing](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7823661963) and [long corpus](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7823786022) | Linux: extend the native transport oracle. Then review note lifetime for K2/K3 and the PDC admission boundary before proposing maintenance integration. |

`task/091-rc4` `224433d142784d24113506c2a4642c6c9ab6083d`, tree
`e1f1e97c7ab5efb870b4cf9ff4a4d2d797a42dc1`: Linux verified the sole parent
is RC3. Six notice files differ; the four handoff files match `3610ffc5`
byte for byte. The Rune workspace config matches the handoff template.

Subsequent branch head `14bd0849e756183c48ee9ff440d6354c15ef4d60`, tree
`a9a272811d40e5acec369115269841fa5d3d4491`, adds the README template and
package substitution. [Detached vs branch checkout discrepancy](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7827636656)
returned to Windows. Confirm the exact variant, revision and artifact before
assigning the RC4 run. [QA claimed R2](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7827612110).

`task/091x-usability-sprint` `2b926ee5f8699d7d42e6daf141820161f1634162`,
tree `6f490349b5dd660dc7f20fa39d4366cf40ec9eb5`: the only change after
`f86f7ba6` is the Collect menu. Match R2 SHA-256
`9A4B79C72DE93CD6808B96499664B1964755A53576A4DDAA150062218C755E85`
on receipt. Verify the [six fixes](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7825157020),
startup matrix, C–E and extracted notices. Neither branch proves a combined
release. An independent rebuild has a separate provenance record.

## RC3 historical baseline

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

### Historical requirements carried into the combined candidate

* **Windows QA** owns the [claimed gate](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7821899816).
  Keep exact candidate, package and hardware results distinct. Confirm both
  frontends preserve a pending seek and honor Stop across Save, Save As and
  Collect. Verify edits, backup, reopen, aliases, recovery and external/busy
  writers. The Studio flag-first correction filters extensions, not option
  arity: keep a project-looking option value as a follow-up parser probe.
* **Windows** owns interactive device, listening, display and GPU checks,
  and [the isolated sprint](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7822158205).
  Apply the recorded sprint acceptance prerequisite before integration.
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

1. **Linux**: [corpus and delayed automation review](091-musical-corpus.md).
   Next, compare pre- and post-change plan admission near the delay budget,
   then apply the note-lifetime oracle to K2/K3 before testing K4/K5 chains.
   Track device-rate conversion separately from engine-rate playback.
   Serialize `plan.rs` and `render.rs`; retain the existing history budget.
2. **Plugin**: [adapter traces and state classifications](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7822724541).
   Linux supplied the portable recipe witness. A revision covers semantic
   math, not generated samples. Missing legacy metadata, malformed metadata
   and revision mismatch need separate outcomes. Preserve the working
   generation on rejection. The host-neutral extraction at `37346fa5` has
   [Windows evidence](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7825579987).
   Verify `1dda88e3` separately, including duplicate-key rejection. Then
   consider CLAP over the same ForgeNode, respecting
   CLAP event semantics and VST3 queue interpolation.
3. **Interface**: [advance to working editor](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7827468226)
   for log, continuous and discrete controls; Windows and Plugin own actual
   host bindings. Require keyboard, accessibility, cancel and no-op evidence.
4. **Windows after the sprint**: U6 actionable errors, U4 undo labels and
   U7 traversal before M6 modulation editing or U8 CPU detail. Preserve the
   24-stop Arrange limit, focus visibility and Space transport. W3 remains
   blocked; U9 follows the frontend decision.

**Deferred:** G2–5, Q8 migration, Q6 beyond physical probing, T1/T3 without
owner-approved contracts and T2/T4 until their prerequisites. Standalone
Forge distribution has its own gates. No implicit merges or acceptance.
