# RizzDAW · rolling engineering queue

[Live inbox](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091) · [Receipt protocol](091-next-wave.md#assignment-receipts) · [Earlier claims and results](https://github.com/mojomast/rizzdaw/blob/2687dfaddee9ae474d53e67eaf55cd3680b81180/docs/handoff/091-queue.md) · [One C1 checklist](091-convergence.md)

**Standing self-dispatch.** One primary per role. A newer valid claim takes precedence over the snapshot. Take the first eligible READY at completion/blockage; a runnable consumer handoff can preempt at that boundary. If blocked use the independent fallback. No owner wait. Issue one `ACK <ID> <receiver role> <full source SHA> STARTED` or `BLOCKED — reason` on the section PR only at actual start or blockage. ACTIVE means assigned; only a receiver receipt confirms start. Skip existing results, preserve branches and unpublished work. Keep ≥3 ready plus one fallback per role. Refill at each handoff, immediately below two.

First alias is receipt source; other aliases are available inputs. Each READY can start from those inputs alone, even if another row is blocked. Build on your own compatible successor, reporting parent, changes, focused checks and runnable pin. Keep the shared implementation; host routing, focus, publication and history stay in the adapter. No merges, tags, rewrites, distribution or packaging cycle. Frozen C1 `251cba2f` / `f2958f1e…19e5` and PUBLICATION HOLD stand. RizzForge suspended.

### Input pins

| Alias | Exact SHA / dependency |
|---|---|
| U | `1422144e4304af85f890e97ca8edafc51b34de18` playable Studio, track switch and stale audition |
| F | `876a0d09c7c2278dffa0e8f53c49e2d13cc4ce82` Plugin through matrix caption fix |
| P | `e0da27f37dcb7276e1cc45482063bb20cb7c91c6` [PL-PICKER-13 delivered](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7866717413); exact I VM, no reference UI, engine or DSP change |
| H | `3581ba0926ecc1287d49d732d005d1894cfc5c4a` [PL-ENTRY-14 + corrective picker](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7867119236); P rejected, do not re-run it |
| B | `1901ee633d3c4018c357739429c1eff74264119a` Prism, Colors phase and fold tools |
| O | `8c0ff722a70bd5d738dff5e6d519d4a3d7a3083a` RE through portable name resolver |
| I | `2bfc53a2c666cf5bb0768a00480adf13762c2a68` [final shared implementation](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7866610676), VM `9d7906045a30e9ba1e16c38b24eed70fa51e5203` only; reference UI is behavioral evidence |
| Z | `5dde374f8c07a78a4105e239e4dd97ac9096633d` RE tools + corrected admission review |
| Y | `e8ab9879092a65b41488d7e96f067fed5d226bfe` [five portable edited-patch fixtures](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7866786682) |
| G | `3b0be31222635915ecf9b280ac5a2055e3bb75f8` [Prism v1 patch](https://github.com/mojomast/rizzdaw/blob/3b0be31222635915ecf9b280ac5a2055e3bb75f8/crates/rizz-engine/examples/lab/prism.patch.json) and Lab screen |
| X | `580653f93fdc9de493ab85232f58f433eead8946` [accepted native CLI + engine](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7866967540); QA-RACK-19 closed |
| K | `ddf803fa6724d669e1c4bb686829b49752ced847` rejected CLI guard, negative control only |
| N | `e0045cf365cb2fd4ed608a96919b8f95aba7fe9c` sequencer / telemetry and pre-guard control |
| S | `7336051e0a9ec8ea336675f841c773e2e9dce5b5` original bound Studio editor |
| T | `8bd5097a4735f4d2995a71c119b67d812aaa8df8` first playable test lineage |
| W | `6196e56ed10f8f8e0c94943e51b98c876b12ab3f` canonical live engine control |
| J | `b2d7f21d4bb81731b7752a34169112737673a508` adopted pedal fix |
| A | `ffc99d7f5d6ab2440b776a45a7d39172ae24b553` [Lab examples and musical evidence](https://github.com/mojomast/rizzdaw/blob/ffc99d7f5d6ab2440b776a45a7d39172ae24b553/docs/evidence/forge-lab.md) |
| M | `c25af0a077c43aa63b4f1d87abb117c097a25ade` MIDI editor |
| C | `251cba2fcef174b59c52d2cba01e2ea59245409e` frozen, read-only |

### Windows Integrator · #8

Own `task/forge-studio-playable`, Rune Studio mount and journeys, **-j4 max**. Authorized now to pursue VST3 feature parity. Preserve one editor session, draft and audition worker and the original consumer branch. Each section uses I directly, no dependency on earlier section UI. Demonstrate real track changes, audible-path preview, cancel and Apply once, undo and reload. Target 1080p/1440p plus compact smoke. Owner session preempts only when available.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| WI-PICKER-12 | ACTIVE | U+I | Supersedes WI-BROWSE-03 on new pins. Search 128 presets, keyboard focus and preview, no activation from empty Enter or unfocused arrows; preserve selection through filter and compact scroll. | QA + Interface |
| WI-ADSR-13 | READY | U+I | Supersedes WI-ENV-07. Mount ENV1 curve and ADSR edits; verify attack/release preview and cancellation without orphan notes. | QA |
| WI-FILTER-14 | READY | U+I | Bind cutoff, resonance, mode and response with units; check inactive state and safe reset at compact width. | QA |
| WI-OSC-15 | READY | U+I | Independent A/B table, frame, level and stack edits; check detune identity, no sibling change. | QA |
| WI-LFO-16 | READY | U+I | Free/sync, division and origin within the draft; preserve exact choices and booleans through reload. | QA |
| WI-MATRIX-17 | READY | U+I | Supersedes WI-MOD-08. Route velocity via wheel to frame, adjust depth, remove/revert; protect full matrix and retain unrelated routes. | QA |
| WI-ENTRY-18 | READY | U+I | Supersedes WI-KEYS-04. Run seven-control accessibility vectors through Rune focus; malformed retry, same-value correction, blur cancellation and Escape to chrome. | Interface |
| WI-SCORE-10 | READY | T+A | Reopen applied patch using native track binding, render 0 and 32 pre-mixer; compare reference samples or locate first mismatch. | Linux |
| WI-WIRE-19 | READY | U+Y | Load Y through Studio draft and audition binding, commit/reopen the via-depth patch, prove 0.75 decodes once to 0.5 and identity survives. | RE + Plugin |
| WI-LINT-11 | READY | T | Address remaining strict Clippy findings in owned playable lineage, including consumer files in that worktree only; check input journey remains intact. | QA |
| WI-ROLL-05 | READY | S | Move and resize notes across snap boundaries, cancel and undo; fix reproducible focus or selection loss. | QA |
| WI-LAYOUT-06 | READY | S | Long titles and sticky actions in original dock, prevent clipped controls at short heights. | QA |
| WI-FIND-09 | FALLBACK | S | Sample browser empty filtered list: reachable clear/reset, first result keyboard focus and no stale audition. | QA |

### Windows Verification · #7

Independent native evidence and disposable fixtures only. Prefer released successors at boundaries. Separate simulated input, actual host routing and physical listening. No historic sweeps.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| QA-PICKER-25 | ACTIVE | H+I | Supersedes QA-PICKER-24. Standalone fmt, real modifiers, plain Escape, focus return after row selection and compact search; separately exercise exact-entry retry and blur. | Plugin |
| QA-LOOP-18 | READY | N | [Complete missing overlap evidence only](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7867159285): identical pitch across wrap, stop, undo, reopen, actual note balance. | Linux |
| QA-MOVE-26 | READY | N | Drag clips between tracks with overlapping automation, inspect destination FX, undo and reopen; check original lane offsets. | Linux |
| QA-MIDI-27 | READY | N | MIDI file with running status and mixed velocity-zero note-offs: import, transpose selection, export, compare timestamps and orphan keys. | Linux |
| QA-SWITCH-20 | READY | U | Alternate instrument tracks during preview preparation with distinct edits. Invalidate one via removal; verify no stale audio or incorrect history using native handlers. | Integrator |
| QA-PRESET-21 | READY | F | Round-trip an edited portable preset between two independent loaded modules. Reject truncated input without changing active sound; compare canonical recipe and playback. | Plugin + RE |
| QA-PRINT-22 | READY | N | Step-sequence accents and gate lengths through non-rack print, save/reopen and reprint. Check seed, score and tail identity under track FX. | Linux |
| QA-CLIP-23 | FALLBACK | N | Split and slip a faded recorded clip, undo after duplication and reopen; compare original media hashes and exact source offsets. | Linux |

### Forge Plugin · #6

Own `task/forge-plugin`, VST3 host adapters, native editor and host fixtures. Preserve Option A, legacy state and parameter identities. No audio-thread patch preparation.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| PL-WARM-22 | ACTIVE | F | [Reproduce 47-frame residual](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7867081783). Separate fresh and warm, playing and stopped; fix reset if stale, retain live automation and smoothing continuity. | QA |
| PL-UNITS-15 | READY | F+I | Fix host getParamValueByString for descriptor units including 1.25 kHz; round-trip displayed strings, preserve bare-number semantics, reject invalid units without output write. | QA |
| PL-WIRE-20 | READY | P+Y | Take Y through replacement and state recall, inspect actual via and depth, then reject damaged routes without replacing the edited instance. | RE + Integrator |
| PL-TOUCH-16 | READY | F | Complete a musical edit while resizing across layout thresholds. Verify capture and balanced end on view loss, no wrong destination after reflow. | QA |
| PL-RECALL-17 | READY | F | During sustained playback load an edited route-bearing preset. Prove no stale route writes or stranded note on stop, same-history restart on clean instance. | Linux + QA |
| PL-TAB-18 | READY | F | Restore the last reachable instrument section and scroll position on view recreation per instance; clamp after resize, never serialize UI into the patch. | QA |
| PL-HOST-08 | BLOCKED | F | Additional approved commercial host required. Check resize, automation playback and project reopening on actual host. | QA |
| PL-NAME-19 | FALLBACK | F | Make identical preset display names unambiguous in the local chooser; preserve UTF-8, selected file and dirty state across cancel. | Interface |

### Shared Forge Interface · #8

Own `task/forge-shared-ui`, shared VM and reference harness. Ship compact/expanded geometry, logical focus, labels, safe reset and cancel vectors. Use existing synthesis and descriptors. Consumers own native input and publication.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| IF-VOICE-08 | ACTIVE | I | Poly/mono/legato, limit and glide time/type/legato-only states. Bass-to-lead edit and reset preserving unrelated modulation. | Both hosts |
| IF-MACRO-09 | READY | I | Performance macro strip over existing mappings; display destinations/ranges, normalized endpoints, unmapped state and reversible edits. | Both hosts |
| IF-ENV-10 | READY | I | Reuse envelope section for ENV2/3. Select independent targets, visualize assigned routes, reset only current envelope. | Both hosts |
| IF-STACK-11 | READY | I | Extend existing unison controls with a per-lane tuning and stereo spread display bound to canonical stack values, including single-lane and zero detune. | Both hosts |
| IF-MATRIX-12 | READY | I | Inspect routes by destination; jump to the original row without reordering or losing via/depth overrides; recover focus after deletion. | Both hosts |
| IF-SHAPE-13 | FALLBACK | I | Accessible shape chooser with compact cycle preview and spoken free/sync labels, supporting disabled shapes without mutation. | Both hosts |

### Release Engineering · #9

Own offline tooling and adversarial consumer fixtures on the RE branch. Use existing checkers; no C1 package creation, rebuild or redistribution. Every READY works from supplied inputs without a future binary.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| RE-SCORE-21 | ACTIVE | Z+U | Build an offline interchange oracle for native score export: simultaneous off/on order, tied note across tempo edge, nonzero clip start. Distinguish rounding from dropped notes and duplicate attacks. | Integrator + Linux |
| RE-TOOLS-22 | READY | Z+F | Extend module inventory with synthetic PE import changes for Windows architecture and delay-loaded dependencies. Distinguish missing runtime from optional system modules; reject stale platform claims. | Plugin + QA |
| RE-UNITS-23 | READY | O+H | Generate consumer-loadable normalized/plain/display vectors across octave edges and rounding cutovers, including comma decimal and wrong units; identify lossy round trips. | Both hosts |
| RE-PRINT-24 | READY | O+X | Track render-key invalidation across moved project media, changed automation, disabled macros and reordered metadata. Supply minimal repro projects for stale-key reuse versus false invalidation. | Linux |
| RE-DICT-25 | READY | O+I | Build an executable compatibility check on matrix source/destination strings versus actual recipe loader: unsupported combinations, disabled slots, via targets and renamed aliases. | Interface |
| RE-TEMPO-26 | READY | O+N | Export and re-import a tempo-map MIDI exchange fixture; distinguish PPQ rescaling from tempo drift and verify surviving events at discontinuities. | QA |
| RE-HISTORY-27 | READY | O+F | Build a compact PCM first-mismatch analyzer for paired native traces. Detect bounded smoother versus persistent divergence, signed zeros, channel swaps and missing first samples. | QA + Plugin |
| RE-ATOMIC-28 | READY | O+U | Test the preset interchange file lifecycle for concurrent overwrite, interrupted replace and stale selected identities using disposable fixtures; expose failing transitions to host owners. | Both hosts |
| RE-C1-07 | BLOCKED | C | New owner dispositions or genuine residual QA evidence only. Reconcile delta with existing gate, retain private notes restrictions. | Linux |
| RE-PORTNAME-29 | FALLBACK | O+I | Preserve original preset display name through safe-filename export and import: enforce stable repeated export for combining marks, reserved roots and case aliases. | Both hosts |

### Linux Coordinator · #2

Own isolated engine, CLI guard and Lab work. Preserve legacy playback. Serialize builds/renders; 6/11 GiB admission and 4 GiB reserve. Private audio only. Keep three ready even excluding work temporarily held by disk admission.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| LX-BASS-23 | ACTIVE | B | Preserve the Estuary Glass opening in mono; compare stack changes against exact original, quantify side loss, peak and listen matched. | Interface |
| LX-ENV-24 | READY | B | Compare matched envelope attacks, decay curves and held-note retrigger modes. Measure 10–90% rise, sustain and release. | Both hosts |
| LX-DRIVE-25 | READY | B | Play a velocity riff into ladder vs low-pass drive. Isolate saturation from filter gain, overs, side effects on transients. | Interface |
| LX-MOTION-26 | READY | B | Measure modulation rate and depth integrity on synced and rapid stepped control streams with spectral calibration. | Plugin |
| LX-LOAD-27 | READY | B | Compare polyphonic callback cost and deadline misses at fixed patch and varying voice count, isolate oscillator stack versus control cost. | Both hosts |
| LX-METER-16 | READY | N | Map rack virtual stages to owners. Independent two-strip peak reduction, bypass/removal reset and unchanged rendered audio. | RE + QA |
| LX-ARR-10 | READY | N | Arrangement duplicate with automation and loop-boundary endings. Check undo and reopened event positions. | QA |
| LX-GRID-13 | READY | W+A | Extend clock correction to actual playback gaps using PL-CLOCK results; compare paired callback cost and legacy onset. | Plugin |
| LX-ROLL-09 | FALLBACK | M | Isolate piano-roll collision and drag cancellation via the source fixture, including single undo and focus return. | QA |

### Reconciliation · retained results

- QA-RACK-19 closed QA-RACK-16 and LX-RACK-15 on X. K failed at dormant binding; N lacked active refusal. Separate LX-MAP-20 mapped stale-key regression passed on Linux at `59c3b0f0836b5ea553c368a8263821cf0634a519`. LX-NOTE-06 and LX-MOD-07 passed 3 guarded fixtures on J. QA-MUSIC-17 routed to PL-WARM-22. P failed native modifier fixture and standalone formatting; [corrected diagnosis](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7867062039) retained. H already includes PL-KEY-21 scope, no duplicate development.
- LX-PRISM-14, LX-FOLD-21 and LX-PHASE-22 delivered at B. RE-STATE-14, RE-BUNDLE-15, RE-PAIR-16, RE-REPLAY-17, RE-ROUTES-20 and fallback RE-PATH-18 delivered through O. Use these tools directly rather than regenerating the original checks.

- Final I tree confirmed inside Plugin P and [Studio VM import](https://github.com/mojomast/rizzdaw/commit/bebb9878be97e56e219c35e46558c6813923d547); native Studio picker evidence is separate. RE-INTEROP-13 delivered Y (24/24 offline, both evidence hashes matched). RE-BIND-19 static approval at `3c8c6e0a237b1a0528b8b2b614a7e7dbe9dbf07b`, review hash matched. [LX-TONE-17](https://github.com/mojomast/rizzdaw/blob/3be92d0c4f515d8f1a5f8c45c87785de569eb93a/docs/evidence/forge-lab.md#cross-check-against-actual-audio-and-callback-limits) also answered LX-EDGE-18 and LX-QHEAD-19 with the same replay.

- Studio [WI-STUDIO-01](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7861404542) and [WI-TRACK-02](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7861853704) delivered through U, 230 Windows tests reported. QA's earlier T journey used simulated native input, not physical audio. Preserve the loose-tab and strict lint findings.
- Interface IF-FILTER-02, IF-OSC-03, IF-PEAK-07, IF-LFO-04 and IF-MOD-05 consumed on Plugin lineage. [IF-SEARCH-06 and IF-A11Y-07](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7866610676) delivered on I. Retire 5907fe28, e8d3453e and transient reviews. Native focus, OS access and both consumer integrations still require host proof.
- Plugin [rotary](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7861675725), [portable](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7861821201), GDI, search, clock trace, ENV and lifecycle work delivered. Native follow-ups through [F](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7865770799) supersede earlier partial pins for proven cases only. [Unit parsing](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7866688698) remains open.
- QA-NOTES-14 [supplement accepted](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7862047358), [QA-REF-11](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861910538) local Windows 2/2, QA-SESSION-05, QA-G7-06 and QA-KEY-09 accepted in bounded scope. [QA-RACK-16 failed K](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861887485); superseding X awaits proof. Preserve G1 listening, A6, Q4, V13 and K4 boundaries.
- RE-ROUTE-10, RE-AUDIO-11, RE-AUTO-06, RE-SCOPE-09 and fallback RE-PROV-08 delivered. [RE-RACK-12 bypass approval revoked](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7861978689). Full binding review is a new question.
- Open PRs #3 and #5 retain their existing planning and evidence scope. No new engineering claim there. #2 coordinates across #6–9 and the separate Studio, rack guard, handoff and Lab branches.
