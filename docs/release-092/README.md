# RizzDAW Desktop 0.9.2 · release manifest

**Feature freeze · publication hold · 21 December 2026.** The sole convergence branch is `task/092-integration`. This replaces all rolling queues, automatic pickup and 0.9.1 convergence. Preserve historical evidence. Only correct demonstrated exit-gate failures; record other limitations for the next cycle. No main merge, public build, download change or site deployment without owner authorization.

## Composition

| Purpose | Exact commit | Tree |
|---|---|---|
| Historical 0.9.1 | `251cba2fcef174b59c52d2cba01e2ea59245409e` | `1e81d53f5ae4398d7b81d581a60cf6c8e9cc7b44` |
| Accepted Round 7 | `302ca335afd2ef5d706b452d556c501e0b0ff8a6` | `c441a8e7a9409d27d03c15a53d8e821d3f5913bb` |
| [Single Round 8 musician checkpoint](ROUND8.md) | `05c1b29b8f28283f3b5de97799b96e2beb0df102` | `8f541256ad5d654e4b570472d30a4d1eb2eac10f` |
| Integration merge | `0bfa26bd33f5b6add90d1001e69c6caf3b3cabc4` | `f426777c16d69532e999b23cb5d8c8c057a03b7c` |
| Combined Desktop verification | `5662eda37c37b47389d687ea00e142af569a72c5` | `682c79d214b90dd27da07749a8c383e1782fddd8` |
| Safety and combined runtime batch | `0334cba1ab39d211c4027d0ca930a2c06f7024ac` | `289c340c687b477170944b20b1d4619511951304` |
| Guarded save and versioning base | `533512af6f47d9c8c0c614256684875d26a0efa7` | `e784ff3456f81b4aba404d3d173789c33a8c7798` |
| Staged version/packaging branch, awaiting review | `28a3796c8f326cf4bb33f2565344515087526a10` | `cf933d95b4d5d2dd82006bd15f3f4e2f128acaf3` |

Historical `rizzdaw-0.9.1-rc4-final-windows-x64.zip`: 88,154,251 bytes, recorded SHA-256 `f2958f1e81bb1ee81e73945a68ff31453131a59ec8a66ead8652f6e7aaed19e5`. Preserve as-is. A distributable 0.9.2 archive has not been designated. The musician pin is a stable source exercise; the combined build adds the recovered device, session and packaging changes. Carry only compatible evidence across that boundary.

### Linux standing objectives and independent follow-ups

| Owner: Linux | First independent action | Second independent action |
|---|---|---|
| A · callback deadlines | Compare paired release tails, bend and dense callback distributions against 5.333 ms. Reject any PCM or allocator mismatch. | Compare physical-device playback against the actual full-song arrangement at the same buffer; separate driver xruns from elapsed-time probe misses. |
| B · integrated workflows | Trace factory/user replacement through actual macro maps, automation, Undo/Redo and reopened sound. | Check stale browser decode after Undo and after device-rate replacement; require intact history, retry and exactly one placement. |
| C · project integrity | Check recovery after Save → Undo, damaged or older checkpoints and independent original readback. | Verify guarded Save across clock changes and stale session rejection; apply existing debug-assertion persistence fault injection and rollback to package copies. |

**Integrated corrections – focused checks passed.** `7e97cace` scopes checkpoint deduplication to the revision, `d1c9d4d5` resolves replacement parameters through custom live mappings, `e9ee7c19` rejects stale imports before Redo can be lost, `0334cba1` rejects decoded audio prepared for a different engine rate. `533512af` decouples in-place save permission from the device cache while keeping path, digest, file identity and session checks. These changes are outside the musician pin. The CLI, engine, DSP and persistence trees match that pin.

**Receipts.** [R8 locked Studio build and 12 focused successes](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7909349758), [composition including recovery 14/14 after moving TMPDIR outside the filtered path](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7910315985), [safety 7/7](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7910340264), [session 4/4](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7911076514), [debug fault suite 88/88](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7911321395). [Shared synthesis audit](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7908929243) matched two 192,000-frame stereo fixtures and 35/35 historical engine tests per pin. [Plugin validation correction](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7909191879) is separate from Desktop.

