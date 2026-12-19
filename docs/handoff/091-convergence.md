# 0.9.1 private RC — one acceptance contract (C1)

**Publication HOLD. C1 composition frozen.** [#2](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091)
records agreement and current assignments. RE reconciled Windows QA's package
and cloud-VM acceptance and accepted the corrected scripted P2 evidence.
Owner ratification of the 22 pinned Rune packages is recorded below.

**0.9.1 release notes — display requirements:** Recommended minimum display
resolution: **1920×1080** for standalone RizzDAW. Smaller or heavily scaled
workspaces may require scrolling or collapsed panels. See [SPEC §6.5](../SPEC.md#65-visual-quality-acceptance-rubric-evidence-via-egui_kittest-snapshots-and-manual-review).
Use this wording in release notes outside the frozen ZIP.

## Included software and evidence reuse

Rune Studio primary, existing egui fallback, CLI, assets, demos and notices.
Preserve RC3 editing, transport, guarded in-place save, explicit Save As,
concurrent-writer and recovery protections. Include the following exact inputs
and a reviewed Welcome recovery surface only. Receipt IDs below are on PR #2.

|Exact source or artifact|Satisfied scope / evidence|Dependency change and reuse decision|
|---|---|---|
|RC3 `ade891149c697030cdfde09803f814e01df3aea9`|Baseline native gates, fault injection, upgrade/rollback|Keep history and unaffected owner traversal, docking, export and Save As evidence. Changed combined executable/package requires final gates below.|
|Packaging `5d9d135c8208e25f34d82620c402f4c2a929adff`|Corrected POSIX packaging and branch-independent README; replacement B958C2C7… only|Retain exact template/producer and approved BSL decisions. Different payload: redo inventory, notices, raw ZIP, provenance, repack and rollback. Original D3CBAE9A… rejected.|
|R4 `f92979da49343cd9c739439d4b2fa7e89d178b4a`, ZIP SHA-256 `a66f8393026a053ab5e6ffc5fe051f61c05c8b1ee43a51737d2626ddc7bbc978`|7840071877 isolated acceptance, MJ07 recovery, MJ04 saved notes 7841913393|Retain selector, persistence, alias and piano-roll evidence. Welcome interaction changed: redo combined operability and restoration. No R4 redelivery.|
|Location `dbef78e2648715077db70e86d5e25525b2e9f67b` → `8cd1af7040e671a802582be50a733aaf2be85d4e`|7849582544 / 7849897555: project home, New-only creation/refusal, cancel, install protection, save controls and portable compile|Keep isolated pass; recheck affected Welcome notification, real redirected/long-path dialogs and combined source.|
|Zoom `cd13478def4e20f13527809556d20b49c7e7984e` → Help `4c64746d148d4c53938509aa19226f5394ba756c`|7849046463 / 7849209902: 47/60/72px gaps at 100/125/150% app zoom, keyboard and pointer|Unchanged menu behavior: reuse. OS DPI and combined recovery scaling remain.|
|Audio default `443e20fd214403cba4f31fed530755ca6edb4dae` → memory `36107ba33b7e951001ed7ed9beaadc98f4b5d6d3`|7852325480 / 7852835127: restart intent, silence, project transitions, missing output and Retry; union tests|Reuse isolated coverage. Verify combined settings/session effects and real endpoints. VM/null output cannot prove audibility.|
|`7d8cb2f991aa178436334d2e64a0b902f4e5b7e7`, `0419f27bed343144aa083aaf69d6e5cfc160cbae`, `0b602facfc7cc86e0bc7fb0724dc89d666761d3b`|Rejected: overlap, unusable cap/probe, then test-only change (7853186352, 7854534198, 7854654852, 7854662508)|Ancestry and failure evidence only. Keep probe removal. No ZIP or repeat verification of these heads.|
|`d016680d` → `251cba2f`|[Native parent rehearsal](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7857476140): compact layout, focus, Enter, guarded Save and original integrity passed; Space failed.|Retain unaffected rows. VM client 1584×1120 does not establish primary desktop behavior. Validate the capture path on the successor.|
|`9f932476`|[Outside admitted scope](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7857631093): expands transport exemption to all Welcome states. Two overlay mismatches, 37/38 source checks.|[Producer captures](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7857705323) and improved tests are supplementary. Keep the geometry evidence; the binary digest and Space results belong to that revision alone.|

## A. Before packaging — one development rehearsal

The following replaces the manual 20-row rubric (7853267005, 7854530426).
Record physical pixels, OS DPI, pre-zoom logical client size, app zoom and actual
layout size separately. Use representative client sizes, not exact window borders.

| Scenario | Target before app zoom | App zoom | Offers / notice | Proof |
|---|---|---|---|---|
| P1 | 1920×1080 or larger | 100% | 4+ / yes | Full interaction, including actual Recover and restoration |
| P2 | Primary desktop, prefer 2560×1440 | 100% | 1 long title / no | Readable controls, clear dismiss target, focus return |
| C | 1600×900 | 100% | 1 / yes | Essential actions and notice |
| K | 1280×720 or 1366×768 | 100% | 4+ / no | Readable actions and navigation to last offer |
| E | 1024×640 | 150% | 4+ / yes | Reach Recover and dismiss by reasonable navigation or scrolling (~683×427 layout) |

- [x] **Windows Integrator — development rehearsal**: [producer receipt](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7858456666)
  on detached `251cba2f`, `cargo check --locked --bin studio` and `cargo build
  --release --bin studio`. Producer reports 63,139,840 bytes, SHA-256
  `cee481ae443680ffec6d6102d7058d209ba9beeb5b1e296fe83819fd0ea63dc1`.
  P1 clicked the newest offer, restoring 131 BPM over a byte-unchanged 121 BPM
  original. Guarded Ctrl+S preserved originals; sibling Save As is covered by
  `recovered_session_saves_as_sibling_and_survives_rapid_close`. Geometry sweep
  includes 0/1/2/4/8 offers, both notice states and both zoom-scaled dimensions.
- [x] **Windows Verification — focused activation**: [QA `251cba2f`](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7857781152)
  reports 7/7 live checks and 24/24 Welcome tests on its own MSVC development
  executable (63,165,440 bytes, SHA-256
  `8af6d274f500b180b8adb3965b201927c4e990f53dcb933045c982840af1a06e`).
  Space restored rows 0 and 1 at 181 and 95 BPM with unchanged originals;
  dismissal preserved four checkpoints and returned focus. No playback leak,
  normal Studio transport, modified keys inert. Keep the capture-route, single
  offer, padding and ordering test improvements on the excluded descendants
  as [supplementary work](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7857802852).
- [x] **Windows Verification — cloud scope**: [QA control](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7857841269)
  accepted the combined parent and focused evidence within the 1600×1200,
  96 DPI, WARP, no-physical-endpoint limit. Retain compact and interaction
  results with their actual dimensions. Primary desktop and hardware remain open.
- [x] **Linux — combined rehearsal evidence**: [decision](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7858481578).
  Replayed the pinned `bb059728` validator against the producer's posted JSON:
  8/8, replacing the earlier 5/8 diagnostic. Checked both layout dimensions
  against logical client and app zoom for each row. Producer reports a 2560×1600
  display at 125%, headless capture with DPI compensation, P1/P2 at 1920×1080
  logical and E at 682.67×426.67 after zoom, with wheel and Tab navigation.
  [Producer clarification §1](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7858879280)
  records `proof251c/rows.json` and the actual six-test command `cargo test
  --bin studio recovery_modal`. This corrects the narrative; the embedded
  JSON still lists the one-test filter. Linux replayed the posted update (8/8);
  independent QA covered live interaction within its VM limits. Native primary
  desktop/DPI on the final bytes remains in B. No repeat extreme sweep for
  unrelated changes.
- [x] **Linux**: [reviewed source](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7857543298)
  at the pins below: 2,545 entries, all ten ancestors, three reviewed manual
  unions, zero mismatches. Ran `python3 -B -m unittest discover -s docs/handoff
  -p test_afternoon_overlay.py -v` (2 tests passed), then the exact command below.
  Audited [RE `3afee5bc`](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7857538699):
  all four file lengths and SHA-256 values matched, including the single
  `cargo check --locked --bin studio` log from `experimental/rune` (RE exit 0).
  Linux independently replayed `check_composition_source.py` with the pinned
  inputs: 38/38 on `251cba2f`; negative control `d016680d` failed only the Space
  guard. The old `a2ff112f` mismatch is superseded by `69f23874` below.
- [x] **RE tooling**: [rebinding](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7857739633)
  through `70116a9ec34626a031178ffd6532f4e627923798`. Linux compared both overlay
  reports byte-for-byte with RE (admitted source and excluded tip), checked the
  four pin groups in the manifest template, and replayed `python3 -B
  test_welcome_recovery_successor.py` (34 passed) and `python3 -B
  test_composition_manifest.py` (44 passed at `7425728d`, scripts unchanged).
- [x] **RE external pins**: Linux replayed 36 Welcome fixtures at `bb059728`.
  The CLI with both expected pins accepted synthetic `251cba2f` evidence,
  rejected `9f932476` and `fadfa7ee` substitutions and refused a lone pin.
- [x] **RE runtime**: [concurrence `d917d486`](https://github.com/mojomast/rizzdaw/blob/d917d486fe5af91d120bc02bdc929d09de3d94ed/docs/evidence/091-rehearsal-251cba-re-source-concurrence.json).
  RE independently measured the producer executable, inspected the six-test log
  and four captures, and passed 8/8 with both external pins. `rows.json` is
  interaction metadata; dimensions come from the v3 rows. Linux compared the
  exact overlay, 38 source checks and 8 runtime checks with RE, all matching.
  [Proceed once](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859029124)
  with private production from this detached source.

RE's six referenced evidence SHA-256 digests reproduce directly for four reports
and with Windows CRLF for the two original JSON inputs. For `git show d917d486:docs/evidence/…`
the LF digests are:

| File | SHA-256 (Git LF) | SHA-256 (original CRLF) |
|---|---|---|
| `091-rehearsal-251cba-producer-v3-evidence.json` | `5797f6f1d80666dd27646a5ba4922fb9882eb1d3effc17bec4c8dc978a192dc3` | `e51a70a1898953d6aadb835a374b2ecb7378c1eed20a28e76abcad8498435aae` |
| `091-rehearsal-251cba-preartifact-composition-manifest.json` | `94cef1a9bf899955155e03aabcb593439420b7a9d5f000e90dec03220ca35fd1` | `6b3a47f4ac26b544bb306148da8f20b233b7ecd350467c4e4bb5c139a253cfae` |

Always hash ZIP and executable bytes exactly as received.

Use checker `69f2387435b2b0c764256d812196d655132ec087`, tree
`32480559592ff84c92ef9e467b5648cffcf70f4d`, from the handoff branch, run in
the source repository. Supply reviewed pins separately from candidate identity:

```sh
REVIEWED_COMMIT=251cba2fcef174b59c52d2cba01e2ea59245409e
REVIEWED_TREE=1e81d53f5ae4398d7b81d581a60cf6c8e9cc7b44
REVIEWED_WELCOME_BLOB=a0ab6b3b1ecb77cdc818f4c6d2e0a299f0ef58ef
python3 -B "$CHECKER" "$COMMIT" "$TREE" --r4-inputs \
  --location-successor 8cd1af7040e671a802582be50a733aaf2be85d4e 8cd9f861c55ae9e2667fac20f4e3eba49dfaa607 \
  --device-memory 36107ba33b7e951001ed7ed9beaadc98f4b5d6d3 b2fc5196e8254eb93bf22278658a84febe1ee598 \
  --menu-hints 4c64746d148d4c53938509aa19226f5394ba756c e442fe27362400b12a24d6fe49dea1a48f9453a9 \
  --welcome-successor "$REVIEWED_COMMIT" "$REVIEWED_TREE" "$REVIEWED_WELCOME_BLOB"
```

All ancestors true, zero mismatches. Reviewed `25c230bd` session/settings test
unions and packaging effects retained. The [Space interception finding](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7857355886)
requires [one reviewed exception](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7857369566):
`experimental/rune/src/bin/studio.rs` (`cea568419f8a4470cc833ae913b558ad2909cefb`)
exempts visible recovery offers from global transport capture. Verify actual Space activation of focused Recover and
dismiss, no transport leakage, and normal transport outside recovery. Retain
applicable layout and Enter evidence. Any other path or blob change requires
explicit delta review and corresponding witness update before use.

## B. One exact private candidate

- [x] **Windows Integrator — source freeze**: [producer report](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7858879280)
  identifies the detached reviewed commit/tree above, `composition-manifest-251c.json`
  and 35/37 preliminary manifest checks. Linux replayed the full source pins
  with `d917d486:docs/handoff/check_composition_manifest.py`; all 37 outcomes
  matched RE, including expected failures `artifact-identity` and
  `deterministic-repack` until actual artifact bytes are supplied.
  Linux confirmed `scripts/package.ps1` and `scripts/package-readme.md` match
  `5d9d135c`; `scripts/zip_package.py` at `251cba2f` is separately pinned to
  blob `497496c525354b1c9ab2c65b26d2dc377178c192`. Root/Rune lockfile blobs:
  `78275963e7cbd883975968ee426fa462456e3ab0` / `89a4306b176365eee94cecf001aec76a675df6e3`.
- [x] **Windows Integrator — ARTIFACT_HASHED**: [producer receipt](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859231545)
  for `rizzdaw-0.9.1-rc4-final-windows-x64.zip`, 88,154,251 bytes, SHA-256
  `f2958f1e81bb1ee81e73945a68ff31453131a59ec8a66ead8652f6e7aaed19e5`.
  Detached `251cba2f` as pinned above, variant `release`. Producer reports
  39/39 manifest checks, 517 entries and a byte-identical Windows repack.
  Packaged `studio.exe` is 63,125,504 bytes; keep the rehearsal builds separate.
- [x] **Linux — source inventory**: reconstructed 510 tracked copies using
  `git ls-tree -r --name-only` and `git cat-file --batch` on the frozen tree
  with the `scripts/package.ps1` selection rules. Rendered `READ-ME-FIRST.md`
  from the pinned template with `%cI`, revision, tree and `release`: 4,668 bytes,
  SHA-256 `a37edfe15456cabddadfdc62f86c7776e619c86d58937da8d847654ec5e5f820`.
  These 511 files total 66,125,912 bytes. SHA-256 of their UTF-8 lines
  `lowercase_sha256  relative/posix/path` (two spaces, sorted by path, LF after
  each) is `ee90d321436e5f9da9367a89ff5fbcddec87a22eb6d65f2f93acd148700e36b8`.
  A second pass via `git archive` matched all 511 source-derived sizes and
  digests. RE `d917d486:docs/handoff/check_package_readme.py` passed 10/10 on
  the local reconstruction. Add three executables, both notice files and
  `SHA256SUMS.txt` for 517 expected paths.
- [x] **Linux — final composition and inventory replay**: [RE `35b3b56c`](https://github.com/mojomast/rizzdaw/tree/35b3b56c4c11d1cee38c55f4299797aea4982b32/docs/evidence).
  Only `artifact` changed in the preliminary manifest. Ran `python3 -B
  docs/handoff/check_composition_manifest.py` with the [§3 arguments](https://github.com/mojomast/rizzdaw/blob/35b3b56c4c11d1cee38c55f4299797aea4982b32/docs/handoff/091-final-verifier-invocation.md#3-source-composition-and-overlay-witness),
  exact final manifest and external source/tree/ZIP digest/length above.
  All 39 results matched both producer and RE. Verified CRLF and Git LF hashes
  for manifest, producer report and inventory. All 517 names matched the source
  reconstruction; 511/511 source-derived byte counts and CRC32 values matched
  `091-final-rc4-zip-inventory.json`. Linux used the inventory; RE and QA
  independently measured the actual archive.
- [x] **Linux — [static preflight](https://github.com/mojomast/rizzdaw/blob/8fcc13d04ffc9467128009ee7b72ac904e129bf1/docs/evidence/091-final-rc4-re-static-preflight.json)**:
  verified the report digest and recomputed the payload digest from both RE
  manifests. All 517 paths, sizes and SHA-256 values agree (178,841,715 bytes;
  payload `7231149de92634c3f58ef92b5486b06f096fec35c6348298a05542ff6f12ff01`).
  All 511 source-derived files match the archive manifest by size and SHA-256.
  Replayed `check_release_inventories.py` with RE's three JSON inputs and the
  frozen lockfiles (22/22). Matched all 259 root and 252 Rune inventory rows
  by name, version, source and checksum against their respective lockfiles.
- [x] **Windows Integrator**: [integration approval](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859868218)
  for the [22 reviewed Windows packages](https://github.com/mojomast/rizzdaw/blob/8fcc13d04ffc9467128009ee7b72ac904e129bf1/docs/evidence/091-final-rc4-rune-git-source-review.md)
  pinned to `anomalyco/rune@be411453add75cc6c9fae62d627a54d7a4e9a8a3`.
  Linux matched the pin, 17 first-party MIT packages, five vendored licenses
  and five patch records against RE's review.
- [x] **Owner — [explicit ratification, 2026-12-19](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859965137)**:
  “I explicitly ratify the Integrator's approval of the 22 pinned Rune packages at anomalyco/rune@be411453add75cc6c9fae62d627a54d7a4e9a8a3, as documented in PR #2 comment 7859868218. Record this decision against the exact reviewed revision. Publication authorization remains separate.”
  Exact review input: Windows Rune inventory SHA-256
  `840f5a2b031a86d2e3355be4b8b7850d293f148a7b81f652c23d26785a6ae21c`.
  Linux checked [RE readiness](https://github.com/mojomast/rizzdaw/blob/8bf6aad56a4d1a8c5389ffe03b6bf1bab59ad69f/docs/handoff/091-readiness.json#L1166-L1174):
  `dep-rune-git-source-review` passed with both decision references and the
  exact revision. Cargo-deny passed separately in the native gate.
- [x] **Windows QA — control copy and preflight**: [QA control receipt](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859338216)
  reports matching bytes and SHA-256 before and after transfer to QA control
  storage. All 517 names unique, raw POSIX paths in producer traversal order,
  CRC check clean, 516/516 listed payload hashes and 25/25 notice checks passed.
  QA matched 508 copied docs/examples/scripts and both licenses against the
  detached source. Linux compared these totals (88 docs, 419 examples, one
  script), the three executable sizes, revision, tree and date with source and
  producer records. The Linux control repack differed; the independent Windows
  repack below reproduced the producer bytes.
- [x] **RE — private delivery and package checks**: [RE receipt](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7859392786)
  records matching hashes at origin and staging, 10/10 archive integrity,
  516/516 payload checksums, 517/517 inventory and independent byte-identical
  repack on Windows. Sender log frozen at `TRANSFER_INITIATED`; ZIP and log
  delivered to the designated Windows Verification session. Linux checked the
  [frozen sender log](https://github.com/mojomast/rizzdaw/blob/634de469273b40a2942c706f3cff3d8f92a8c9ab/docs/evidence/091-final-rc4-private-sender-log.json)
  SHA-256 `c04eb73d50ed016a914a1e6a1b218e3d1c69d6fd9601db0641e1256a44272306`
  and all three events. The pinned checker rejects that prefix alone under
  `--require-complete`.
- [x] **Windows Verification — [package and cloud-VM acceptance](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859506371)**:
  QA reports exclusive use of RE's canonical ZIP for extraction, repack and
  verification. The [overlapping QA-control copy](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859419769)
  was separately rehashed and matched. Raw audit: 517 matching central/local
  names, 516/516 payload hashes. Python 3.13.12 / zlib 1.3.1 reproduced the exact
  ZIP. Windows `verify_release_candidate.py --require-complete --strict-warnings
  --run-smoke` passed 16/16, including version, CLI smoke, 0.9.0 compatibility
  and `sample-v1.rizz` upgrade/rollback. Linux verified identical handoff Python
  scripts from `74476c2c` to `8fcc13d0` and matched reported CLI and Studio hash
  prefixes against the final archive manifest.
- [x] **Windows Verification — extracted Studio smoke**: QA reports `--null-audio`
  restores at 181 and 95 BPM on first and non-first Space, originals intact;
  dismissal preserves four checkpoints, transport stays stopped until Studio
  Space. Pointer recovery, guarded Ctrl+S, modified keys and compact 150% app
  zoom passed on the packaged executable.
- [x] **RE — [receipt reconciliation](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7859669545)**:
  11/11 at `d07a3f9c`. RE checked the canonical local bytes against the frozen
  sender log and [receiver record](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859532748):
  `local_match=true`, eight events, `ACCEPTED` for the assigned QA scope.
  BUILD_COMPLETE → ARTIFACT_HASHED → TRANSFER_INITIATED →
  AVAILABLE_TO_RECEIVER → RECEIVER_HASH_VERIFIED → VERIFICATION_CLAIMED →
  VERIFICATION_COMPLETE → ACCEPTED/REJECTED. Linux matched the forwarded JSON,
  frozen prefix and scope. `check_artifact_transfer.py` with the [§5 pins](https://github.com/mojomast/rizzdaw/blob/d07a3f9c916c5803f064df787853ca32c3e4ce75/docs/handoff/091-final-verifier-invocation.md#5-exact-artifact-transfer-evidence)
  passed 29/29 on a local view derived from RE's initiation and receiver logs
  using QA's report time (02:46:32 UTC). Linux reviewed records, not ZIP bytes.
- [x] **Linux — [Windows verifier audit](https://github.com/mojomast/rizzdaw/blob/d07a3f9c916c5803f064df787853ca32c3e4ce75/docs/evidence/091-final-rc4-re-receipt-reconciliation.json)**:
  reproduced CRLF and repository LF digests for all four QA evidence files.
  Verified 16 unique checks by name, all exit 0, no skips, matching external
  pins, repack size/digest and all three executable sizes and full SHA-256
  values against the archive manifest. Windows ran the four CLI-dependent steps
  unavailable on Linux. QA regenerated the inventories for the exact source.
- [x] **Windows Verification — [§7 source report](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7860078611)**:
  `251cba2f` MSVC 19.44.35230, Rust 1.100.1. `scripts/check.ps1` **exit 1**:
  1,452 passed, 25 ignored, five `rizz-ui` WARP pixel differences within the
  [owner-accepted software-renderer exception](https://github.com/mojomast/rizzdaw/blob/c98e0b66d404d7e3655d8d6d4249781e28d41c6d/docs/handoff/091-readiness.md#L120).
  Other steps including deny 0.22.3 passed. Separate locked persistence
  fault-injection 88/88; five focused Rune tests passed for stale chooser,
  vanished checkpoint, rapid close, recent-project persistence and dirty
  close/Save As. Preserve the failure status and require real GPU review.
  Linux inspected `studio/welcome.rs:71–98` and `studio/session.rs:242`:
  the worker owns copied paths, and only its originating Welcome state owns
  the join handle and collects results. Session replacement drops that state.
  This is source evidence for worker isolation, not a timed race test.
- [x] **Windows Verification — §7 runtime**: extracted CLI applied −3 dB to a
  sibling, validated/reopened it and exported 260,339 frames of stereo 48 kHz
  PCM24, zero clipped samples. Studio reopened the edit with null audio and
  restored a non-first offer by Tab/Space at 150% app zoom, 96 DPI. Linux
  matched source/tree, both executable identities, inherited Welcome blob,
  fault totals and WAV size arithmetic in the report. RE receives log hashes.
  Hands-on Studio editing and export remain in the musician session below.
- [x] **[QA control](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7860198305)**
  accepted §7 within cloud scope. [RE bound both receipts](https://github.com/mojomast/rizzdaw/blob/5c684a17f62f8964fb618fe7a92714f6bc1cd879/docs/evidence/091-final-rc4-qa-control-verdict.json)
  to the exact source, tree and original ZIP. Retain all results above.
- [x] **QA — [actual Quit and pair-order receipt](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7860279895)**:
  [QA control](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7860358043)
  and [RE](https://github.com/mojomast/rizzdaw/blob/241c75a5f97cac26ec90d7b70fb8e97025121990/docs/evidence/091-final-rc4-residual-pair-menu-quit-review.json)
  accepted cloud scope. Newest first in both recents orders, either row
  recoverable, originals unchanged. Actual File → Quit deferred while dirty;
  both prompt and Save As cancellation preserved edits. Save As produced a
  CLI-valid 9,345-byte sibling, then Studio exited 0. Linux matched both
  executable hashes against RE and checked the reported timestamp pairs.
- [x] **QA — [combined supplement](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7860997493)**:
  [QA control](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7861027789) accepted
  extracted C1 on cloud Windows with null audio. Checkpoints 7,500 − 60 = 7,440 s
  apart → recover newest → dirty edit → actual File/Quit → Save As → CLI-valid
  9,345-byte sibling first in disk recents, exit 0, all four input hashes intact.
  This closes the supplemental ≥7,200 s pair only. Earlier 3,540 s pairs and
  §7 single age are separate observations.
- [ ] **Windows Integrator — physical 125%**: [producer evidence](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859349346)
  for packaged `studio.exe`, SHA-256 `448523f683a25603b833d4388d73e0be182ea7f2106910c164ffb57bb52532fa`.
  [RE pre-review](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859678090)
  confirms hardware and system DPI 120. Retain endpoint-present/no-notice,
  P1 initial and 131 BPM recovery, and E at 150% app zoom as visual evidence.
  Supply missing command, environment, outcome and original/checkpoint hash
  records. Scripted `--scale 1.25` alone does not establish live monitor DPI.
- [x] **Physical P2 — [producer recapture](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859868218)**:
  `p2-rerun-1797649917` replaces the [missing-project capture](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859696693).
  Integrator reports 7/7, exit 0, unchanged project and checkpoint, one offer,
  visible Recover and dismissal, no notice. Scripted 1920×1080 at `--scale 1.25`.
  Linux matched the reported executable size and full digest to QA's audit.
- [x] **RE — [independent P2 review](https://github.com/mojomast/rizzdaw/blob/c98e0b66d404d7e3655d8d6d4249781e28d41c6d/docs/evidence/091-final-rc4-physical-p2-rerun-review.json)**:
  RE reviewed the producer's fresh capture and log in place and rehashed Studio,
  project and checkpoint. Linux matched the recorded executable to QA, verified
  the 7/7 result and visual assertions (one ellipsized title, Recover and clear
  dismissal, no notice). 1920×1080 logical at scripted 1.25 produced 2400×1350.
  No P2 recapture requested. Live pointer interaction and focus return remain
  interactive checks.
- [x] **Windows Integrator — [laptop observations](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7859836994)**:
  on `f2958f1e…19e5`, Night Market transport advanced `002.2 → 003.4 → 005.3`
  with changing meters. Reported live output at 44.1 kHz on seeded startup
  (256 requested, 441 samples displayed), clean relaunch, 48 kHz default with
  absent remembered device and retained pending choice. Captured telemetry:
  0.6% load, zero xruns. Linux traced startup, Apply and Retry at `251cba2f`
  (`bin/studio.rs:324`, `studio/settings.rs:137,205` under `experimental/rune/src`).
  All call `configure_output`; startup reads existing settings, Apply persists
  a successful change, and Retry reopens remembered output while stopped.
## Owner acceptance · one session with Windows Integrator

Use the existing `f2958f1e…19e5` extraction and disposable copies. Integrator
records device, requested/actual settings, physical pixels, OS DPI, app zoom,
effective workspace, outcome and restoration. No new package or installation.

**Mandatory hands-on checks**

- [ ] Hear the default output, arm an input, record and play the take back.
- [ ] Stop, Apply an alternate supported rate, relaunch and hear the remembered
  output. Unplug an active removable output while playing, check visible fallback,
  reconnect, stop, Retry and hear restored playback. Restore original settings.
- [ ] Use a physical MIDI input in `rizzdaw.exe`: play/release notes, verify
  sound and no stuck notes. Studio and the fallback have different input paths.
- [ ] In Studio create a song, browse factory samples, audition Forge, edit,
  undo/redo, save/reopen and export. Use real pointer and keyboard recovery,
  dismissal and focus return; preserve unsaved work and the original file.
- [ ] Review essential controls and the five WARP-affected views on real GPU.
  Check native dialogs and long paths on the primary desktop. Recommended
  minimum 1920×1080, preferred 2560×1440. Check actual 150% OS scaling and
  mixed-DPI monitor moves where configured; check redirected Documents if active.

**Unavailable configurations and proposed dispositions**

- Cloud WARP has no endpoints. Prefer the existing physical machine for GPU,
  recording and output. Keep core playback, recording and workflow mandatory.
- Missing MIDI, alternate-rate or removable hardware: use an approved existing
  device if available. Otherwise record `NOT RUN` per capability and request
  explicit acceptance of unverified physical note handling, persistence or
  reconnect behavior. Do not infer success from enumeration or seeded startup.
- If additional displays, true 150% or KFM are unavailable, recommend documenting
  the untested configuration and limiting the corresponding claim. No driver,
  redirection or persistent OS changes. Owner must explicitly disposition each
  unresolved row. A failure remains a failure, not an unavailable setup.

**Optional:** additional monitors, extra interfaces and 4K polish. No further
compact matrix. Report each required row as pass, fail, or unavailable with
the reason and explicit disposition. Publication is a separate decision.

## Final reconciliation
- [ ] **RE / Integrator — distribution record**: [three non-normalized PE timestamps](https://github.com/mojomast/rizzdaw/blob/c98e0b66d404d7e3655d8d6d4249781e28d41c6d/docs/evidence/091-final-rc4-binary-reproducibility-review.json)
  match producer file times. Byte-identical ZIP repacking is proven; clean
  executable rebuild reproducibility is not. [RE corrected the scope](https://github.com/mojomast/rizzdaw/blob/8bf6aad56a4d1a8c5389ffe03b6bf1bab59ad69f/docs/handoff/091-closeout.md#L37-L40):
  defer successor tooling. Recommend documenting the executable limitation;
  preserve C1 bytes and applicable acceptance evidence.
  [Notice review](https://github.com/mojomast/rizzdaw/blob/237151fa8be699fe6e7746be8ca00db336317045/docs/evidence/091-final-rc4-license-notice-review.json)
  reports 8/9: asset notices passed; the explicit MPL source statement is
  external. Linux matched all 14 MPL source links to both locked inventories.
  [Draft `d7f9f038`](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7859771315)
  regenerated byte-for-byte with display wording, Welcome/Night Market, F12,
  MPL links and CLI-only rollback scope. `--final` refused four open blockers
  as expected. [Current RE draft](https://github.com/mojomast/rizzdaw/blob/5c684a17f62f8964fb618fe7a92714f6bc1cd879/docs/handoff/091-release-notes-draft.md)
  includes the PE limitation. At `241c75a5` RE tracks two open readiness rows:
  physical desktop/hardware and interactive visual acceptance. Preserve these
  details in the final notes.
- [ ] **Linux** reconcile independent reports in parallel with one report per
  verifier. Pass only after all mandatory gates; record **RC ACCEPTED — PRIVATE**
  and **PUBLICATION HOLD — OWNER AUTHORIZATION REQUIRED**, with limitations and
  publication recommendation. On failure name minimum delta and affected checks.

## Limits and change control

F12 opens; second-F12 toggle behavior is inherited. The retained package template
describes Night Market rather than the first-run Welcome choice. Document both.
Linux platform-limited isolated recents tests do not establish Windows behavior.
Defer onboarding copy polish, optional accessibility experiments, Forge, NL and
new diagnostics to 0.9.2+; no optional native runs on release capacity. Only
data loss/corruption, inaccessible recovery, material security/licensing,
supported launch/open/edit/save/export failure, material audio/playback defects,
unusable essential controls, build/package/integrity/provenance failure or a
failed agreed mandatory gate can block. Audit unaffected docs/harness deltas;
rerun only changed dependencies and mandatory final-target checks.
