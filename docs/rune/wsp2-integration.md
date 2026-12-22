# WSP2 integration and acceptance ledger

Current common Linux qualification pin: **RW21** `4b891f2e9e89a5a0b10ff9f81be07a5620edecc8`, tree
`ffcc67021a38eb2ac6f0520b2562f77bd6085288`. See the
[contributor reconciliation](wsp2-deliveries.md) for subsequent source changes.
Record follow-ups against the revision actually run. A preview
harness, a successful build, and a musician completing a task answer different
questions. No score is assigned until Baba independently assesses a playable build.

## Consolidated qualification matrix — HOLD

**Successor queued:** [RW23](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7956092631) `44d70c0514092133c04913683cf70446d73d1bab`, tree `006ac021b60cb30afc0a967078e36435984f5db5`. RE1 accepted the serialized build and regression slot. RE2 retains its separate RW21 → RW22b sequence. Later engineering changes do not inherit these results.

### RE2 RW21 interactive leads — repeat requested

[L2-04–06](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7956169945) used the L2-01 Studio binary. The receipt states that these runs preceded automatic per-run pin capture. Treat these observations as diagnostic until [guarded repetition](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7956247199):

- Strings printed 54,000 stereo frames, restored the editable score, then persisted the redone G4 and brightness points. Grains printed 99,840 frames; Pulse monitor peaks 0.0964966 / 0.0689392, muted control and last 1.2 seconds silent. No physical listening claim.
- Three-source master (live Gold Finch, printed Strings and Grains) before/after cold reopen: 384,000 frames at 48 kHz, both SHA-256 `a3dea3a090cdf9ac888c6a16405b442bb2ba0a51c5a13e1d49692a968d637864`.

### Astra CLI production checks

- `3ddab5a3ffd53573d807b646488da4560880effa` tree `ac3ff5274163a62bf361e80b522f61b986fac48c`: `section_clips` 5/5. `examples/agent-northbound/run.py --render` (fresh output) validated the 945-note, 24-clip original, separate 32-note Answer, and 2,972,903-frame stereo master. All six sections had signal. Original render SHA-256 `e5785021b8e644797f2f459865d68f09b6f06398185bd87cce2496f7ffe462f3`.
- Guarded RW23 debug CLI `a6e8d4a1fde99bec70785f01e634d5a44beade5e4ffb77f9af53ecfcd35cb550` rendered that saved source at 48 kHz, 32 bars with `--block 127` and `--block 512`. Both exits 0; both match the original hash above. Difference from FW167's release-chain `0235dcff…` remains open. No cross-machine equivalence inferred.
- `486b54f1efafb39cb68da7053ae686e86b18bce4` portable Lantern reader with the RW23 CLI: 768,000 frames PCM24, SHA-256 `0da7688cbbe822ca752e09895828d6e13d5e17b0a0a6afe1518791b4bdaea532`. Actual Python 3.10 execution pending. Combined `ef4dba9e3577dda915bb415b8817feb27c5fe017` tree `e4660d838410fd7788319b4105a9859a4ff8a532`: `cargo test --offline --locked -j1 -p rizzdaw-cli --bin rizzdaw-cli studio::tests -- --test-threads=1` 11/11, exit 0, including inversion and retrograde.

### RE1 RW22b — corrective targets passed

`a38d56ec377cbb350a0b1c3cd2138500f8246af0`, tree `392871a1d3490fee7419d5431a30ffe3529e6eb4`. [Signal](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7956075058), [mounted tests and binary](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7956075592) and [integration supplement](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7956076627). Locked non-test release Studio: 96,778,920 bytes, SHA-256 `edd32baa40025675652fe6f083ee186440fdfbac806c48a75787be5c5cecb608`. Test executable SHA-256 `c326f96a3f81856c9dfc7f2b2ed8b05415adf9b0519879d463c1a8bae7fdda80`.

- Mixer 68/68; detail 6/6 including all three shared-strip actions. Both RW20b geometry cases and the Strings separation undo test passed individually. Placement 5/5, layout 9/9, float 43/43, waveforms 2/2. These filters overlap.
- Instrument signal 3/3, grain memory 1/1, mounted cue and narrow pads each 1/1. Pointer-down timing changes follow on RW23. [Interactive matched inputs](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7956373731) reproduced RW20b's Gold master `066aa53d…` and printed Plucked stem `21289ebb…` byte-for-byte. The same probe found that separation redo selected the displaced MIDI track. `a9fc00a30` preserves the repaired editor and removes the test's manual reselection. Repeat both mounted and interactive checks.
- Collect 12/12, recovery 14/14, stems 9/9, stale 16/16. Separate `--test collected_instruments` passed 1/1 after the initial empty lib filter. Matrix depth lib 1/1 and Studio 3/3, key transitions 3/3, explicit synthetic detector 1/1.

