# 0.9.1 final RC4 verifier invocation template

Publication remains on HOLD. This file is the Release Engineering invocation contract for the exact final combined RC4 candidate. There is currently **no acceptable final candidate**: observed combined source `7d8cb2f991aa178436334d2e64a0b902f4e5b7e7` / tree `3b6b4adfd8d4f8975baac1274cfccbfacc5f6531` is rejected before packaging/final acceptance for unbounded Welcome recovery-card/bottom-strip overlap, corrective successor `0419f27bed343144aa083aaf69d6e5cfc160cbae` / tree `db6e6ad37fefac63311c2f80d2498fff6bc0f042` is rejected before final packaging/transfer acceptance because its cap-only design can collapse recovery to an unusable clipped sliver and it carries committed throwaway probe instrumentation, and test-only descendant `0b602facfc7cc86e0bc7fb0724dc89d666761d3b` / tree `b13ee390ba7a0a4dcd59b8cd082075d7cf2f4f16` is rejected because it preserves the same product shape. Await a redesigned corrective successor over the accepted input chain, then replace every remaining `<...>` placeholder with the integrator's exact artifact/transfer value. Do not reuse evaluation/probe evidence or rejected `7d8cb2f9`/`0419f27b`/`0b602fac` evidence as final-candidate evidence.

## Required inputs

- exact final commit: `<FINAL_COMMIT>` (full 40 lowercase hex)
- exact final tree: `<FINAL_TREE>` (full 40 lowercase hex)
- exact final ZIP: `<FINAL_ZIP>` and externally measured `<FINAL_ZIP_SHA256>` / byte count
- exact extracted trusted package root: `<EXTRACTED_ROOT>`
- matching source checkout at `<FINAL_COMMIT>`: `<SOURCE_ROOT>`
- Windows integrator composition manifest: `<COMPOSITION_MANIFEST>`
- frozen three-event sender log: `<PRIVATE_SENDER_LOG>`; receiver log: `<PRIVATE_RECEIPT_JSON>`; independently declared verification scope: `<DECLARED_VERIFICATION_SCOPE>`; approved private route: `<APPROVED_PRIVATE_ROUTE>`
- accepted usability input: `f92979da49343cd9c739439d4b2fa7e89d178b4a` unless owner explicitly accepts a later successor
- currently accepted template-location input/tree: `8cd1af7040e671a802582be50a733aaf2be85d4e` / `8cd9f861c55ae9e2667fac20f4e3eba49dfaa607` unless owner accepts a later successor; retained base `dbef78e2648715077db70e86d5e25525b2e9f67b` remains part of input accounting
- revision-scoped inventories: `<ROOT_INVENTORY>`, `<RUNE_INVENTORY>`, `<GIT_SOURCE_REVIEW>`
- released 0.9.0 CLI: `<OLD_CLI>` and upgrade fixture `<UPGRADE_PROJECT>`
- packaging variant, expected `release` unless integrator/owner declares otherwise

## 1. Template-location successor evidence

Run before final composition acceptance if the template input is a successor over `dbef78e2`:

```bash
python3 -B docs/handoff/check_template_location_successor.py \
  <TEMPLATE_SUCCESSOR_EVIDENCE_JSON> \
  --repo-root <SOURCE_ROOT> \
  --portable-compile \
  --json <OUT>/template-location-successor.json
```

Required physical rows are real Ctrl+N from Welcome with absent/existing/obstructed project home, install-pointed MRU, cancel/no writes to install, sibling project/take location, ordinary Save As, retained in-place-save regression, non-overlapping bounded Welcome refusal layout at 1280x800 and 1024x640 logical, and clean Studio footer refusal layout.

## 2. Welcome recovery/bottom-strip successor evidence

Run against the structured producer/QA evidence for the redesigned corrective successor over rejected `7d8cb2f9`/`0419f27b`/`0b602fac`:

```bash
python3 -B docs/handoff/check_welcome_recovery_successor.py \
  <WELCOME_RECOVERY_SUCCESSOR_EVIDENCE_JSON> \
  --json <OUT>/welcome-recovery-successor.json
```

Required coverage is the exact 20-row physical matrix from PR #2 comment `7853267005`: 1024x640 logical at in-app 100%/125%/150% with 1 and 4+ rows, with and without notice; 1280x800 at 100%/125% with 1 and 4+ rows, with and without notice. Every row must show no overlap and visible Recover/dismiss actions; every 4+ row must prove reachability. Geometry regression coverage must include a passing bottom-strip regression test (for example `recovery_card_never_crosses_bottom_strip` or the implementor-named `recovery_card_never_crosses_the_strip_at_any_zoom`) across the required counts, notice states, compact heights and scales. At least one runtime row must click `Recover` and prove newest-autosave restore while leaving the original unchanged.

## 3. Source composition and overlay witness

