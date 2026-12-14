# Native track instrument slot (T-216 / Forge V0)

## Reason

R-P2-02, R-ENG-03/04/05/06 and R-RT-02 need stable per-track identity for
polyphony across clips, modulation, latency and state transfer. A clip tone
cannot own those. See [Forge design](../forge-design.md).

## Old behaviour

`Track::devices()` describes a processing chain. Hosted instruments can consume
pattern edges; otherwise a recognized native pattern can supersede clip media.
There is no native stateful track instrument slot.

## New behaviour

Request an additive `Track::native_instrument() -> Option<&NativeInstrumentSlot>`
and immutable builder `Track::with_native_instrument(self, Option<NativeInstrumentSlot>) -> Self`.
Slot = `{ id: DeviceId, enabled: bool, patch_json: String }` (Forge v1 only;
128 KiB patch). Validate globally unique device IDs; no simultaneous hosted
instrument or master placement. Retain id on edits, allocate fresh on duplicate.
Provide undoable set/remove through the edit layer. Core holds opaque state;
plan compiler validates and resolves the registry off-thread. Source feeds track
inserts, contributes latency and moves compatible state at swap.

## Affected crates and tasks

Integrator: core, persist, module roots, engine plan/render. DSP V1–7, engine
V8, CLI V9, editor V10, M lane, freeze/print, catalog and app document edits.

## Compatibility impact

No migration (R-FILE-04). Persist **only** via CR-002 track extension
`org.rizzdaw.forge` = `{version:1,id,enabled,patch}`; patch is embedded JSON.
Lift known valid data into the slot and remove only its consumed extension on
decode; merge back on save. Default absent, skip missing slot, preserve unknown
or malformed payloads opaque and inactive, forbid overwrite by implicit edits.
Use the [single backing clip representation](../forge-design.md#one-compatibility-print-per-forge-track-v8v9):
its `org.rizzdaw.forge-score` v1 holds up to 256 original clip records (1 MiB
total) and renderKey; the verified WAV includes overlapping notes and shared
release tails. Invalidate on all upstream instrument edits, including automation,
macros and modulators. Validate nested IDs, retain referenced media, remap IDs
on duplication. Never publish `org.rizzdaw.pattern` on the wrapper. Unknown
score versions also disable live replacement and remain opaque. No new enum variant
in legacy device lists. Check struct constructors and serde equality tests.

## Checks to rerun

`./scripts/check.ps1`, core edit/undo and duplicate-ID tests, DSP tests,
`cargo test --locked -p rizz-persist --features fault-injection`, old/new reader
round trips (including future versions), CLI plan/apply/reopen, J1 range,
`cargo test --locked -p rizz-engine --test rt_safety --test routing_time --test transport`,
plan-swap continuity, latency and unchanged Inspire goldens.

## Status

Draft 2026-12-14; integrator approval pending.