| Independent receipt | Evidence and unresolved boundary |
|---|---|
| RE1 [RW20b retest](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7954830863) | Solo Gold Finch master and printed Plucked String stem were byte-identical to RW19. Muted export exact zero. Grains cue first seen after pointer release and visible for ~3.2 s. `0945a2ca` changes activation and expiry after RW22b; compare input-down, first audio, first meter, 120/370/720 ms held observations and release. |
| RE1 [STEREO-01](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7955359927) and [RW22](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7955651211) | `4a770f2b` and `9b722e03` blocked by E0583 Matrix module resolution. No Studio meter tests executed. RW22 lib only: Collect 12/12, recovery 14/14, stems 9/9, matrix_depth 1/1, stale 16/16, key transitions 3/3, explicit detector 1/1. Filters may overlap. `collected_instruments` had zero lib matches: require integration target [rerun](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7955770754). |
| RE2 [RW21 build](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7955174652) and [Strings](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7955339770) | Independent 96,577,864 B non-test Studio SHA-256 `6a5ad0ef74afe4a351aa9e0a6b792f19ad5a87be4d834f1cca525a5c895bef0e`. Native parts 4/5: after separation undo the document returned but retained control was absent. RW22b uses Rune update invalidation and asserts identity and redo. Rerun required. |
| RE2 [RW21 Gold Finch](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7955540276) | GUI unmuted/solo master and stem SHA-256 `6362f5bf5dbadb3a25f948631273e12c86c8147339dd95368e282d8df6a89530`, peak 0.0369761139, first active frame 1. Muted exports silent. Virtual sink peak 0.0369873047, final 1.2 s silent, baseline and mute exact zero. Separate fixture from RE1. |
| Windows [WW07–16](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7955360503) and [WW08 completion](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7955695978) | `debfe99ba9591aed14dbd84bd218b80e4f99baa6`, SHA-256 `ab6e301430ad6522e99ffa5630107d000c49426476494fc055bf4021dfdc9c66`. Physical Welcome click restored joined float; displays 18/18, ENV1 10/10, playback/panic 13/15, Grains 13/13, output recovery 11/11, portable path 10/10, Collect 15/15, soak 13/13. No physical MIDI equipment. UI Automation had zero descendants. On Studio `525d27d8` locked `cargo tree --target x86_64-pc-windows-msvc -i rune-accesskit-windows` resolves 0.35.2. Verify actual tree, labels, invocation and focus on Windows. |

| Gate | RE1 primary Linux | RE2 separate Linux VM | Native Windows | Disposition |
|---|---|---|---|---|
| Build identity and suite discovery | RW20b complete; [RW21 admitted](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7954624062) | [Separate VM admitted](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7954597948), [L2-01–12](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7954528005) [ACK and L2-01 started](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7954700242), own target and Pulse monitor | [WW17–28](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7953954907) staged, await candidate GO | Need genuine release executable, hash and pin per environment |
| Forge / Strings / Grains | [RW20b partial](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7954386288): instrument_signal 3/3, grain_memory 1/1, exit 0; rerun on RW21 | L2-02–07 independent signals and GUI master/stems, include negative controls | WW18–21, WW27 physical playback, record and export | Require per-channel results, cold reopen and native non-destructive repair |
| Projects and media | RW21 save, restore, collection and recovery regressions | L2-08–10 source retirement, abrupt stop, stale publication | WW22 plus recovery fallback | Preserve originals and contested files; reproduce critical failures on both VMs |
| Workspace and mixer | RW21 three RW19 failures, compact roll, waveform and reports | L2-11 narrow sends, floating session restart, redock | WW25–26 mixed DPI and display removal | Inspect populated executable and keyboard workflow |
| Effects and performance | Explicit synthetic detector, key transitions, monitored callbacks | L2-12 repeated transport and memory; run mixed callback on follow-up pin only | WW23–24 trusted installed module and native device | Synthetic results do not qualify installed effects; wall time alone cannot establish device xruns |