```bash
python3 -B docs/handoff/check_composition_manifest.py \
  <COMPOSITION_MANIFEST> \
  --repo-root <SOURCE_ROOT> \
  --expect-candidate-revision <FINAL_COMMIT> \
  --expect-candidate-tree <FINAL_TREE> \
  --expect-artifact-sha256 <FINAL_ZIP_SHA256> \
  --expect-artifact-bytes <FINAL_ZIP_BYTES> \
  --expected-usability-input f92979da49343cd9c739439d4b2fa7e89d178b4a \
  --expected-template-location-input 8cd1af7040e671a802582be50a733aaf2be85d4e \
  --expected-template-location-tree 8cd9f861c55ae9e2667fac20f4e3eba49dfaa607 \
  --expected-device-memory-input 36107ba33b7e951001ed7ed9beaadc98f4b5d6d3 \
  --expected-device-memory-tree b2fc5196e8254eb93bf22278658a84febe1ee598 \
  --expected-menu-hint-input 4c64746d148d4c53938509aa19226f5394ba756c \
  --expected-menu-hint-tree e442fe27362400b12a24d6fe49dea1a48f9453a9 \
  --expected-overlay-checker-revision <SUCCESSOR_AWARE_OVERLAY_CHECKER_REVISION> \
  --json <OUT>/composition-manifest.json

python3 -B docs/handoff/check_composition_source.py \
  --repo-root <SOURCE_ROOT> \
  --candidate-revision <FINAL_COMMIT> \
  --expected-usability-input f92979da49343cd9c739439d4b2fa7e89d178b4a \
  --expected-template-location-input 8cd1af7040e671a802582be50a733aaf2be85d4e \
  --expected-device-memory-input 36107ba33b7e951001ed7ed9beaadc98f4b5d6d3 \
  --expected-menu-hint-input 4c64746d148d4c53938509aa19226f5394ba756c \
  --json <OUT>/composition-source.json

python3 -B <CHECK_091_OVERLAY_PY> \
  <FINAL_COMMIT> <FINAL_TREE> --r4-inputs \
  --location-successor 8cd1af7040e671a802582be50a733aaf2be85d4e 8cd9f861c55ae9e2667fac20f4e3eba49dfaa607 \
  --device-memory 36107ba33b7e951001ed7ed9beaadc98f4b5d6d3 b2fc5196e8254eb93bf22278658a84febe1ee598 \
  --menu-hints 4c64746d148d4c53938509aa19226f5394ba756c e442fe27362400b12a24d6fe49dea1a48f9453a9 \
  > <OUT>/overlay-witness.json
```

`<CHECK_091_OVERLAY_PY>` currently starts from exact `23ca8cd44ab9edddb1097e459dcffd70b8cd0532` / tree `475f8840e48f8d8b784b0d962c97d470b912bee7`, but that revision predates accepted successor `8cd1af70`, rejects its narrow extra `art.rs`/`session.rs` deltas and hard-codes rejected device-memory identity. Linux must publish a successor-aware overlay revision that explicitly admits the reviewed `a7659e78 -> 8cd1af70` four-file delta while retaining all prior input/ancestor controls; the final invocation must pin that newer exact revision/tree once published through `<SUCCESSOR_AWARE_OVERLAY_CHECKER_REVISION>`, and `check_composition_manifest.py` rejects stale `23ca8cd4`/`c7baa239`/`459c0d22`/`6e0dcf74` witnesses for successor scope. Historical `c7baa239` does not cover the location-successor effect, `459c0d22` does not bind both afternoon respin surfaces, and `6e0dcf74` does not bind menu-hints. Current final scope binds menu-hint input `4c64746d148d4c53938509aa19226f5394ba756c` / tree `e442fe27362400b12a24d6fe49dea1a48f9453a9` unless the owner accepts a later successor reflected in a newer overlay. Do not use rejected device-memory `8c81d2f6` or `c598ce86` as a final input: in exact `23ca8cd4` `8c81d2f6` is diagnostic-only and always fails admission, and `c598ce86` is non-admissible for the confirmed no-memory/name-only/clippy defects. The scoped-accepted device-memory input is `36107ba33b7e951001ed7ed9beaadc98f4b5d6d3` / tree `b2fc5196e8254eb93bf22278658a84febe1ee598`, but the overlay must still be refreshed to model its explicit manual `session.rs`/`settings.rs` union before final use. `check_composition_source.py` rejects the known `c598ce86` defect shapes without mandating one exact implementation shape: no-memory Retry must not fall through to silent `None` semantics, plain-default classification must not omit `device_name`, and name-only memory must not hit an ID-only early return before valid-name re-anchoring. When usability R4 and the template successor are combined, it also requires notice-aware recovery-layout geometry, rejects the hard compact-column lower bound that exact-artifact QA showed colliding with the bottom strip in `8acc39c5`, and rejects the exact `7d8cb2f9` recovery-card defect shape where the card height is purely content-derived and detached from `strip_y`. Exact candidate `7d8cb2f9` is rejected before packaging/final acceptance; do not package it or consume transfer slots. The witness must report all required input ancestors true and zero mismatches for the corrective successor only.

## 4. Raw archive and deterministic repack

Before extraction, validate raw archive member names and payload identity through the consolidated verifier below. For the producer/repack comparison:

