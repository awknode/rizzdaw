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
| I | `2bfc53a2c666cf5bb0768a00480adf13762c2a68` [final shared implementation](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7866610676), VM `9d7906045a30e9ba1e16c38b24eed70fa51e5203` only; reference UI is behavioral evidence |
| Z | `5dde374f8c07a78a4105e239e4dd97ac9096633d` RE tools + corrected admission review |
| Y | `e8ab9879092a65b41488d7e96f067fed5d226bfe` [five portable edited-patch fixtures](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7866786682) |
| G | `3b0be31222635915ecf9b280ac5a2055e3bb75f8` [Prism v1 patch](https://github.com/mojomast/rizzdaw/blob/3b0be31222635915ecf9b280ac5a2055e3bb75f8/crates/rizz-engine/examples/lab/prism.patch.json) and Lab screen |
| X | `580653f93fdc9de493ab85232f58f433eead8946` isolated rack binding successor, requires independent verification |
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
| QA-MUSIC-17 | ACTIVE | F | Build a sound across oscillator, ENV, filter, sync LFO and matrix. Reverse-restore clean and edited instances; compare same-history PCM, report first lost edit. | Plugin |
| QA-RACK-19 | READY | X+K+N | [Priority successor](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7866706334): same new fixture on N must fail active reason, K bypass, X must pass including save→verify→regenerate→compile→render. | Linux + RE |
| QA-PICKER-24 | READY | P+I | Verify native browser keyboard focus and saved selection: no activation from empty Enter or after focus leaves, reverse Tab escape and repeated activation; compare exact VM vector behavior. | Plugin |
| QA-LOOP-18 | READY | N | Overlapping loop-wrap notes, stop, undo and reopen; inspect scheduled offs, silence after release and absence of doubled starts. | Linux |
| QA-SWITCH-20 | READY | U | Alternate instrument tracks during preview preparation with distinct edits. Invalidate one via removal; verify no stale audio or incorrect history using native handlers. | Integrator |
| QA-PRESET-21 | READY | F | Round-trip an edited portable preset between two independent loaded modules. Reject truncated input without changing active sound; compare canonical recipe and playback. | Plugin + RE |
| QA-PRINT-22 | READY | N | Step-sequence accents and gate lengths through non-rack print, save/reopen and reprint. Check seed, score and tail identity under track FX. | Linux |
| QA-CLIP-23 | FALLBACK | N | Split and slip a faded recorded clip, undo after duplication and reopen; compare original media hashes and exact source offsets. | Linux |

### Forge Plugin · #6

Own `task/forge-plugin`, VST3 host adapters, native editor and host fixtures. Preserve Option A, legacy state and parameter identities. No audio-thread patch preparation.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| PL-ENTRY-14 | ACTIVE | P+I | Canonical rotary exact entry, invalid retry with same-value clearing, blur cancel, Tab wrap, Escape egress and balanced gestures. Exercise all seven vectors. | QA |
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
| RE-STATE-14 | ACTIVE | Z+F | Generate legacy/current preset-container migration controls including old program identity, unknown version, corrupt length and wrong class. Feed import fixtures; check rejection is atomic. | Plugin |
| RE-BUNDLE-15 | READY | Z | Classify reproducibility differences using synthetic PE/ZIP pairs. Distinguish timestamp, order, permissions and actual payload drift, including nested mutations. Never normalize shipping bytes. | Linux |
| RE-PAIR-16 | READY | Z+U+F | Compare consumer section capabilities to shared descriptors; locate missing or misbound destinations, scales and unsupported controls. Include swapped index and bad taper controls. | Both hosts |
| RE-REPLAY-17 | READY | Z+A | Minimize failing musical schedules to a replayable prefix with preserved note IDs, pedal state and tempo context. Validate on synthetic dropped-off and shifted event failures. | QA + Linux |
| RE-ROUTES-20 | READY | Z+F | Build preset interchange negatives for duplicate destinations, missing via sources and out-of-range depths. Verify loader diagnostics and unchanged active recipe using existing fixtures. | Plugin |
| RE-SCORE-21 | READY | Z+U | Build an offline interchange oracle for native score export: simultaneous off/on order, tied note across tempo edge, nonzero clip start. Distinguish rounding from dropped notes and duplicate attacks. | Integrator + Linux |
| RE-TOOLS-22 | READY | Z+F | Extend module inventory with synthetic PE import changes for Windows architecture and delay-loaded dependencies. Distinguish missing runtime from optional system modules; reject stale platform claims. | Plugin + QA |
| RE-C1-07 | BLOCKED | C | New owner dispositions or genuine residual QA evidence only. Reconcile delta with existing gate, retain private notes restrictions. | Linux |
| RE-PATH-18 | FALLBACK | Z | Portable preset filename safety: Windows reserved names, trailing dots, case and Unicode collisions. Resolve deterministically without overwriting source files. | Both hosts |

### Linux Coordinator · #2

Own isolated engine, CLI guard and Lab work. Preserve legacy playback. Serialize builds/renders; 6/11 GiB admission and 4 GiB reserve. Private audio only. Keep three ready even excluding work temporarily held by disk admission.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| LX-RACK-15 | BLOCKED | N+K+X | [Linux owner](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7861686862). X passed [static RE review](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7866836287); execution pending QA-RACK-19. Keep K rejected. | RE + QA |
| LX-PRISM-14 | ACTIVE | W+G | Velocity-scaled stepped motion, centered bass plus stereo harmonic answer. Check soft/hard notes, mono fold, recall and route-off control. Three schemas passed; rendering pending admission. | Interface + owner |
| LX-MAP-20 | READY | X | Extend the rack conversion fixture with an explicitly mapped, bypassed valid shape and a missing/invalid mapping control; retain normal activation semantics. | QA + RE |
| LX-FOLD-21 | READY | A | Use retained raw and matched Colors arrangements to identify bass cancellations on mono fold, compare narrow and spread passages, retain timestamped controls. | Interface |
| LX-PHASE-22 | READY | A | Derive the per-note off-grid residual floor using coherent synthetic sine and known legal overtones against existing captured spectra. Separate filter residual from candidate alias claims. | Plugin |
| LX-METER-16 | READY | N | Map rack virtual stages to owners. Independent two-strip peak reduction, bypass/removal reset and unchanged rendered audio. | RE + QA |
| LX-NOTE-06 | READY | J | Dense pedal, re-ID, steal and panic at callback edges. Check retirement and render identity at 1/8/32 voices. | Plugin |
| LX-MOD-07 | READY | W | Interrupted ramp with fresh voice halfway, envelope timing and transfer. Verify units and sample continuity. | Interface |
| LX-ARR-10 | READY | N | Arrangement duplicate with automation and loop-boundary endings. Check undo and reopened event positions. | QA |
| LX-GRID-13 | READY | W+A | Extend clock correction to actual playback gaps using PL-CLOCK results; compare paired callback cost and legacy onset. | Plugin |
| LX-ROLL-09 | FALLBACK | M | Isolate piano-roll collision and drag cancellation via the source fixture, including single undo and focus return. | QA |

### Reconciliation · retained results

- Final I tree confirmed inside Plugin P and [Studio VM import](https://github.com/mojomast/rizzdaw/commit/bebb9878be97e56e219c35e46558c6813923d547); native Studio picker evidence is separate. RE-INTEROP-13 delivered Y (24/24 offline, both evidence hashes matched). RE-BIND-19 static approval at `3c8c6e0a237b1a0528b8b2b614a7e7dbe9dbf07b`, review hash matched. [LX-TONE-17](https://github.com/mojomast/rizzdaw/blob/3be92d0c4f515d8f1a5f8c45c87785de569eb93a/docs/evidence/forge-lab.md#cross-check-against-actual-audio-and-callback-limits) also answered LX-EDGE-18 and LX-QHEAD-19 with the same replay.

- Studio [WI-STUDIO-01](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7861404542) and [WI-TRACK-02](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7861853704) delivered through U, 230 Windows tests reported. QA's earlier T journey used simulated native input, not physical audio. Preserve the loose-tab and strict lint findings.
- Interface IF-FILTER-02, IF-OSC-03, IF-PEAK-07, IF-LFO-04 and IF-MOD-05 consumed on Plugin lineage. [IF-SEARCH-06 and IF-A11Y-07](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7866610676) delivered on I. Retire 5907fe28, e8d3453e and transient reviews. Native focus, OS access and both consumer integrations still require host proof.
- Plugin [rotary](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7861675725), [portable](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7861821201), GDI, search, clock trace, ENV and lifecycle work delivered. Native follow-ups through [F](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7865770799) supersede earlier partial pins for proven cases only. [Unit parsing](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7866688698) remains open.
- QA-NOTES-14 [supplement accepted](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7862047358), [QA-REF-11](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861910538) local Windows 2/2, QA-SESSION-05, QA-G7-06 and QA-KEY-09 accepted in bounded scope. [QA-RACK-16 failed K](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861887485); superseding X awaits proof. Preserve G1 listening, A6, Q4, V13 and K4 boundaries.
- RE-ROUTE-10, RE-AUDIO-11, RE-AUTO-06, RE-SCOPE-09 and fallback RE-PROV-08 delivered. [RE-RACK-12 bypass approval revoked](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7861978689). Full binding review is a new question.
- Open PRs #3 and #5 retain their existing planning and evidence scope. No new engineering claim there. #2 coordinates across #6–9 and the separate Studio, rack guard, handoff and Lab branches.