Separate receipts on [PR #9](https://github.com/mojomast/rizzdaw/pull/9): RE1 `RW…`, RE2 `[RE2] L2-…`; Windows `WW…` on [PR #8](https://github.com/mojomast/rizzdaw/pull/8). Record the stage cwd, full SHA/parents/tree and clean tracked status before and after each stage, independent target and executable SHA-256, features, commands, discovered counts, results, exits, measurements, gaps and next owner. Reject checkout drift. Rebuild and repeat affected gates after corrections. Reconcile a critical failure against the same input and pin on the other VM; record disagreements explicitly. No approval by averaging passes across revisions.

RW20b is `3ff5ed0c93765a3025949111afe85f26d8baa647`, tree `f1aa25ee92a8d8027ed2857886bf6e22baee065b`. [Confirmed checkout overlap](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7953367483) invalidates the RW19b non-test attribution. [RW19 interactive](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7954257555) showed find-recovery, redock, grain print and automation undo; cue visibility and restart while still joined require new observations. [Solo and stem results](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7953807574) followed unmuting Gold Finch and manually recreating the Strings clip. These are diagnostic only.

### RE1 RW20b closed receipt

[Signal output](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7954623551) and [suite/build receipt](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7954623985) on `3ff5ed0c93765a3025949111afe85f26d8baa647`. Studio `profile.test=false`, 96,509,944 B, SHA-256 `fc828e2d0525790e1aade55b4068ba91c695d45aafd6bdae3d20bea17ccb3c89`. Reopened 96,000-frame master measurements:

| Source | First signal frame | Peak | RMS |
|---|---:|---:|---:|
| Gold Finch | 12001 | 0.041999668 | 0.0052454691 |
| Printed Granular | 12480 | 0.0371226 | 0.0131878436 |
| Plucked String | 12001 | 0.57085496 | 0.0191510039 |

Transport 3/3, Manifold 15/15, Gold Finch 2/2, key transitions 3/3, ignored synthetic detector explicitly 1/1. Save 13/13, Collect 10 passed plus one ignored, recovery 13/13, generated 9/9. Mixer 63/63, native part 5/5, stereo cue expiry 1/1, waveform 2/2, float 39/39. Placement 4/5 and layout 7/9 overlap: **two distinct failures**, `stale_named_layout_refresh_keeps_typed_name_then_reveals_the_saved_split` and `slim_layout_geometry_has_no_collisions`. Keep these open until retested. RE2 started on RW21; results above are RE1 only.

## Audio integrity gate — Round 10 held

[RW19](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7952491541): 850 Studio tests discovered; release non-test Studio 96,283,808 bytes, SHA-256 `d634187d86f60fdc72552a21cc114ced33ff4469f3d9b8889c3b4dfdaf6437d7`. Mixer 58/61. [The original interactive smoke](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7952564053) used older RW14b. [Inspection of that retained song](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7952937509) found Gold Finch muted with one MIDI 60 note at tick 0, length 480, velocity 96. Plucked String had no notes. Both are expected silent controls. Collect succeeded on RW19. These controls do not prove the corresponding positive cases.

1. Create an isolated enabled Gold Finch track, mute off, no other solo, 0 dB, C4 inside the export interval. Add a note via the Strings native grid on a separate project, then print. For Granular, print the prepared crop and mute the original. Confirm activity on the intended track and master during playback for each.
2. Save, close, reopen and repeat playback. Render 32-bit float stereo master and standalone post-fader stems for the same interval. Require finite PCM, onset within the scheduled gate, nonzero peak and RMS; −6 dB track fader must reduce RMS by 6 dB within 0.15 dB. Mute must give exact zero. Check pre-roll and independent mute/solo exclusion. Silent stems are reported before dither and only after successful publication.
3. Run the [RW20 suite](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7953080469) at `85350a055f6bb21b67cb763c560c58f6fd3ee273`, tree `a806604bbe43d1134570bf27a6207ae93dd1156f`: `cargo test --manifest-path experimental/rune/Cargo.toml --release --locked -j1 -p rizzdaw-rune --features workspace-experimental,manifold-experimental --test instrument_signal -- --nocapture --test-threads=1`. Three tests required. Separately run lib `gold_finch_live_c4_` and Studio `score::waveforms`. Post-RW20 transport and native editor changes require a later run and a fresh interactive journey.
4. Local CLI `--test live_forge` at `158958d3` passed 3/3. In the one-note case at tick 960/120 BPM, both master channels and both tap channels peaked at 0.036976118, first above 1e−5 at frame 24,002 for 127/512 blocks. Empty score exact zero. The test uses both engine capture APIs; Studio WAV publication, monitoring and the other instruments have separate gates.

[Synthetic VST3 controller detector](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7952991413) ran explicitly on retained RW18b library SHA-256 `cc428d928cccc0d9842b499298cd63d916aa2db103195ca01c8079c8396328b1`, parent and child 1/1. External module qualification and subsequent retirement changes still require separate evidence.

[RW19b](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7953182468) exercised compare/restore, playable journeys (21), placement (3) and certified print (2) on `740ba44b`. The non-test build returned 101. [RW20](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7953185783) stopped before any signal test: the fallback Save As verifier compared `Arc<Document>` to `Document`. `7b2bcd75` corrects the operand without changing the required digest. [RW20b](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7953235045) at `3ff5ed0c93765a3025949111afe85f26d8baa647` also includes the Strings edit path, callback tests and compact cue adapter.

## Independent receipts since RW13b

**Pin integrity:** [RW19b non-test diagnostic](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7953259663) cites a line absent at `740ba44b` and introduced at `730ba95c`. Reject that attribution; treat the reported tests as provisional until checkout identity can be established for each stage. [Requested stage guards](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7953313801).

- [RW13b](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7950313657): 120→121 BPM, dirty title, abrupt process kill, original unchanged, cold Welcome recovery and fresh sibling matching checkpoint. Real tone → Grains → keys → `60 64 - 67` yielded 2.08 s of stereo audio on a new track.
- [RW15](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7950693983) at `9b31016a7ff912852fe770da1f05fde25b2a50dd` closed all eight RW14b failures. [Pixel inspection](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7950877549) confirmed development branding and ENV1 controls; the audio scene instead showed MIDI.
- [RW16](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7951018033) at `debfe99ba9591aed14dbd84bd218b80e4f99baa6`: explicit temporary recovery 1, path 3, float group 23 and placement 2 passed. [Retained CLI follow-through](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7951265321) ran the strengthened ignored 396-note test exactly once, passing with no skips.
- RW17 [build and tests](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7951655543), [results and captures](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7951655898): 391 lib / 829 Studio discovered. Non-test release Studio 96,035,352 bytes, SHA-256 `143ed626d56f36bf6e3f456ab2654b205ae9d5a35330ab33e679dc94a7be05e6`. Compose automation **5/5**, including the prior overflow failure; Forge reveal **1/1**, Pattern **9/9**, grain presets **2/2**, instrument **12/12**, collection lib **7/7**, Studio **4/4**, recovery **10/10**. Mixer **55/56**: undo restored data but the send row was missing. The same assertion failed individually. Retain that assertion and check redo removal on the corrected harness. Capture hashes alone do not verify waveform visibility.
- [Isolated VST3](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7951701593): native detector 1, graph journeys 5 and VST3 host 20 passed. The Rune stage reported the Studio checkout and **zero** lane tests. Discard that stage for host-UI qualification. [RW18](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7951730952) requests both sides together.

- [RW18 lib](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7951859448) `7ef448bfbff7998b993bba43005094094d07c174` compiled (401 discovered); [Studio stopped](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7951859812) on an expression attribute and missing source panel argument. `08d728d788dbd7d683fad081f873232bd776c5e5` addresses both. [Actual RW17 pixels](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7951785322) showed only three MIDI tracks: the imported clip had not been saved. The grain snapshot was the identified reference fixture. A reopened project containing audio is required.

## Historical surface inventory at RW13b

| Surface | Working in Studio on a named build | Integrated, pending independent verification | Component or further integration needed |
| --- | --- | --- | --- |
| Arrange / Compose | WSP1: split editors, move/rejoin, maximize, Mixer + Devices group lifecycle on Windows | Mounted tab overflow, keyboard focus/move with solver admission, track creation, names and layout library | Model-only gather, restricted multi-root moves and display recovery require native host tests and joins. No claim of arbitrary desktop restore. |
| Compose MIDI / drums | WSP1: Euclidean preview → MIDI commit, velocity ramps and ghosts | Canonical long-recipe edit, guarded unrecognized-recipe overview, Compose Drum Rack, draft-preserving commit | Shared graphical arp/preview, Channel Rack and additional chooser behaviors are separate work. |
| Forge / Strings | WSP1: audition/compare/apply, matrix, Strings print → timeline, export | Compact ENV reset, guarded assignment, oscillator and modulation panels, explicit Plucked String creation | Forge visual-model comparisons are engineering references. Strings still require printing for Arrangement. |
| Audio / granular | WSP1: reference visualization only. RW11b: audio drag/zoom test passed, capture selected a Pattern (empty state). | Verified native crop, shared dry monitor, timed pads, worker phrase print, generated-file verification and guarded Arrange import | Need a real audio selection, non-silent WAV comparison, monitor interruption, undo and save/reopen. No invented live grain activity. |
| Mixing / output | WSP1: Mix Map selection and physical loopback. RW11b: automation navigation and delayed-export discriminator passed. | Stereo readings, shared reset, compact Bank projection, device-loss and mute states | UIW39 progress-list adapter is outside RW13b. Generic third-party inspector remains under AWK01 design and mock-host testing. |
| Session | WSP1: explicit Save, relaunch, reopen, export on Windows | First-edit checkpoint, recent-source flush, Welcome discovery and path fallback | Verify an actual changed document through abrupt termination and restart. Checkpoint scheduling does not guarantee a completed write. |

## Round 9 issue ledger

All eight findings originate in [Baba's WSP1 report](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7948295873).
The last two columns are independent sign-offs. A test filter that matches zero
cases is a missing result. Use new synthetic projects; retain the original
evaluation and production unchanged.

| ID | Severity | Implementation | Required independent technical evidence | RE / hardware | Baba |
| --- | --- | --- | --- | --- | --- |
| D-R9-04 | S2 | `be353f66`, `4a4fcd01`, `b27adaff`, `6e060c47` | `session::recovery_flow::` and `controller::recovery::tests::`; prove a stopped-transport dirty transaction, completed checkpoint contents, restart without shutdown callbacks, Welcome and explicit-source discovery, sibling Save As, original/checkpoint hashes and saved-baseline suppression. | Open | Open |
| D-R9-01 | S2 | `d9637a1e` | `midi_parity` plus ignored `actual_cli_apply_396_notes_round_trip` with a genuine CLI: 396 notes through bar 64 across Editor, Notes and Compose, edit, undo/redo, save/reopen, unknown fields preserved. | Open | Open |
| D-R9-02 | S2 | `2c98567e` | Devices guidance for ordinary synth clips; explicit Browser assignment, undo, MIDI preservation, lock/unsupported/stale-target refusal. No silent conversion. | Open | Open |
| D-R9-03 | S2 | `ce6f7aa4`, `5af44c14` | `session::interruption_tests::path_tests` and portal-less Welcome, File, Ctrl+O and Save As. Cancel and failed retry preserve the pending dirty decision; old chooser replies cannot replace the current project. | Open | Open |
| D-R9-05 | S3 | `2d47a8fe`, `9c27feef`, `cf46429a` | `controller::generated::tests::` plus Pattern, String, Drums and Grain prints. Check ownership, collisions, redirect refusal, undo, reopen and relocation. Existing WAVs are retained; no automatic garbage collection. | Open | Open |
| D-R9-06 | S3 | `d9637a1e` | Inspect zoomed-out ruler on the same 64-bar synthetic clip at 1080p, after pan and across scale settings. Labels must not collide or stop at bar 32. | Open | Open |
| D-R9-07 | S3 | `2c98567e` | Inspect Welcome and its recovery overlay on the actual experimental binary; development label visible, ordinary builds retain package identity. | Open | Open |
| D-R9-08 | S3 | `8609d5f5`, `5af44c14`, `dae5e618` | `float::group::` and native cold restart without a preset. Welcome stays clear, then exactly one joined group returns with original order, split and ratio. Redocking survives restart. | Open | Open |
| Draft preservation | Additional workflow gate | `9e91b198` | `forge::editor::pattern_tests::`: preserve edited patch, compare and audition through starter/append, separate Apply undo, retain preview during unfinished control, reject stale replacement including undo-to-identical. | Open | Open |

### Failure history and checks still required

- [RW11b rerun](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7948835035): four original discriminators passed. Reset clipping and two Bank failures have candidate fixes `235dfb15` and `3677f4b2`; rerun with the original assertions.
- [RW12](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7948997235): Studio still consumed flat fields after the shared meter changed to stereo. [RW13](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7949008591) stopped at that prerequisite. [RW13b](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7949144794) requires locked lib/test and non-test Studio builds, then `mix::tests::meter_detail_` including asymmetric sides, no reading vs silence, one stereo reset and actual device loss. Preserve signed dB for reduction and dBFS for levels.
- Earlier recovery tests opened completed checkpoints. WSP1 delayed automatic capture for 120 seconds and could defer it further during edits. RW12 sent a keystroke but never proved a dirty transaction, so the 15s and 130s observations do not establish a timer failure or success. Test the first eligible commit, later ten-second coalescing, interrupted writes, failure reporting and retry separately.
- Keep the next comparison at the original rubric, with **87.5/100 overall** and **77.5/100 workspace** as independent baselines. Record elapsed actions and remaining blockers; do not score unexercised features or unmonitored listening.
