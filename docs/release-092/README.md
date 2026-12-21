# RizzDAW Desktop 0.9.2 · release manifest

**[RizzDAW 0.9.2](https://github.com/mojomast/rizzdaw/releases/tag/v0.9.2) published 2026-12-21 21:31:08 UTC.** Release `491603601` is stable and latest. The owner accepted the completed evidence and the three limitations below, waived a separate QA session and lifted the hold for precisely this distribution. Windows QA remains suspended. Preserve the sealed RC1, historical evidence and private music.

## Stable distribution and verification

- [PR #11](https://github.com/mojomast/rizzdaw/pull/11) merged at 21:28:36 UTC. `main` and `v0.9.2` at publication: `0baab77ecffe394c8d6ac7697ab7958d112ef2d9`, tree `963200dd65c4210f7fc637d6cffc4ebb202ad229`. Production code equals the executable source below. Integration changes cover documentation, the site and an equal-length anonymization in one test-only path. The redacted notice test passed in isolation.
- [WI deterministic public repack](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7925129681) used the [reviewed guide](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7924965941) from `8c7edfcce0f164013aa5ffa4dfc403c6d2024810`. Only `READ-ME-FIRST.md` and its row in `SHA256SUMS.txt` changed. [RE confirmed](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7925173116) the other 515 members, including executables and notices, were byte-identical. [Draft handoff](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7925175833) and independent Linux verification complete.
- [Windows ZIP](https://github.com/mojomast/rizzdaw/releases/download/v0.9.2/rizzdaw-0.9.2-windows-x64.zip) `rizzdaw-0.9.2-windows-x64.zip`: 89,326,901 bytes, SHA-256 `7f3bbf1c3b880ff3817e20a7ad33da2bc1e08051b0a373f8d6972b0755965c33`.
- [External SHA256SUMS.txt](https://github.com/mojomast/rizzdaw/releases/download/v0.9.2/SHA256SUMS.txt): 96 bytes, SHA-256 `c123bce4de4ed72ffcf44f73f118d7375a3c9262294db1badb13d9e89fd6204c`. Both unauthenticated public downloads matched the accepted draft bytes. ZIP CRCs, all 516 internal hashes and `sha256sum --strict --check SHA256SUMS.txt` passed.

- **[Successor native gates passed](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7924356919)** at `bf9d1421`. Native `scripts/check.ps1` exit 0 including unweakened Clippy, workspace 2,400 passed, fault injection, both deny policies (Rune via root auto-discovery), release Rune 327 library and 498 Studio passed. Clean pin before and after. Retain the reported load-sensitive test history.
- **[WI produced and delivered](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7924457155)** the original `rizzdaw-0.9.2-rc1-windows-x64.zip`, 89,326,879 bytes. Same-environment deterministic repeat byte-identical, 27/27 notice preflight, CLI smoke and versions passed. [RE accepted 21/21](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7924512505), including raw PE equality, payload and structural repack. [Producer](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7924714489) and [receiver](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7924722288) agree on 517 files, 516 manifest rows and the names fingerprint below (LF after every name, including the last).
- **RC1 identity corrected:** [WI](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7925004272) and [RE](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7925010071) rehashed their retained originals independently. The machine outputs agree on 89,326,879 bytes, SHA-256 `ef73a65765f82d81e7ea63cd153fc7fc0b0280eb3ef676e065046ab73fb8afc5`. This supersedes every invalid 65-digit transcription and applies only to private RC1.
- **[Windows closeout](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7925170973):** extraction, launch/relaunch, Welcome, Save As/reopen, relocation/replay, historical copy, crash recovery at 131 BPM, WAV and seven stems plus master passed. Night Market playback ~75 s, ~10–11% of one core, ~178 MB RSS. Header advanced on extraction. Output switching and restoration passed. Earlier acoustic recording and rate persistence retained at their demonstrated scope. [Full-song offline parity and portability](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7920564521) are separate from the Windows demo; no new full-song Windows timing distribution is claimed.
- **Owner-accepted, unverified:** physical MIDI note flow, physical unplug/replug with Retry, and separate subjective listening. Enumeration, output switching and acoustic evidence do not constitute these tests.

## RC1 · designated corrective successor · 2026-12-21 19:17:29 UTC

**[Formal RC1 designation](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7923656199):** detached `bf9d14212a4ae02e61f37876ee439ef79777c55a`, tree `e72b2f9fa9ba5834ae9ebdd53067686d8097be71`, git `%cI` `2026-12-21T14:16:30-05:00`. Supersedes the [original designation](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7917595760) before any packaging. Use this exact commit, never a moving branch tip. `c7c8ae2c` remains the external extraction verifier. All three performance experiments remain isolated.

1. **Independent review passed.** [WI correction](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7923642439) has exactly one parent, `98411874`. Local and GitHub identities agree. Only 12 comment lines and four Clippy attributes were added. `scheduler/paced.rs` scopes `chunks_exact_to_as_chunks` to `resident_paced_service_cost`; `tonal_warp.rs`, `tonal_warp/motion.rs` and `tonal_warp/motion/ownership/glides/hold.rs` scope `needless_range_loop` to one loop each. Both module roots are `#[cfg(test)]`. Removing the four insertions reproduces the original files byte-for-byte, including order, timing and assertions. Production code, dependencies, version, package recipe and Clippy policy are identical.
2. **Private assembly:** WI alone runs the native gates and assembles the one ZIP after all pass. [RE](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7920678951) independently verifies the original bytes. Record the new commit, tree and exact `git show -s --format=%cI HEAD` date in `READ-ME-FIRST.md`. Regenerate `SHA256SUMS.txt` including the new README digest, then measure the original ZIP and all three executable hashes. Do not reuse parent metadata or predict binary hashes.
3. **Publication complete** for the verified stable archive above. The private RC1 itself must never become a download.

### Final owner acceptance checklist

- [x] **WI — production:** native gates and private assembly complete. Archive digest correction tracked separately above.
- [x] **WI → RE — custody:** private delivery completed; identical retained bytes confirmed by independent machine hashes.
- [x] **RE — independent structural and payload verification:** 21 checks passed. Structural repack equivalence alone does not prove byte reproducibility.
- [x] **WI — native acceptance disposition:** owner accepted the measured scope and the three unverified cases above.
- [x] **Stable distribution:** public release, source tag, assets, rendered default README, lesson and all four approved screenshots verified.
- [x] **[Production website](https://daw.rizz.click/) activated 2026-12-21 21:43:23 UTC.** All 128 HTTPS files matched the staged build. HTTP redirect, ETag validation, audio ranges, the four approved screenshots, [tutorial](https://daw.rizz.click/tutorial.html), both download hashes and 28 Chromium layout checks passed. No 0.9.0 download links or coming-soon notices across 17 pages. Prior site and verified backup retained.

### Evidence applicability · pre-assembly parent `98411874`

- [Native failure](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7921445178): five Clippy diagnostics in test instrumentation. The gate failed. No package was staged and no archive or artifact checksum exists for this parent.
- [Native rerun](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7922819103): the serialized workspace run resolved the MSVC linker memory failure (2,400 passed, 75 ignored). Rune release tests passed 327 library + 498 Studio. Retain those results, fmt, perf, journeys, cleanroom, fault injection, both deny checks and 27/27 notice preflight as parent evidence. The extracted package still needs its own checks.
- [Physical evidence](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7923375813): parent release Studio on Realtek at 48 kHz / 480 frames played Night Market for 60 seconds with zero xruns, missed plans or clipping. Speaker/microphone verification, a committed 5.49 s take and 44.1 kHz device/rate persistence across restart passed. MIDI enumeration and connect/disconnect passed; Automap did not convey notes. A usable loopback or physical source is needed for note events and controller checks. The header stayed at `001.1` while the engine and cursor advanced; recheck on extraction. The one-minute demo does not qualify full-song playback or endpoint reconnect.
- Preserve the independent R8 score, Linux golden comparison, historical migration, Forge, tutorial and website evidence on their recorded revisions. No repeat studies. Do not report earlier tests as successor executions or assume equal executable hashes.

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
| Reviewed version/packaging input | `32f9520043d36896fac8fe92af4f9146bfcc7f94` | `ee04ccf9147f2028ffc1166a9b7c14e979640ebf` |
| Integrated version and package templates | `92bafe47fef74af6174264359853a73d04a5e129` | `1c657116d250f048fd25ad5f4e8a84145fccf968` |
| Standalone locked test roots | `58ae615e84271306fc58ba5b36c5be94d60ef025` | `df39025747d253c43e61eea9e73a120b5d21840f` |
| MIDI queue fence and cold expression ownership | `8131f4e213b95f4244a187a07ea673404c3af590` | `7e94be817d1b91a6b9e486d89eb4be794c61220e` |
| Launch guides and extracted payload gate | `a8cf7d4f9e88db72404b3806695887109be8b67c` | `ea8c271abf567b4c0f9be98aa83e796e734f6db7` |
| Studio version probe and native assembly instructions | `466fa76cde9a7d039190fb9fcac9e9a37debce07` | `ea8b6f6641c5eed1c184a020f57f3559f1cc53da` |
| RC1 pre-assembly parent: live Forge assignment and Browser guidance | `98411874427c608922ab8bd86458a50713a3e79d` | `2f93e242d104e2398c343412a2aa66e6e8af5408` |
| Designated RC1 successor: local timing-test lint scopes | `bf9d14212a4ae02e61f37876ee439ef79777c55a` | `e72b2f9fa9ba5834ae9ebdd53067686d8097be71` |
| Two-document extracted notice gate | `c7c8ae2c4c8ac9bcd9d8ffe386de62b56644f50a` | `f9308f60fb7782e7224ee0edc2c935b509c46618` |

Historical `rizzdaw-0.9.1-rc4-final-windows-x64.zip`: 88,154,251 bytes, recorded SHA-256 `f2958f1e81bb1ee81e73945a68ff31453131a59ec8a66ead8652f6e7aaed19e5`. Preserve as-is. The musician pin is a stable source exercise; the combined build adds the recovered device, session and packaging changes. Carry only compatible evidence across that boundary.

### Accepted workflows and RC1 deltas

- [Independent Round 8](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7913404410) accepted by owner at `05c1b29b`: **87.5/100**, up 15 points, daily-driver **YES**, six pass, two partial, zero exercise blockers. The actual song supersedes the planning estimates in [ROUND8.md](ROUND8.md). This was silent Linux, not physical playback or combined-source certification. Do not repeat production.
- [Paper Satellites](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7914069667) passed in Rune at `5662eda3` (dev profile, 0.9.1 label, running SHA-256 `732da9ba7cb3e0c72ea4111c73caa1b195a0a5c69922269bf4ce0ab1df3eeb18`). GUI alone from Empty, eight bars ending at tick 30720; pan points at 15360/19200/23040/26880, approximate pointer values. Save/reopen retained the mix. Five aligned stereo PCM24 WAVs at 48 kHz × 768,000 frames; master peak −12.17 dB, no clipping. No listening claim. Correct control: select preset then Apply to track. The earlier classic run does not count.
- [Forge correction verified](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7916685963) on RC1: 6 library + 2 Studio regressions, including all 128 factory presets, corrected 13 cutoffs and Long Chute glide, custom mapping, automation, history and reopen. [Independent review](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7916431261): 4 focused checks and 3 production RackInputs witnesses passed, including historical and inverted sweeps. Native f32 manual knob precision applies at assignment. No claim of arbitrary host bit parity. Loading an existing project preserves its saved rack.
- [RC1 vs R8 Linux comparison](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7920564521): 7/7 passed on the locked release build at `98411874`. Eight Studio WAVs byte-identical, zero differing samples across 153,600,000 stereo Float32 sample values. CLI master and save/reopen/re-render PCM bit-exact. Native Mix + stems took 14.62 s for 200 s of music. Separately, Collect and save restored relative references for all 62 media entries, including the imported PCM. After relocation, every old absolute location was unavailable, every media hash matched, cold reopen had zero warnings and the master remained bit-exact. Silent Linux evidence only. [Private golden fixture custody](ROUND8.md) stays with the authorized custodian.

### Retained engineering evidence

**Integrated corrections – focused checks passed.** `7e97cace` scopes checkpoint deduplication to the revision, `d1c9d4d5` resolves replacement parameters through custom live mappings, `e9ee7c19` rejects stale imports before Redo can be lost, `0334cba1` rejects decoded audio prepared for a different engine rate. `533512af` decouples in-place save permission from the device cache while keeping path, digest, file identity and session checks. These changes are outside the musician pin. The CLI, engine, DSP and persistence trees match that pin.

**Receipts.** [R8 locked Studio build and 12 focused successes](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7909349758), [composition including recovery 14/14 after moving TMPDIR outside the filtered path](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7910315985), [safety 7/7](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7910340264), [session 4/4](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7911076514), [debug fault suite 88/88](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7911321395). [Shared synthesis audit](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7908929243) matched two 192,000-frame stereo fixtures and 35/35 historical engine tests per pin. [Plugin validation correction](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7909191879) is separate from Desktop.

**Scope limits.** [Two Linux CLI builds](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7911858961) matched SHA-256. [Both standalone metadata checks](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7912570036) passed after 11 perf and 15 journeys path version corrections. Two repacks of a historical fixture matched; native 0.9.2 PE and ZIP identity remain open. [Forward migration](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7912703381) used genuine shipped Rose Quartz Starter/Full Mix (0.9.0) and Night Market (0.9.1) copies via 0.9.2 controller Save As. Reopened CLI renders matched direct renders byte-for-byte; originals and media unchanged. These are examples, not user projects. Verify rollback in original versions. [Original walkthrough](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7911378668) used [classic egui](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7911910545). Preserve that evidence separately. Require Rune Studio GUI-only completion; do not infer missing features from classic menus or count a CLI repair as success.

**Performance attribution.** Eight Pine Resin / Soft Focus parts at 48 kHz × 256, four-note chords every 24,000 frames with 18,000-frame gates. [Flat controls](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880501575) averaged 5.15–5.23 ms on the shared VM; bends averaged 6.83–7.50 ms. Wheel/pressure alone were inert on these patches. [Prior counters](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890127695) show release work was 65.32% of counted voice samples. Moving pitch invalidates the slot pitch conversion and each detuned carrier’s exact rate lookup even on those releases. The three-lane factory sounds use nonzero detune. The previous zero-detune optimization does not solve this workload. [Block control caching](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880464972) saved only 1.4–1.5% mean. No approximate pitch arithmetic, voice trimming or reduced automation resolution is authorized.

`task/092-bend-pair` `00962daea28a92879657e3968487e30a2905c8e6` tree `f9ece2bc2ab1ca28ec87c583f4b7498a92e0daed` remains isolated. [2/2 exact stereo checks](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7911352306): mean service improved 8.2% bend / 6.8% dense. Bend median 5.969 ms, dense median 6.005 ms, dense p99 increased 17.848 → 18.218 ms. Static longest burst increased 41 → 53. Reused 9,474,720 of 25,693,056 conversions (36.88%). These VM elapsed times are not device xruns.

`task/092-triplet-pair` `8d1489952e86db8a9d0cb5b7bc2f4a3ffa25b3b5` tree `23a38dd0e1212891ab9c28c3bf56d8fbf76d9b36` [passed 3/3](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7912151213) including exact coordinates, phase, stereo and allocation guard. Alternating 1,125 pairs after warmup: carrier → carrier + triplet, elapsed renderer time in ms. [Paired deltas](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7912154835) use individual block differences.

| Passage | Mean | p50 | p95 | p99 | Max | Misses / longest burst | Paired median saved / faster |
|---|---|---|---|---|---|---|---|
| Static | 3.973→3.946 | 3.855→3.833 | 4.699→4.699 | 5.110→5.077 | 14.812→14.586 | 8/2→8/1 | 12.82 µs / 625 |
| Bend | 4.839→4.540 | 4.736→4.412 | 5.657→5.333 | 6.344→6.028 | 14.594→17.143 | 294/26→56/4 | 315.04 µs / 1070 |
| Dense | 4.917→4.585 | 4.836→4.513 | 5.758→5.426 | 6.147→5.880 | 12.203→6.464 | 313/26→102/7 | 325.89 µs / 1094 |
| Staggered ensemble | 1.576→1.499 | 1.481→1.440 | 1.890→1.785 | 2.985→2.188 | 15.494→13.891 | 9/2→4/1 | 42.84 µs / 894 |

Within-run bend reduction is 6.18%. The same carrier arm changed by 2.574 ms between runs, well above the 0.299 ms paired difference. Wall timing cannot isolate scheduling, clocks or code layout. `task/092-expression-pair` `c158d2ab20dd3cc64398b1d4b8a7c208d39ae033` tree `72d28f5fc57c311bc1cb5033fed6c28e915157d8` [passed 2/2](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7913668973) including exact stereo, local via and allocator guard. Dense forward/reverse mean 5.514→4.666 / 5.532→4.686 ms, 1119/1125 wins each, misses 736→213 / 764→222. Mixed forward/reverse mean 1.642→1.458 / [1.633→1.435 ms](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7915873940), misses 0→2 / 0→0. These isolate an expression mask on top of the experimental triplet path. **Defer all three trials for RC1**: no shipping full-song bottleneck shown; mixed baseline already within budget. Test 48 kHz on the actual default period, including 256 frames where available; try 512 where supported if needed. Recommend only a measured stable configuration after full-song playback.

**Rollback update.** [Original-version Linux CLIs](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7912864976) built locked at `745e4ab7` and `251cba2f` each validated all three untouched backups. This closes the historical reader check; native Windows GUI rollback and media playback remain part of installation acceptance. Do not open the 0.9.2 saves in place of the backups.

### Inventory and retention

[branches.csv](branches.csv) records all 408 remote heads at the integration merge, including exact commit and tree IDs. 249 tips were ancestors of R8; the merge contains 257. [changes.csv](changes.csv) records 1,315 distinct commits: all 330 on the R8 side of the historical divergence, three further composed commits and 982 other post-baseline commits outside the merge. These are commits, not counts of features. The snapshot excludes prior historical ancestors, deleted refs, local drafts and subsequent changes. Later additions here are the `5662eda3` test correction, this documentation and [preview `35716b90`](https://github.com/mojomast/rizzdaw/tree/35716b90449d7ec9e2de14c68d8926af3bb206dd/website/preview-092). [inventory.py](inventory.py) consumes the frozen `git ls-remote --heads origin` snapshot, not a moving tip.

R8 lacked 30 historical commits. Merge parent `fadfa7ee` restores those plus two keyboard recovery corrections. `git rev-list --left-right --count 251cba2f...5662eda3` → `0 334`; `05c1b29b...5662eda3` → `0 34`. Of 15 Rune files changed by the editor branch relative to Round 7, 15 match R8 exactly; 13 match the combined source. `art.rs` exposes the label helper while keeping rename rejection; `ctxmenu.rs` combines multiline split details and right-aligned keyboard hints. Verify those views interactively. The other three conflict resolutions preserve request-bound New/Locate, stable endpoint identity in the picker and modal recovery. A former one-row geometry assertion would mis-test the new modal; `5662eda3` verifies vertical separation and horizontal dismiss clearance, and checks New's actual directory.

## Integration matrix

**V** Integrated and verified (only the named evidence scope); **I** Integrated awaiting verification; **R** Ready for integration; **B** Release blocker; **D** Deferred beyond 0.9.2. Earlier independent passes are retained at their measured scope. Source comparison alone never certifies runtime behavior. Unlisted branch-only additions default to D; historical evidence branches remain references.

| Implementation and source | Class | Retained evidence or required action |
|---|---|---|
| Round 7 native song, graphical automation, pattern drums, custom instruments, note groups, local/cross-clip paste, rehearsal, fixed-duration PCM and native export | V | [Independent GUI exercise](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7907176746): 17/17 reopened; 192,000 audible samples, 250/500 ms fades; sample-exact tempo Undo; four aligned 600,000-frame WAVs. Silent, short exercise only. |
| R8 full-length production, save, reopen and native delivery export | V | 945/945 notes, 1,088 drum hits, 80 bars at 96 BPM; 200 s master + seven stems. See Round 8 report above for limits. |
| MIDI monitor ownership | V | [5/5 on 8131f4e2](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7913550674): queued input, take preservation, Stop/refocus and cold CC121. Physical check remains. |
| Generated MIDI warnings, instrument titles and portal-free Ctrl+I | V | R8 D1–3: no stale warnings after tempo changes and Undo, Gold Finch → Balsa Hammer header and stem name followed, inline import opened without a portal. |
| Historical 18 intended / 17 stored | D | No reproduced event loss. D4 retained 945/945 through reopen; it does not reconstruct the historical gesture. Any actual loss reopens gate 4. |
| `rune-r7-editor` `09a3bdf5`, checks `abddc07b`, integrated via `d392e87d` | I | Rehearsal copying, shifting, anchored scaling, sounding selection and shared split clocks. Check stale choices, changed labels, edge fades and partial windows. |
| `rune-musician-flow` `a3169869` and `forge-studio-playable` `d505935b` selected changes | I | Keep grouped editing, chooser ownership, draft controls, step/chord timing, exact fade units and guarded rename. Verify Ctrl-arrow on combined build; reject wholesale replacement by earlier Windows lineage. |
| Welcome modal, device default/fallback, picker, UI density, project home, session rebuild and guarded Save As `fadfa7ee` | I | Retest keyboard isolation, dismissal without writes, actual recovery, Cancel/New/Open races, remembered hardware vs deliberate silence, missing device and Retry. Test reordering by identity. |
| Verified source bindings, bank portability, preset recall and stem rendering | V | RC1 Linux comparison retained five Forge identities, 945 notes, 1,088 drum hits, 176 clips, six automation points and the fixed PCM with fades. All eight outputs matched. |
| Windows hardware, installation and performance | V | [Parent physical run](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7923375813) and extracted-package closeout, limited to the measured scope above. |
| Integrated shared Forge controls and synthesis | I | Compare old sounds and bank round trips at common rates; isolate known cross-platform reference differences. `forge-plugin` `3313ec0d` and `forge-shared-ui` `bbb079b3` are audit references, not production imports. |
| Independent plugin UI, VST3 packaging, MSVC fixture work `583611e5`, new matrix, pressure, tuning and performance controls | D | No Desktop dependency demonstrated. Do not awaken QA for isolated plugin work. |
| Additional Windows editor/arrangement features, new studies and CLI recipes, `nl-rack-print-guard` `0e64de3e` expansions | D | Keep existing fail-closed unmapped-rack handling. Test unsafe replacement before adopting any new conversion path; demonstrated silent loss reopens gate 4. |
| `forge-dsp-warp` `50250b8e`, `rune-r7-research` `620765c0` unmerged experiments | D | Warp/crop, changed sinc workspace, unison optimization, PWM refinements, selected audition, freeze and stopped-tail experiments remain separate. [Research receipt](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7908363415) does not qualify Desktop. |
| Notices, packaging provenance and guide | V | Current extraction verified, both notice documents present. |
| Release version, compliance and reproducible artifacts | V | [Source accepted](../changes/CR-draft-092-release.md). Deterministic same-environment repeat and public download verified. |
| [Offline website and beginner song](https://github.com/mojomast/rizzdaw/tree/d6e4e12cbdbc7d4e6c8eb3e1ca67f71a281fe615/website/preview-092) | V | [Integrated preview](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7917838488) and stable site build checked. Four approved captures. Export overview shows the 32-bit default; lesson chooses 24-bit PCM. |

### Dependency delta at `5662eda3`

The workspace lockfile is unchanged from the historical candidate. Comparing parsed `experimental/rune/Cargo.lock` files by name and version gave 476 → 489 packages, zero removals and no source or checksum changes for the 476 common records. The sole new direct dependency in the Rune manifest is `midir = "=0.11.2"` (MIT). All 13 added cached registry archives matched their SHA-256 lockfile checksums. The additional records are `android-build`, `core-foundation` 0.10.1, `coremidi`, `coremidi-sys`, `dlopen2`, `glob`, `java-locator`, `jni-min-helper`, `process_path`, `winapi` and the two Windows GNU architecture packages. These are multi-platform lock records; the notice policy targets `x86_64-pc-windows-msvc`.

`midir`'s archived license begins “Copyright (c) 2015 Patrick Reisert and the RtMidi contributors”. [Both locked graphs passed license, bans and advisory scans](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7915827627) at `c793077c`. The actual extraction must contain the classic notice rows and a separate Rune notice with BSL, Anomaly and the full midir grant.

## Historical assignments and original criteria (superseded by the final disposition above)

1. **Linux:** reconcile native and receiver evidence against the designated source and original archive hash.
2. **[Release Engineering](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7923668375):** [receiver expectations updated](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7923681658). Use `receiver_verify_092.py` at `f7cb5bae` externally with successor commit, tree and exact offset date above, inventory expectations below, `--checker` from `c7c8ae2c` and `--zip-tool` from `bf9d1421`. Reject parent provenance. Migration and original-reader rollback are closed.
3. **[Windows Integrator](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7923668336):** run the mandatory gates on the designated successor. On success proceed directly as sole private ZIP producer, handoff initiator and native acceptance owner.
4. **[Shared Interface](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7917838488):** private integrated preview delivered; closed. [Separate website handoff](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7920710766) `0c6c7079ddcbf8eb7d5a9cdda3168385ab53d47c` adds only the two preview pages, stylesheet changes and four approved captures to `d6e4e12c`. No deployment.
5. **[Forge Plugin](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7916431261):** assignment review closed. No VST3 release dependency.
6. **[Windows QA](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7907999554):** suspended. No polling, standby, testing or additional usage without specific owner authorization.

## Fixed exit criteria

1. **Accepted:** independent Round 8 assessment on the named exercise, with comparable scoring and explicit listening conditions.
2. **Native production, export and custody inventory accepted.** Project, report, diary, derived MIDI and MP3 delivered privately. Lossless master, seven stems and verification package retained on the authorized machine, available on request.
3. **Linux migration, original-reader checks and RC1 relocation passed.** Windows install, recovery and historical copy evidence recorded above.
4. **No demonstrated unresolved data loss or incorrect audio.** Linux golden parity passed; reopen only on a concrete failure.
5. Document CPU, OS, interface, backend, sample rate, buffer, track load, callback timing and underruns during dense full-song playback. Require stable playback without audible dropouts at the supported configuration.
6. Windows native build, physical acceptance and consolidated independent package verification.
7. Both package roots locked; versions, dependencies, advisories, notices, integrity, reproducibility and install/rollback verified.
8. **Beginner export accepted; documentation published.** Stable 0.9.2 downloads verified on GitHub.

## Historical private Windows assembly runbook — completed, do not repeat

The source recipe projects **517 files including SHA256SUMS.txt**, 516 hash rows: 510 tracked inputs plus three executables, two notices and the rendered README. Expected SHA-256 of sorted file names only (case-sensitive, UTF-8, `/`, one LF after each, no directory entries) is `5a10e4d12fd7678944da7ad1130103415947dcc595a9849ffdea1b1854a8146d`. Compare with the actual extraction; this is not the ZIP digest. For the extra notice gate run `python -B <external-verifier> <clean-extraction> --desktop-092` using `docs/handoff/check_rune_notices.py` from `c7c8ae2c` outside the build tree.

Use a clean full native x64 MSVC checkout, Rust 1.100.1, Python 3.12+, cargo-deny and cargo-about 0.9.3. Set `RC_COMMIT` and `RC_TREE` externally to the designated full hashes; never infer approval from a branch tip. Set `RC_DIR` to a **new**, absolute, private folder outside the checkout on the same volume. No existing ZIP path. Record the tool versions. Run from repository root in PowerShell. Retain passing gate results for the identical pin; `check.ps1` already includes debug fault injection. The separate Rune workspace needs its own coverage.

```powershell
$ErrorActionPreference = 'Stop'
function Checked { if ($LASTEXITCODE -ne 0) { throw "Exit $LASTEXITCODE" } }
function VerifySource {
    $rev = git rev-parse HEAD; Checked
    $tree = git rev-parse 'HEAD^{tree}'; Checked
    $dirty = git status --porcelain; Checked
    if ($dirty -or $rev -ne $env:RC_COMMIT -or $tree -ne $env:RC_TREE) { throw 'Unexpected source' }
}
VerifySource
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1; Checked
cargo deny --manifest-path experimental/rune/Cargo.toml check --config deny.toml licenses bans advisories; Checked
cargo test --locked --release --manifest-path experimental/rune/Cargo.toml --lib --bin studio -- --test-threads=1; Checked
VerifySource
$dir = (New-Item -ItemType Directory -Path $env:RC_DIR).FullName
$payload = Join-Path $dir 'payload'
$zip = Join-Path $dir 'rizzdaw-0.9.2-rc1-windows-x64.zip'
$repeat = Join-Path $dir 'verify-only.zip'
$clean = Join-Path $dir 'Clean extraction'
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package.ps1 -Variant rc1 -Destination $payload; Checked
VerifySource
python -B scripts/zip_package.py $payload $zip; Checked
python -B scripts/zip_package.py $payload $repeat; Checked
if ((Get-FileHash $zip).Hash -ne (Get-FileHash $repeat).Hash) { throw 'Repack mismatch' }
@'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    names = z.namelist()
    if z.testzip() or len(names) != len({n.casefold() for n in names}):
        sys.exit('Damaged ZIP or duplicate path')
    for entry in z.infolist():
        n = entry.filename
        if ('\\' in n or ':' in n or entry.date_time != (2026,1,1,0,0,0)
                or any(p in ('', '.', '..') for p in n.removesuffix('/').split('/'))):
            sys.exit('Unexpected ZIP entry: ' + n)
'@ | python -B - $zip; Checked
Expand-Archive -LiteralPath $zip -DestinationPath $clean
foreach ($name in 'studio.exe','rizzdaw.exe','rizzdaw-cli.exe') {
    $base = if ($name -eq 'studio.exe') { 'target/rune-package' } else { 'target' }
    $built = Get-FileHash "$base/x86_64-pc-windows-msvc/release/$name"
    $received = Get-FileHash (Join-Path $clean $name)
    if ($built.Hash -ne $received.Hash) { throw "Wrong executable: $name" }
    $received
}
$doc = Get-Content -Raw -LiteralPath (Join-Path $clean 'READ-ME-FIRST.md')
$date = git show -s --format='%cI' HEAD; Checked
foreach ($value in $env:RC_COMMIT,$env:RC_TREE,$date,'RizzDAW 0.9.2','Variant: rc1','Not a public release.') {
    if (!$doc.Contains($value)) { throw 'Wrong package provenance' }
}
python -B docs/handoff/check_rune_notices.py $clean --desktop-092; Checked
python -B docs/handoff/smoke_092_cli.py $clean --expect-version 0.9.2; Checked
Get-FileHash $zip
(Get-Item $zip).Length
Start-Process -FilePath (Join-Path $clean 'studio.exe') -WorkingDirectory $clean -PassThru
```

Record process path, Welcome version, **File → Export / output… → Mix + stems**, then save a working copy, close, relaunch the same extracted program and check reopen, output preference and playback. Hash the original bytes, never normalized PE bytes. Two ZIPs of the same payload test the container only. For independent reproduction run `scripts/package.ps1 -Variant rc1 -Destination <new-private-verification-directory>` in an isolated clean build of the same pin. Compare SHA256SUMS rows and raw executable hashes and explain any differences. Only one ZIP is the candidate. Check rejection of missing midir credit and row on disposable notice copies. Stop on failure; no publication step.

## Verification constraints

Windows Integrator owns native `scripts/check.ps1` and the separate Rune gates. Keep existing build caches and bounded parallelism; use `CARGO_BUILD_JOBS=1` for the memory-constrained native run. The full workspace Clippy invocation remains `cargo clippy --workspace --all-targets -- -D warnings`. No step selection, policy change or warning waiver. Linux source review is separate from the native gate. No new dependencies requested. Clean-room attestation: I did not access forbidden sources (§0.2).