**Scope limits.** [Two Linux CLI builds](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7911858961) matched SHA-256; the Windows ZIP still needs verification. [Source comparison](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7911392373) establishes only the version delta. Require actual historical copies and original-version rollback. [Original walkthrough](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7911378668) used [classic egui](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7911910545). Preserve that evidence separately. Require Rune Studio GUI-only completion; do not infer missing features from classic menus or count a CLI repair as success.

**Performance attribution.** Eight Pine Resin / Soft Focus parts at 48 kHz × 256, four-note chords every 24,000 frames with 18,000-frame gates. [Flat controls](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880501575) averaged 5.15–5.23 ms on the shared VM; bends averaged 6.83–7.50 ms. Wheel/pressure alone were inert on these patches. [Prior counters](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890127695) show release work was 65.32% of counted voice samples. Moving pitch invalidates the slot pitch conversion and each detuned carrier’s exact rate lookup even on those releases. The three-lane factory sounds use nonzero detune. The previous zero-detune optimization does not solve this workload. [Block control caching](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880464972) saved only 1.4–1.5% mean. No approximate pitch arithmetic, voice trimming or reduced automation resolution is authorized.

`task/092-bend-pair` `00962daea28a92879657e3968487e30a2905c8e6` tree `f9ece2bc2ab1ca28ec87c583f4b7498a92e0daed` remains isolated. [2/2 exact stereo checks](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7911352306): mean service improved 8.2% bend / 6.8% dense. Bend median 5.969 ms, dense median 6.005 ms, dense p99 increased 17.848 → 18.218 ms. Static longest burst increased 41 → 53. Reused 9,474,720 of 25,693,056 conversions (36.88%). These VM elapsed times are not device xruns.

`task/092-triplet-pair` `8d1489952e86db8a9d0cb5b7bc2f4a3ffa25b3b5` tree `23a38dd0e1212891ab9c28c3bf56d8fbf76d9b36` [pairs carrier-only with three independent rate lookups prepared before table reads](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7911992852), adding a staggered mixed-instrument case. Both trials stay outside Desktop.

### Inventory and retention