```bash
python3 -B scripts/zip_package.py <EXTRACTED_ROOT> <OUT>/repack.zip
sha256sum <FINAL_ZIP> <OUT>/repack.zip
cmp <FINAL_ZIP> <OUT>/repack.zip
```

Acceptance requires byte-for-byte equality. `scripts/zip_package.py` must be the exact source-controlled producer revision recorded in the composition manifest; do not use manual `Compress-Archive`. RE's exact R4 probe found Python's host-dependent ZIP `create_system` metadata is the sole Linux/Windows repack difference; see `docs/evidence/091-r4-repack-portability-probe.json` and integrator-owned hardening request `docs/changes/CR-draft-zip-portable-repack.md`. Do not waive final `cmp`; either run producer/repack on matching supported hosts or apply the reviewed portability hardening before cross-host comparison.

## 5. Exact artifact transfer evidence

Use the fully pinned recipient-bound checker; substitute the final artifact identity and actual receiver/witness values:

```bash
python3 -B docs/handoff/check_artifact_transfer.py <TRANSFER_EVIDENCE_JSON> \
  --expected-sha256 <FINAL_ZIP_SHA256> \
  --expected-bytes <FINAL_ZIP_BYTES> \
  --expected-receiver <RECEIVER_SESSION_ID> \
  --expected-source-revision <FINAL_COMMIT> \
  --expected-source-tree <FINAL_TREE> \
  --expected-sender-role windows-integrator \
  --expected-transfer-owner-role release-engineering \
  --expected-receiver-role windows-verification \
  --expected-receipt-witness '<RECEIVER_WITNESS_IDENTITY>' \
  --json <OUT>/artifact-transfer-check.json
```

Also require the complete ordered receiver log against the actual local final ZIP bytes. This binds receiver, actual content, expected source revision/tree/byte count/SHA-256, frozen three-event sender log, declared matrix scope, approved private route and all eight receipt stages through ACCEPTED:

```bash
python3 -B docs/handoff/check_private_receipt.py <PRIVATE_RECEIPT_JSON> \
  --local <FINAL_ZIP> \
  --sender-log <PRIVATE_SENDER_LOG> \
  --expected-scope '<DECLARED_VERIFICATION_SCOPE>' \
  --expected-mechanism '<APPROVED_PRIVATE_ROUTE>' \
  --expected-receiver '<EXPECTED_RECEIVER>' \
  --expected-revision <FINAL_COMMIT> \
  --expected-tree <FINAL_TREE> \
  --expected-sha256 <FINAL_ZIP_SHA256> \
  --expected-bytes <FINAL_ZIP_BYTES> \
  --require-complete
```

## 6. Consolidated final artifact verification

Use Python 3.12+ because smoke/compatibility execute packaged CLIs:

```bash
python3 -B docs/handoff/verify_release_candidate.py \
  <EXTRACTED_ROOT> \
  --zip <FINAL_ZIP> \
  --output-dir <EMPTY_VERIFIER_OUT> \
  --release-version 0.9.1 \
  --source-revision <FINAL_COMMIT> \
  --source-root <SOURCE_ROOT> \
  --run-smoke \
  --old-cli <OLD_CLI> \
  --upgrade-project <UPGRADE_PROJECT> \
  --strict-warnings \
  --expected-zip-sha256 <FINAL_ZIP_SHA256> \
  --readme-variant release \
  --root-inventory <ROOT_INVENTORY> \
  --rune-inventory <RUNE_INVENTORY> \
  --git-source-review <GIT_SOURCE_REVIEW> \
  --composition-manifest <COMPOSITION_MANIFEST> \
  --expected-usability-input f92979da49343cd9c739439d4b2fa7e89d178b4a \
  --expected-template-location-input 8cd1af7040e671a802582be50a733aaf2be85d4e \
  --expected-template-location-tree 8cd9f861c55ae9e2667fac20f4e3eba49dfaa607 \
  --expected-device-memory-input 36107ba33b7e951001ed7ed9beaadc98f4b5d6d3 \
  --expected-device-memory-tree b2fc5196e8254eb93bf22278658a84febe1ee598 \
  --expected-menu-hint-input 4c64746d148d4c53938509aa19226f5394ba756c \
  --expected-menu-hint-tree e442fe27362400b12a24d6fe49dea1a48f9453a9 \
  --require-complete
```

Acceptance requires `verify_release_candidate: passed` with zero failed and zero incomplete skipped steps. This covers archive integrity/layout, manifests/checksums, notices, version/assets/README provenance, dependency inventories, composition manifest/source validation, smoke, compatibility and upgrade/rollback. It does not close native Windows interactive, physical hardware, real-GPU, signing or owner authorization gates.

## 7. Remaining native/interactive combined-gate rows

Windows QA/integrator must separately execute on the exact final artifact/source:

- exact 7190-second mtime accounting;
- keyboard navigation/activation and scaled capture evidence beyond scale 1.0;
- worker/session invalidation evidence;
- rapid close/menu Quit coverage;
- affected focused regressions;
- final source gate/fault injection;
- real-GPU, mixed-DPI, physical audio/MIDI and rollback-limitation evidence.

No publication or tag is authorized by this template.
