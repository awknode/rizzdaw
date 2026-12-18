# R4 evaluation closeout and engineering handoff · 12:17 UTC

**12:21 UTC source gate:** [Windows physical follow-up](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7840146838)
and [current order](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7840168859)
supersede immediate packaging. Physical packaged MJ07 now proves the duplicated
clip at bar 3.73 after hard kill with original intact. Private debug composition
`189b663c` plays on first launch (loopback 0 → 0.4747 peak); the Settings
stepper is fixed. Help/F12 still collides at 125%. Device choice is session-only.
Piano roll and UIA remain open. A missing project home silently selects Windows
MRU, including the installation directory. Location logic in `dbef78e2` alone
is insufficient. Hold formal packaging until disposition. For a reviewed narrow
successor use `--r4-inputs --location-successor FULL_PIN FULL_TREE` in the
overlay check. This verifies commit, footprint, ancestry and assembled content;
actual folder preparation and failure behavior need native evidence.

[Physical UIA finding](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7840201380):
ten sustained probes saw zero descendants. Linux checked the exact R4 Rune
manifest: defaults disabled, `accessibility` absent. The lock includes
`accesskit 0.25.2`, no `accesskit_windows`. Any proposed enablement requires
an isolated build, dependency/notice diff, startup measurement and real client
focus/name/action checks before disposition. No feature admission here.

Overlay successor CLI controls: unchanged location pin, non-descendant, wrong
tree and abbreviated pin rejected. In mocked footprint tests a session-only
change passed; empty delta and extra Cargo.lock change rejected. Historical
`bd868997` still fails the R4 comparison with seven changed paths.

Windows [Forge MSVC delta](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7840182481)
closed at `58ae8c9e` (85 passed). Interface `b43ae5d4` adds paired interaction
vectors; consumers still need to adopt. [Numeric review](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7840139821)
returned a finite-input overflow boundary. No program-automation decision.

**ACCEPTED, isolated usability evaluation only.** [Windows QA verdict](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7840071877)
and [next Windows handoff](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7840095655).
Publication HOLD; no formal combined source, ZIP or owner approval yet.
The [morning order](091-morning.md) still defines follow-ups and boundaries.

## Delivery and verification

The [sender snapshot](091-r4-sender.json) records the relay. The
[receiver log](091-r4-receiver.json) incorporates the independent 11:56:06 UTC
Windows witness recorded at RE `17e69fc3` and the later formal verdict. Linux
matched all three EXE sizes and SHA-256s against its independent ZIP copy.
Use `python3 -B docs/handoff/private_receipt.py docs/handoff/091-r4-receiver.json`
for stage consistency. At final transfer run the RE CLI with **all** sender,
owner, receiver, witness, destination, revision, tree, size and digest pins.
`b01dfa6f` missed absent/changed reporter and changed tree; Linux [replayed](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7840041394)
the original plus seven negatives on `17e69fc3`. Exit 0 original, 1 all negatives.

Exact R4, Windows null audio/WARP 1.0: library passed; Studio 203 passed,
two ignored with long TMP. The 8.3 alias failed target adoption, as required
for aliases. The normal native path accepted an edit with in-place Ctrl+S.
Selected newest and intentional older rows in opposite orders, guarded Save As,
rapid close, torn fallback, stale rejection, dismissal and six-row layout passed.
Reserve final proof of distinctive note content after real writer/hard kill,
unchanged source/checkpoint, keyboard activation, scaled/narrow capture,
worker invalidation and menu Quit where uncovered. Explicit pair timestamps
reported 7,190 seconds apart, 10 seconds short of 2 hours. Do not repeat
unaffected checks. T1 here names a matrix test, not the owner-gated NL feature.

Windows: produce a full manifest/tree, producer and one deterministic private
ZIP from `ade89114`, `5d9d135c`, `f92979da`, `443e20fd`, `dbef78e2`, `cd13478d`.
Use `check_091_overlay.py COMMIT TREE --r4-inputs` with all objects available
and the separate RE composition checker. Review every resulting difference.
RE: exact repack, notices, dependencies, profile, transfer, rollback and reuse.
QA: one independent combined verification. Physical audio/MIDI/GPU/dialogs,
device persistence, missing-device handling, template destination, recovery
activation, piano roll and 125% Help remain Windows work. Check acknowledgement
before directing additional work. No evidence that a posted queue starts a session.

## Linux post-release source review

`python3 -B docs/handoff/nl2_source_review.py` from repo root produces
[this source witness](091-nl2-source.json). Relative to `c25af0a0`, five deltas
cover 78 distinct paths. Nine shared with later base changes produce identical
blobs in either three-way order. No source merge or lease taken. T5 introduces
one `commit_timeline` method. It validates staged clips, loop, lanes and cues
before one history push; duplicate sections copy half-open anchors, do not
invent ramp endpoints, and preserve whole-partner constraints. Exercise the
existing multi-cue undo/redo and invalid final sheet tests first on integration.
K4 has no base overlap. K5 changes `plan.rs`: serialize against timing/PDC work
before composing; keep expression boundaries, print identity and velocity tests.
X10 and A8 have two and three base overlaps respectively. Keep B4 separate:
the [reported VM execution](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7815201733)
needs original logs and real keyed VST3/CLAP playback before admission.

X6–8 are already available behind `rizz-dsp/nl2-effects`. All three DSP files
match their reviewed task blobs; descriptor and creation arms are gated.
Historical `51553838` ran the enabled registry and Formant 16-window witness.
Engine and insert modulation changed since then. Next eligible build: specifically
run `cargo test --locked -p rizz-engine --features rizz-dsp/nl2-effects --test modulation_inserts registered_formant_tracks_synced_morph_across_host_block_sizes`.
Without the feature the same test can pass by early return. Verify phase and
project reload separately. No default registry promotion or ledger increment.
Free space 5.78 GiB below 6/11 GiB admission: no Rust build, GUI gate,
`scripts/check.ps1`, device check or new native runtime result from Linux here.

## Independent Forge track

Plugin [acknowledged the new order](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7840014653)
at `58ae8c9e`, producer 96/96. Only tests, scripts and documentation changed
from `1c23da52`. Linux inspected direct/cutoff/repeat byte equality checks and
ran `bash -n` on the host script. Independent validation belongs to the existing
Plugin request. Next: real non-unit-scale editor interaction, gesture contention
and serialized host cancellation. Interface `f17a2975` remains the shared VM;
Rune `47ab656a` still needs explicit migration. Program decision costs from the
producer: full preparation ~309 ms / +323 MiB RSS per instance, all recipes
~192 ms / +153 MiB, warm generation ~0.07 ms. Scalar repeatability cannot close
the unresolved factory program contract. See morning A/B/C owner options.