[branches.csv](branches.csv) records all 408 remote heads at the integration merge, including exact commit and tree IDs. 249 tips were ancestors of R8; the merge contains 257. [changes.csv](changes.csv) records 1,315 distinct commits: all 330 on the R8 side of the historical divergence, three further composed commits and 982 other post-baseline commits outside the merge. These are commits, not counts of features. The snapshot excludes prior historical ancestors, deleted refs, local drafts and subsequent changes. Later additions here are the `5662eda3` test correction, this documentation and [preview `35716b90`](https://github.com/mojomast/rizzdaw/tree/35716b90449d7ec9e2de14c68d8926af3bb206dd/website/preview-092). [inventory.py](inventory.py) consumes the frozen `git ls-remote --heads origin` snapshot, not a moving tip.

R8 lacked 30 historical commits. Merge parent `fadfa7ee` restores those plus two keyboard recovery corrections. `git rev-list --left-right --count 251cba2f...5662eda3` → `0 334`; `05c1b29b...5662eda3` → `0 34`. Of 15 Rune files changed by the editor branch relative to Round 7, 15 match R8 exactly; 13 match the combined source. `art.rs` exposes the label helper while keeping rename rejection; `ctxmenu.rs` combines multiline split details and right-aligned keyboard hints. Verify those views interactively. The other three conflict resolutions preserve request-bound New/Locate, stable endpoint identity in the picker and modal recovery. A former one-row geometry assertion would mis-test the new modal; `5662eda3` verifies vertical separation and horizontal dismiss clearance, and checks New's actual directory.

## Integration matrix

**V** Integrated and verified (only the named evidence scope); **I** Integrated awaiting verification; **R** Ready for integration; **B** Release blocker; **D** Deferred beyond 0.9.2. Earlier independent passes are retained at their measured scope. Source comparison alone never certifies runtime behavior. Unlisted branch-only additions default to D; historical evidence branches remain references.

| Implementation and source | Class | Retained evidence or required action |
|---|---|---|
| Round 7 native song, graphical automation, pattern drums, custom instruments, note groups, local/cross-clip paste, rehearsal, fixed-duration PCM and native export | V | [Independent GUI exercise](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7907176746): 17/17 reopened; 192,000 audible samples, 250/500 ms fades; sample-exact tempo Undo; four aligned 600,000-frame WAVs. Silent, short exercise only. |
| R8 full-song save, recovery, expressiveness and delivery | B | Build passed. [Baba](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7911887425) owns independent production, local provenance and private delivery. |
| Generated MIDI versus fixed WAV diagnostics `5ca18403` | I | Check four read paths, edited state and a real clamp sharing the same WAV. Never suppress by media ID alone. |
| Generated instrument titles `6db4f9e3` | I | Verify factory and user replacement, equal-text pin, historical labels, Undo and reopen. |
| Portal-free Ctrl+I `2e9884d2`, `05c1b29b` | I | Check path import, failed chooser, retry, library/session handover, Escape during decode and one Undo. |
| Historical 18 intended / 17 stored | D | Unresolved intention, no reproduced event loss. The shortened F4 removes duration only. Collect independent census as part of R8; any reproduced loss blocks gate 4. Uncommitted census UI excluded. |
| `rune-r7-editor` `09a3bdf5`, checks `abddc07b`, integrated via `d392e87d` | I | Rehearsal copying, shifting, anchored scaling, sounding selection and shared split clocks. Check stale choices, changed labels, edge fades and partial windows. |
| `rune-musician-flow` `a3169869` and `forge-studio-playable` `d505935b` selected changes | I | Keep grouped editing, chooser ownership, draft controls, step/chord timing, exact fade units and guarded rename. Verify Ctrl-arrow on combined build; reject wholesale replacement by earlier Windows lineage. |
| Welcome modal, device default/fallback, picker, UI density, project home, session rebuild and guarded Save As `fadfa7ee` | I | Retest keyboard isolation, dismissal without writes, actual recovery, Cancel/New/Open races, remembered hardware vs deliberate silence, missing device and Retry. Test reordering by identity. |
| Verified source bindings, bank portability, preset recall and fast stem rendering | I | Carry existing bank and single-graph evidence; compare reopened source identities, PCM, tail and alignment for changed paths. Include old project copies, missing media and failed saves. |
| Windows hardware, installation and performance | B | [Round 7 native scope](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7898122489) lacks real device coverage. Record hardware results before signoff. |
| Integrated shared Forge controls and synthesis | I | Compare old sounds and bank round trips at common rates; isolate known cross-platform reference differences. `forge-plugin` `3313ec0d` and `forge-shared-ui` `bbb079b3` are audit references, not production imports. |
| Independent plugin UI, VST3 packaging, MSVC fixture work `583611e5`, new matrix, pressure, tuning and performance controls | D | No Desktop dependency demonstrated. Do not awaken QA for isolated plugin work. |
| Additional Windows editor/arrangement features, new studies and CLI recipes, `nl-rack-print-guard` `0e64de3e` expansions | D | Keep existing fail-closed unmapped-rack handling. Test unsafe replacement before adopting any new conversion path; demonstrated silent loss reopens gate 4. |
| `forge-dsp-warp` `50250b8e`, `rune-r7-research` `620765c0` unmerged experiments | D | Warp/crop, changed sinc workspace, unison optimization, PWM refinements, selected audition, freeze and stopped-tail experiments remain separate. [Research receipt](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7908363415) does not qualify Desktop. |
| Prior notices, packaging provenance and readme recovered from `fadfa7ee` | I | Compare locked dependency closures and archive contents. [Historical verifier](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7860198305) is baseline evidence only. |
| Release version, compliance and reproducible artifacts | B | [Integrator request](../changes/CR-draft-092-release.md). `c67ebf6b` and `713584f9` are evidence/coordination history, not changes to adopt wholesale. |
| [Offline website and beginner song](https://github.com/mojomast/rizzdaw/tree/e8c446a49d1a5b9313a3ef17a660cb0614194592/website/preview-092) | R | Review branch only. `e8c446a4` includes the published CC0 Gravity recording, upgrade/rollback and tagged 0.9.0 comparison. All 18 browser layouts passed. Verify the eight steps and Forge example in Studio, add approved current captures and confirm package details. |

### Dependency delta at `5662eda3`

The workspace lockfile is unchanged from the historical candidate. Comparing parsed `experimental/rune/Cargo.lock` files by name and version gave 476 → 489 packages, zero removals and no source or checksum changes for the 476 common records. The sole new direct dependency in the Rune manifest is `midir = "=0.11.2"` (MIT). All 13 added cached registry archives matched their SHA-256 lockfile checksums. The additional records are `android-build`, `core-foundation` 0.10.1, `coremidi`, `coremidi-sys`, `dlopen2`, `glob`, `java-locator`, `jni-min-helper`, `process_path`, `winapi` and the two Windows GNU architecture packages. These are multi-platform lock records; the notice policy targets `x86_64-pc-windows-msvc`.

`midir`'s archived license begins “Copyright (c) 2015 Patrick Reisert and the RtMidi contributors”. Verify the crate row, actual attribution and MIT permission text in extracted Studio notices. Keep the existing BSL and Rune attribution checks. The full dependency policy, advisory scan, generated notices and packaged artifacts remain open under gate 7.

## Owners and sequence

1. **Linux:** retain the above composition, compare actual corrections, adjudicate cross-component rendering, performance and compatibility. Hold new scope. Source release is distinct from approval to distribute.
2. **[Release Engineering](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7911887402):** historical migration/rollback, reproducibility, integrity and [extracted 0.9.2 notices](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7912054164). Coordinate one native package with Windows.
3. **[Windows Integrator](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7911887389):** verify installation, physical recording/playback, MIDI, output memory, reconnect, full-song performance and extracted Studio workflows.
4. **[Shared Interface](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7911887390):** prove executable identity, walk Paper Satellites from Empty, verify native export and keyboard focus. Use 1920×1080 suggested minimum and one compact sanity pass. Hold screenshots privately for review.
5. **[Forge Plugin](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7911887392):** reconcile supported portable states, historical banks and saved sound; review expression and oscillator costs independently.
6. **[Windows QA](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7907999554):** suspended. No standby, polling or routine tasks. One explicit independent batch on the packaged candidate after the native evidence and hashes are ready. Preserve evidence and release resources on completion.

## Fixed exit criteria — all open

1. Independent Round 8 assessment on the named exercise, with comparable scoring and explicit listening conditions.
2. Full-length native production and private delivery; verify all promised formats and disclose native gaps. Assisted outcomes do not count as native completion.
3. Save, reopen, crash recovery, migration and rollback preserve originals and media. Test 0.9.0 and historical candidate projects via copies.
4. No unresolved release-blocking data loss or incorrect audio. Check new repros against a saved control and compare actual audio.
5. Document CPU, OS, interface, backend, sample rate, buffer, track load, callback timing and underruns during dense full-song playback. Require stable playback without audible dropouts at the supported configuration.
6. Windows native build, physical acceptance and consolidated independent package verification.
7. Both package roots locked; versions, dependencies, advisories, notices, integrity, reproducibility and install/rollback verified.
8. Reviewed current website, supported claims, screenshots and validated beginner export ready for owner approval.

## Verification constraints

Local Linux admission deferred with 5.3 GiB free (6 GiB quick, 11 GiB heavy, 4 GiB running reserve). Use the admitted independent slot. Native `scripts/check.ps1` remains open; PowerShell was unavailable locally. RE ran the debug persistence gate at the staged version pin. No new dependencies requested. Clean-room attestation: I did not access forbidden sources (§0.2).
