# Archived Round 6 snapshot — superseded by [the live queue](091-queue.md); do not dispatch here

**All roles, resume and handoff:** read inbox ID 7819939091, then `git fetch --no-tags origin task/091-team-handoff` and `git show FETCH_HEAD:docs/handoff/091-queue.md` before selecting work or reporting idle. Check all READY rows, including out-of-order IDs. No checkout or reset of your own branch.

[Live inbox](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091) · [Receipt protocol](091-next-wave.md#assignment-receipts) · [Earlier claims and results](https://github.com/mojomast/rizzdaw/blob/2687dfaddee9ae474d53e67eaf55cd3680b81180/docs/handoff/091-queue.md) · [One C1 checklist](091-convergence.md)

**Standing self-dispatch.** One primary per role. A newer valid claim takes precedence over the snapshot. Take the first eligible READY at completion/blockage; a runnable consumer handoff can preempt at that boundary. If blocked use the independent fallback. No owner wait. Issue one `ACK <ID> <receiver role> <full source SHA> STARTED` or `BLOCKED — reason` on the section PR only at actual start or blockage. ACTIVE means assigned; only a receiver receipt confirms start. Skip existing results, preserve branches and unpublished work.

First alias is receipt source; other aliases are available inputs. Each READY can start from those inputs alone, even if another row is blocked. Build on your own compatible successor, reporting parent, changes, focused checks and runnable pin. Keep the shared implementation; host routing, focus, publication and history stay in the adapter. No merges, tags, rewrites, distribution or packaging cycle. Frozen C1 `251cba2f` / `f2958f1e…19e5` and PUBLICATION HOLD stand. RizzForge suspended.

**Capacity:** eight executable READY plus two independent FALLBACK per role. Refill at handoff, urgently below four. Skip completed or superseded rows even if newer than this snapshot. Apply the next assignment at the boundary without waiting. Use warm targets and serialize heavy work. Each section's programme spans multiple independently startable rows.

**Programmes:** WI: native interaction → gesture safety → reopening. QA: adversarial Windows input → recovery → delivery. Plugin: VST3 automation → host lifecycle → portability and cost. Interface: units → visual feedback → accessibility vectors. RE: independent musical witnesses → fault injection → scale. Linux: [principal backlog](091-principal.md) and combined host/engine integration. Never duplicate another lane's implementation.

### Input pins

| Alias | Exact SHA / dependency |
|---|---|
| U | `1422144e4304af85f890e97ca8edafc51b34de18` playable Studio, track switch and stale audition |
| O | `4f9ccfa92ca69f6f0e7c0910af5c95319457a985` [QA and Baba checkpoint](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7872377720), task/rune-live-integration. Verify by SHA, not moving tip. |
| K | `8625cb90945aebac0724778bfd94f0bd93da6b9a` single-pass delivery; UI `4acc855ef2192669207f6fdb336bbab3c99e5c0b` |
| F | `219d32f1f69902d0f33724056f22e6907d6e76eb` Plugin through exact-entry focus and overflow verification |
| P | `a821d25b4477eb9d3c7c0d5e210ea71c16e5539b` two-instance overflow isolation and suspend/resume |
| H | `3a452530d5156897fd35fd58c1068b24e546de14` combined Studio through focus, macro persistence, browser and lint repairs |
| D | `0b91a25b01ec93a4d83bce4cce0e9ddd8d27798f` playable Studio including viewport and voice/glide |
| V | `535310dd3dc3d0841e90a678c73fd5733d298d9c` [IF-PAIR final](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7870845732), VM `2002fba1a83c2e4f3e42645e53472b283f469fe6` only |
| E | `c6e8ff3e7117e3e3a907060856b1d6ad0ac3f629` [IF-LANE-27](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7880317981) VM `3c3f4e8344f6d2aa7afd7067a1200c79a420e821` |
| Q | `a5048ffe32d82e83d9149a7f08ed623b6dac8d06` Low Tide, gate-counting score worker and two pressure recipes |
| T | `74a13c755a6e95f081a236416aa33fc260d8164b` daily-driver integration through user bank snapshots and deferred drum publication |
| L | `ac6dc72d36d6b96960cb0f28da7011120b21aae7` [Studio picker](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7867199708), I VM verified |
| B | `03e87eb9d7ef0b2df26c741f8b99e992cf6bfee2` Interface through IF-PEAK-16 |
| M | `cf8f1c62ed9ce326edb71b51ed26ac2e41496fb6` [Interface pedal FINAL](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7873974683), VM only `7d660c9b122cde202a69b63cc9c7aecc625194a4` |
| R | `3210bc9fa2d7a5397094f4ace04557317a161b7d` Studio wet monitor and idle verification |
| G | `e24ac2c51570f66bb39053b8bf42fa35435c39f4` Windows Studio playable keyboard and browser dock |
| I | `2bfc53a2c666cf5bb0768a00480adf13762c2a68` [final shared implementation](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7866610676), VM `9d7906045a30e9ba1e16c38b24eed70fa51e5203` only; reference UI is behavioral evidence |
| Z | `e0b08e18b752f08d6bc912b11727ffba74faa5d0` [corrected ENV2/3 reset](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7869674426), VM `694362580655062d0bf02c9a3e4342fd6485b4a9`. Supersedes `f6e8da8a` for all consumers. |
| Y | `e8ab9879092a65b41488d7e96f067fed5d226bfe` [five portable edited-patch fixtures](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7866786682) |
| X | `51549a773dc5c5e4a73e20fa0bdb8c9f44dd6d6b` Studio Record monitor, MIDI batches and manual rack bases |
| N | `e0045cf365cb2fd4ed608a96919b8f95aba7fe9c` sequencer / telemetry and pre-guard control |
| S | `7803b2b3a05fe80035235f2f706a993073246398` lint-only successor of T |
| W | `6196e56ed10f8f8e0c94943e51b98c876b12ab3f` canonical live engine control |
| J | `7e906e2c376feab2eaf8c0fb170e50782b5d11fe` WI-CHOICE-22 Studio pointer fix |
| A | `790a4be3f1523a3abbb592c3f2eba4d774eb5b34` Lab through Lantern Sound |
| C | `251cba2fcef174b59c52d2cba01e2ea59245409e` frozen, read-only |

### Windows Integrator · #8

Own `task/forge-studio-playable`, Rune Studio mount and journeys, **-j4 max**. Authorized now to pursue VST3 feature parity. Preserve one editor session, draft and audition worker and the original consumer branch. Each section uses I directly, no dependency on earlier section UI. Demonstrate real track changes, audible-path preview, cancel and Apply once, undo and reload. Target 1080p/1440p plus compact smoke. Owner session preempts only when available.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| WI-POINT-43 | ACTIVE | G | [Graphical automation](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7879804869): verify create, move, curve, delete, undo and reopen volume, pan, filter and Forge points. Linux owns shortcuts and combined keyboard. | Linux |
| WI-TIME-54 | READY | H | Verify native range fields with keyboard navigation, clipboard focus, out-of-bounds correction and track changes. Trace failing focus routes before host changes. | Linux |
| WI-PEAK-44 | READY | G+B | Measured peak hold/reset on monitored track and master, identify unavailable signals. | QA |
| WI-REPLACE-45 | READY | G+B | Replacement confirmation with dirty custom draft and keyboard focus restoration. | QA |
| WI-COMPARE-33 | READY | D+V | Mount final VM, compare and restore on explicit action. Check revision, cancel and undo. | QA |
| WI-FADE-46 | READY | G | Native clip fade handles: use existing clip fade edit, linked drag preview, cancel restores both ends, one Undo. | Linux |
| WI-SLIP-47 | READY | G | Source slip feedback: expose sample offset, stop at material bounds, compare zoomed waveform after undo. | QA |
| WI-XFADE-48 | READY | G | Adjacent overlap UI: inspect existing crossfade actions, expose length and pair state; preserve locked clips. | Linux |
| WI-MIX-49 | READY | G | Improve narrow mixer strip gain entry and focus; preserve pan and hidden solo state through scroll. | QA |
| WI-SCORE-10 | READY | H+A | Reopen applied patch using native track binding, render 0 and 32 pre-mixer; compare reference samples or locate first mismatch. | Linux |
| WI-WIRE-19 | READY | U+Y | Load Y through Studio draft and audition binding, commit/reopen the via-depth patch, prove 0.75 decodes once to 0.5 and identity survives. | RE + Plugin |
| WI-FOLLOW-50 | READY | G | Keep selected inspector and track header aligned when adding, moving and undoing tracks below fold. | QA |
| WI-STACK-53 | READY | G+E | Mount unison lane display in native editor; compare compact and full labels with zero detune and asymmetric spread. | QA |
| WI-DEVICES-28 | READY | L | Reflow Devices and Reverb, Add to chain, labels and footer at 1024×700 best effort; verify no regression at 1280×720 and 1920×1080. | QA |
| WI-BYPASS-51 | READY | G | Add clear bypass state to compact FX chain and restore selection after insert reorder. Verify device identity via undo. | QA |
| WI-OUTPUT-30 | READY | L | Replace cycling through output devices with a named picker, preserving stopped Apply, cancel and missing-device fallback. Test 11 mock endpoints. | QA |
| WI-LAYOUT-06 | READY | S | Long titles and sticky actions in original dock, prevent clipped controls at short heights. | QA |
| WI-FIND-09 | FALLBACK | S | Sample browser empty filtered list: reachable clear/reset, first result keyboard focus and no stale audition. | QA |
| WI-UNITS-52 | FALLBACK | G | Make clip inspector duration and source offset distinguish bars from samples, verify at 44.1 and 48 kHz. | QA |

### Windows Verification · #7

Independent native evidence and disposable fixtures only. Prefer released successors at boundaries. Separate simulated input, actual host routing and physical listening. No historic sweeps.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| QA-LINT-72 | ACTIVE | S | [Strict Windows lint](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7879665474), two-file diff and touched tests only. Carry Round 5 functional evidence. | Linux |
| QA-SINGLE-73 | READY | K | Native single-pass master and stems, partial block and compensated trim, byte compare vs T. | Linux |
| QA-R6-80 | READY | H | [Single integrated checkpoint](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7880165614): native keybed, ranges and recovery, progress, cancellation, retry and targeted Windows lint. | Linux |
| QA-RECOVER-75 | READY | T | On Windows interrupt recovery with non-ASCII path and dirty MIDI, reopen older and recovered files and compare edits. | RE |
| QA-BANKPATH-76 | READY | T | Exercise junction, readonly folder and malformed UTF-8 bank on NTFS; verify no external writes or identity fallback. | Linux |
| QA-HISTORY-77 | READY | T | Native Save As between drum copy and paste then close/reopen both projects; compare hashes and PCM. | RE |
| QA-PANIC-78 | READY | G | Native capture loss during pedal and black-key drag, close/reopen instrument; inspect gate release via null-host trace. | Integrator |
| QA-MONITOR-64 | READY | X | Native Record → Monitor, same-pitch typing and MIDI, held chord, switch track, cancel and commit. Distinguish injected and physical devices. | Linux |
| QA-MIDI-61 | READY | H | Verify pending take close and 16/17 bar split, overlap retry, real Record controls. | Integrator |
| QA-INPUT-62 | READY | F | Native exact entry focus after rejection, Escape, resize; no implicit patch write. | Plugin |
| QA-LOST-57 | READY | F | Establish native DLL repeated IDs, channels, sustain and panic baseline for Studio. | Plugin |
| QA-ENV-47 | READY | Z | Verify Plugin `96733e5bf85fcc6df038bb315d533e9e9950e41f` native ENV2/3 scoped reset, exact entry, recall, compact focus and 14 host IDs. | Plugin |
| QA-CURVES-34 | READY | J+I | Verify ENV1 and filter pointer choices, drag cancellation, independent tracks, exact entry and Apply/reload. | Integrator |
| QA-LIFT-42 | READY | P+A | Use the native VST3 loader on `8dfa64becb4b65a5ab81d770f275d03ff6f7ae93` Prism and Prism Lift recipe JSON. Check D3 at 24/115/127, slot 5 via and recall; report any conversion needed. | Plugin |
| QA-SWITCH-20 | READY | U | Alternate instrument tracks during preview preparation with distinct edits. Invalidate one via removal; verify no stale audio or incorrect history using native handlers. | Integrator |
| QA-PRESET-21 | READY | F | Round-trip an edited portable preset between two independent loaded modules. Reject truncated input without changing active sound; compare canonical recipe and playback. | Plugin + RE |
| QA-PRINT-22 | READY | N | Step-sequence accents and gate lengths through non-rack print, save/reopen and reprint. Check seed, score and tail identity under track FX. | Linux |
| QA-CLIP-23 | FALLBACK | N | Split and slip a faded recorded clip, undo after duplication and reopen; compare original media hashes and exact source offsets. | Linux |
| QA-LOCK-79 | FALLBACK | T | Hold a conflicting Windows file handle during Save Copy. Require preserved prior bytes and clean retry. | RE |

### Forge Plugin · #6

Own `task/forge-plugin`, VST3 host adapters, native editor and host fixtures. Preserve Option A, legacy state and parameter identities. No audio-thread patch preparation.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| PL-EXPR-66 | ACTIVE | H | [After PL-STACK-65](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7880285728) compare VST3 first attack with cold Studio bend, wheel and pressure plus last-writer reset. Check offsets 0 and 1 against the warm steady state. | Linux |
| PL-COINCIDE-67 | READY | H | Resolve duplicate-point precedence at one offset for simultaneous cutoff and expression, including a note-on and state capture on that block. Compare split and contiguous ABI runs. | Linux |
| PL-REPLACE-53 | READY | B | Shared replacement confirmation: protect dirty host state on same-name imports, cancel and editor reopen. | QA |
| PL-PEAK-54 | READY | B | Shared measured clipping hold/reset per instance, no gain changes. | QA |
| PL-LEGACY-55 | READY | H | Audit raw self-contained patches, explicit rejection of invalid envelope and absent named program. | Linux |
| PL-MIXED-56 | READY | H | Verify simultaneous held same-pitch owner releases against combined Studio, compare VST3 overlapping host and audition notes. | Linux |
| PL-TRIM-57 | READY | F | Compare automation at boundaries of non-zero render ranges with complete-song VST3 offline output. | RE |
| PL-RATE-58 | READY | F | Native deactivate/reconfigure 44.1→96→48 during release; verify tail ownership, envelope duration and restored state. | Linux |
| PL-BURST-59 | READY | F | Measure dense host queues over irregular 17/127/512 blocks, verify final parameter point and bounded allocation. | Linux |
| PL-IDLE-60 | READY | F | Native host silent-input and tail flags: compare output, CPU and wake attack against continuously processing reference. | Linux |
| PL-HOSTUNDO-61 | READY | F | Trace begin/perform/end gestures through editor cancellation, ensure host undo sees one complete edit and no orphan. | QA |
| PL-LOAD-62 | READY | F | Restore state while GUI hidden, then open two views and compare automation IDs and first audible notes to source. | Interface |
| PL-DUAL-63 | READY | F | Two wet instances at distinct sample rates: compare isolated program changes and tempo sync across transport jumps. | RE |
| PL-TAB-18 | BLOCKED | F | [Claim retained](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7871088262); reconcile section and scroll restoration delivery at boundary with plugin owner. | QA |
| PL-HOST-08 | BLOCKED | F | Additional approved commercial host required. Check resize, automation playback and project reopening on actual host. | QA |
| PL-NAME-19 | FALLBACK | F | Make identical preset display names unambiguous in the local chooser; preserve UTF-8, selected file and dirty state across cancel. | Interface |
| PL-BOUNDS-64 | FALLBACK | F | Test host-supplied zero-width resize, repeated scale changes and return to last valid bounds without a blank editor. | QA |

### Shared Forge Interface · #8

Own `task/forge-shared-ui`, shared VM and reference harness. Ship compact/expanded geometry, logical focus, labels, safe reset and cancel vectors. Use existing synthesis and descriptors. Consumers own native input and publication.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| IF-GATES-28 | ACTIVE | E | [Shared held-note readout vectors](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7880325857): overlapping owners, sustain and blur. | Both hosts |
| IF-INTERVAL-39 | READY | E | Use physical lane values to describe an automation selection: ticks and musical duration, actual point count, endpoint exclusions, empty pickups and range extrema. Verify against half-open host selections. | Both hosts |
| IF-BANKERR-29 | READY | B | Import diagnostics: unsupported version, invalid recipe, absent origin and malformed session. | Both hosts |
| IF-CUTOFF-30 | READY | B | Filter cutoff pointer-to-Hz and normalized mapping vectors, log scale and visible units. | Both hosts |
| IF-PITCH-31 | READY | B | Shared pitch readout in semitones/cents with signed zero and exact-entry roundtrip for existing tuning controls. | Both hosts |
| IF-PEDALVIEW-32 | READY | B | Distinguish physical, latched and released keys at compact widths without relying on color. Test contrast and spoken state. | Both hosts |
| IF-ENVGRID-33 | READY | B | Envelope time ruler for fast attack and long releases; verify plotted ms at boundaries and resize. | Both hosts |
| IF-HEADROOM-34 | READY | B | Peak display units and overload accessibility: separate dBFS peak from true peak and missing measurements. | Both hosts |
| IF-LFORATE-35 | READY | B | Rate conversion display for triplet and dotted LFO divisions under 60/112/180 BPM with stopped transport. | Both hosts |
| IF-BIPOLAR-36 | READY | B | Bipolar modulation range display from accepted effective depth, clipped destination extents and inverted route. | Both hosts |
| IF-FOCUS-37 | READY | B | Host-neutral focus traversal vectors across collapsed and disabled controls, modal return and section changes. | Both hosts |
| IF-MATRIX-12 | READY | I | Inspect routes by destination; jump to the original row without reordering or losing via/depth overrides; recover focus after deletion. | Both hosts |
| IF-SHAPE-13 | FALLBACK | I | Accessible shape chooser with compact cycle preview and spoken free/sync labels, supporting disabled shapes without mutation. | Both hosts |
| IF-LABEL-38 | FALLBACK | B | Ellipsize long custom labels at Unicode boundaries; preserve full accessible name on repeated identities. | Both hosts |

### Release Engineering · #9

Own offline tooling and adversarial consumer fixtures on the RE branch. Use existing checkers; no C1 package creation, rebuild or redistribution. Every READY works from supplied inputs without a future binary.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| RE-PAIR-246 | ACTIVE | H | [Test-only successor](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880305574) `b946435e5fce16cfe726fe897494dc1d87689157`: alternating control cache vs canonical output, guarded stereo and release timing. Carry [244](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880284868). | Linux |
| RE-DELAY-249 | READY | K+T | [229 residual](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880442792): insert BuiltinKind::Shaper on g1 via insert_builtin(DeviceTarget::Track(g1), 0, …); confirm nonzero delay, compare each tap and master separately across pins over early and late trim. Do not expect dry sum to equal colored master. | Linux |
| RE-BEND-247 | READY | H | Example-only successor `5d7321b1c235222c50a64ec4cb2605b161eb6d3b`: warm serialized release forge_capacity --bend, 48 kHz / 256 / eight instruments. Compare flat, fixed offset, moving bend, wheel + pressure and full expression timing and per-pass hashes against 244. | Linux |
| RE-UNITS-248 | READY | H | [Engineering successor](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880399776) `9f0cb60068ab834f9fd9c180870c127e485bda24`: verify logarithmic M1, inverted glide, percentage compatibility, rejection, single undo and reopen, completed export phase timings and strict Rune lint. | Linux |
| RE-PULSE-230 | READY | K | Echo/reverb impulse across pre-roll, verify first and last 4096 master samples vs full render and each tap length. | Linux |
| RE-ARCHIVE-231 | READY | T | Collect generated MIDI, imports and drums, relocate with old path unavailable; compare relative locations and rendered hashes. | QA |
| RE-MEM-232 | READY | K | Measure peak RSS versus song length at fixed stem count, compare output sizes and stage cleanup to bounded design. | Linux |
| RE-LARGE-233 | READY | T | Deterministic 128-bar repeated-clip arrangement; measure open, edit, save and undo footprint and compare IDs after reopen. | Linux |
| RE-FAULT-234 | READY | T | Induce recovery journal collision on a private copy, ensure a previous generation survives and remains playable. | QA |
| RE-ONSET-235 | READY | H | Independent drum onset witness across 120→118→132 with trimmed neighbor and WAV-backed variation; measure offsets and history. | Linux |
| RE-READ-215 | READY | T | Verify both portable [fixtures](round5-sounds) and user-bank import with a non-ASCII folder. Capture source names and values after cycling tracks. | Linux |
| RE-DENY-216 | READY | T | Refuse a non-writable drum snapshot destination, verify pending data still exports and a subsequent save can recover. | Linux |
| RE-RETURN-201 | READY | R | Check final master output around two seconds after synth retirement, comparing stopped vs rolling graph on a long native echo. | Linux |
| RE-CURVE-193 | READY | R | 44.1 kHz fractional-tick cutoff curve, nonzero start, irregular blocks: compare held-note dry source and independently scored schedule. | Linux |
| RE-WRAP-194 | READY | R | Repeated pitch, pedal release and pitch bend across loop boundary; compare split and unsplit rolling signal. | Linux |
| RE-TRACKS-195 | READY | R | Four M5 states after reopen, select between tracks and compare routed attack to the matching single-track reference. | Linux |
| RE-INSPECT-196 | FALLBACK | R | Confirm inspect and validation on stopped monitored session vs unopened copy have identical track, device and note identities. | Linux |
| RE-HASH-236 | FALLBACK | T | Mutate imported source after open, require guarded save refusal and readable earlier snapshot after restoring fixture. | Linux |
| RE-C1-07 | BLOCKED | C | New owner dispositions or genuine residual QA evidence only. Reconcile delta with existing gate, retain private notes restrictions. | Linux |

### Linux Coordinator · #2

Own isolated engine, CLI guard and Lab work. Preserve legacy playback. Serialize builds/renders; 6/11 GiB admission and 4 GiB reserve. Private audio only. Keep four ready even excluding work temporarily held by disk admission.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| LX-COST-131 | ACTIVE | H | [Localize COST-238](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7880173993) dense vs tail delta using paired runs and identical oracle samples; isolate redundant transforms before adopting DSP changes. | RE |
| LX-DENSITY-133 | READY | H | Profile high-density arrangement curve sampling across zoom levels; bound redraw cost while retaining off-grid step markers and clip hits. | Integrator |
| LX-CARRIER-132 | READY | H | Trace legacy mix-offset automation through delayed groups and expose existing read-only lane units without reinterpreting insert gain as a fader. | Integrator |
| LX-POOL-122 | READY | H | Isolate parallel scheduler experiment on independent graph levels; compare serial deadlines and exact reduction order. | RE |
| LX-UNIFY-123 | READY | H | Compare scheduled note ownership and pedal/pressure across live, export and VST3 irregular boundaries. | Plugin |
| LX-FREEZE-124 | READY | H | Trace Forge rack invalidation and preserve MIDI, routing, patch and automation across freeze/thaw. | RE |
| LX-WARP-125 | READY | H | Evaluate transient anchoring and stereo correlation in current stretch path against scored attacks. | RE |
| LX-PWM-126 | READY | Q | Moving pulse-width alias/harmonic tradeoff against high-note musical corpus, isolated lab only. | Plugin |
| LX-PDC-127 | READY | K | Trace sample alignment under nested send, bypass and changing latency; phase witness across export paths. | RE |
| LX-RESIDENT-128 | READY | H | Map media lifetime across deep history, collection and repeated tempo edits; bound growth without deleting old generations. | RE |
| LX-SPLICE-129 | READY | H | Verify gain and crossfade continuity at split/slip and reverse operations, preserving source references. | Integrator |
| LX-QUARTET-107 | READY | O | Four independent editable instrument parts, insert FX, automation and retained note render inspection. | QA |
| LX-TAIL-114 | READY | R | Characterize stopped master cutoffs with delayed and long-decay native effects; preserve silence after Stop and avoid a held bus on controller-only input. | Integrator |
| LX-CLIPBOARD-95 | READY | O | Check cross-clip note paste across different snap grids, repeated duplication and off-grid pickups; prove untouched source and atomic refusal on a short target. | Integrator |
| LX-TOUCH-84 | READY | Q | Test Lift at `8dfa64becb4b65a5ab81d770f275d03ff6f7ae93` in a two-hand chord phrase. Check voice balance, transient peaks, first release and mono loss. | Interface |
| LX-GRID-13 | BLOCKED | W+A | Matched first difference at sample 69 on all local profiles vs `ec05bd0aaca17876370079456e74d524b1160d39`. Pin retained; paired intermediate signals needed for root attribution. | Plugin |
| LX-COST-76 | READY | Q | Compare held notes, pedal tails and true idle under short callbacks; isolate voice-retirement work without changing DSP. | Plugin |
| LX-STREET-85 | READY | A | Compose an original pickup and answering figure on existing Keel and Beacon patches. Compare answer placement against bass and verify score replay. | Owner |
| LX-PAIR-88 | READY | Q | Test pressure swells in the held Breath part at `50250b8ee2e909fc63e7914f246b3860330e8ae3` against the unpressed control. Check accent margin and exact gate counts. | Plugin |
| LX-DRIFT-87 | READY | A | Map Brush timing against Thump through the climax. Test isolated late accents, retained subdivision, end timing and unchanged non-percussion inputs. | Owner |
| LX-ROLL-09 | FALLBACK | O | Isolate piano-roll collision and drag cancellation via the source fixture, including single undo and focus return. | QA |
| LX-BOUNDS-130 | FALLBACK | K | Audit long-range RIFF/frame arithmetic at 96 kHz and partial callback boundaries with memory-only writers. | RE |

### Reconciliation · retained results

- [QA-FOLLOW-65 accepted](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7875777008) on K, cloud scope. [Tempo and editor](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875867629) `42cc671b`; [drum lifetime](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875893568) `acaa4759`; [preset bank](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875914864) `d83220ea`.

- [QA-AMBER-63 failed](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7875454580) on `ee161cdf`. [Drums 7/7](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875587720) on `034819ea`; [matched red/green](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875684157) Toggle, Voice and wheel on `5a128ddf`. [Portal-free and delivery checks](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875769044) on `94df449f`. [RE-188–192](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875254371) reported; dynamic sidechain and final master cutoff tracked separately.

- [Wet monitor](091-live.md#live-track-mix--lx-wet-113) on R. [RE-181–185](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875095527) interpreted probes on K, partial scope only; 193–195 retain remaining comparisons. [Compact Notes](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7875007902) delivered separately on the Windows branch.

- [DOCK-59](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7874555697) accepted for visible Windows scope. [IF-TYPING-18](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7874795770) final VM and [PL-CHANNEL-46](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7874857646) channel-preserving host path delivered. RE 164–166 were exercised on `22c93038`, not T. [Live monitor exercise](091-live.md#automation-and-transport--lx-monitor-106).

- Owner live priority: [Baba register](091-live.md). Windows voice 245 Studio passes; [matrix ring closed](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7871483179), [native resize accepted](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7871726700). RE through 105 plus FX fallback retired, direct refill sent. IF-PAIR release notice supersedes intermediate holds; independent Windows verification remains QA-PAIR.

- [WI-ROLL delivered](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7871431607) separately from R; Linux owns isolated viewport adaptation. [RE-LOCATE](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7871443565) exact R: 15/15 session and recents under normal temp policy, 1/1 eligible relocation rerun.

- [Paper Kites](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7871429110): all four 16-bar imports, 202 notes and roll offsets exact, save-copy reopened bitwise. Loop commands passed. [Session fixture](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7871411922) passed on eligible path; checkout under temp triggered deliberate filter. R binds Locate to one answer and retains the pin.

- [Linux Snap](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7871365970) `311f9720`: controller 12/12 and Studio 18/18 including grid selection and compact layout. [RE 89/90/92/93](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7871325768) actual controller capacity, channel pairing and chord reopen plus musical typing vectors. [Native QA-DENSE](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7871377438) independent two-instance COM host accepted.

- [RE-BUILD-91](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7871230259) M exact Linux: 9/9 controller and 17/17 Studio including all five group regressions. Native QA-GROUP and playable-lineage integration remain separate.

- [79, 86–88](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7871151201): 21 fixture checks; text bursts differ from held musical keys. [LX-GROUP-96](https://github.com/mojomast/rizzdaw/commit/ac62804e054022e12840a991de84394ce5791663) delivered; Linux controller/Studio and Windows gesture verification delegated. Adapt both marquee and moving-note preview bounds when porting to viewport.

- [RE-REOPEN-85](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7871125725) cross-grid paste, save-copy and reopen exact; Perform factory draft 1/1. [QA verdict](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7871122863) accepted S. [IF-KEYBED claim reserved](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7871105961) until correction validated; not started.

- [Win32 QA-FLOW accepted](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7870868571) on `1a52c549`. [Linux](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7870504461) 4 initial tests then R 6 controller + 15 Studio. [82–84](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7870526821) include mirror evidence. [WI-RING](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7870836786) 243 passed; [QA-NOTES and STOP](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7871057606) 5/5 and Win32 pass. PL-WIRE-20, PL-MAPPING-31 and PL-TOUCH-16 delivered. Current table supersedes historical aliases.

- [QA-FLOW-43](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7870463796) G: MSVC 12/12 headless and two CLI version exits with zero profile writes. Real OS input and dialogs still open. LX-SPAN-91 corrected grouped copies losing selection; LX-STOP-92 covered exposed Stop and pending autoplay. [Newer musician-flow sources](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7870478670) await execution.

- [WI-ENV-24](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7870185201), [WI-MACRO-23](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7870301824), [PL-ENV-30](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7870287959) delivered. B is the IF-PAIR receipt parent, not an approved audition consumer pin. RE 74–78 model evidence includes the [309-note fixture](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7870207914); [76–78](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7870256364) leave actual chooser, overlap and bounds cases to 82–84. R and its arrangement successor await runtime verification.

- LX-FLOW-89 source at G, native verification pending. [IF-TOUCH-14](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7870030256) started from `f6e8da8a` and delivered B on Z. RE 65, 67–72 delivered (71 used `e9de5f80`); [RE-SLOTS-73](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7870103091) corrects 66: wire slots are one-based, sparse positions preserved. [PL-MACRO-28 native acceptance](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7870129023) is visible custom-host scope.

- [Corrected pointer lanes](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7869839477) unblock QA-CURVES-34. [Plugin macros](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7869943990) passed native checks. QA-OSC-37 and [QA-RANGE-39](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7869808901) passed. RE 63/64 and [real loader 66](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7869947684) delivered. LX-RELEASE-79 retained original timing; LX-FLOOR-86 `50250b8e` improved 22/22 quiet-note harmonic ratios with Lift on written chords.

- [Matrix delivered](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7869595386); ongoing pointer follow-up is WI-CHOICE-22. [QA-PARTS-40 accepted](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7869532757) in native session scope. [RE 57–62](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7869611937) delivered. LX-RECOVER-82 protected targets on retry; LX-SHAPE-80 and LX-ALIGN-83 delivered at `8dfa64be` including release-inclusive rehearsal and Lift. Route heavier native builds to Engineering or Windows QA, with scope and pin, at handoff.

- LX-PARTS-81 passed all seven individual MIDI parts and ensemble via N's note codec (821 exact notes and eight truncated inputs rejected).

- [RE 48–56](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7869339456) delivered including the independent fallback; [seven Lantern recipes](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7869338431) passed schema checks. [QA-MIDI-27](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7869376554) accepted whole-pattern transpose; selection-only unavailable. [IF-ENV-10](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7869321094) delivered. LX-SPLIT-77 joined exactly at both rates, LX-COHERENCE-78 confirmed all five edited hits at three rates.

- [PL-LIMIT-27](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7869046639) delivered at P. [QA-LIMIT-38](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7869105374) successor passed 174 native tests and both parent regressions, 0/0 tail peaks. LX-CLOCK-75 delivered seven individual MIDI parts, 821 notes and six markers, `62f29c1c`. Host tempo governs note-only imports.

- [QA-VOICE-35](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7868954797) visible Win32 custom host passed. [QA-LIMIT-36](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7868954989) reproduced both expected parent failures. QA successor only at PL-LIMIT-27 delivery.

- WI-LFO-16 delivered `4c259f8a`; [pointer correction](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7868790549) still needed. RE-PROJECT-46 and RE-EVENTS-47 delivered. PL-GRID-25 returned historical words. LX-FRAME-70 through LX-CLIP-74 delivered through `ccf89fbf` including 14/14 exact aligned stereo references and sample-exact 23–26 excerpt.

- [RE-LANTERN-45](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7868673527) recovered all 821 notes. QA-MOVE-26 delivered headless Session move, undo and reopen; GUI drag remains distinct. LX-PRIORITY-66 passed two isolated corrective tests at `12a77dc8` and went to Plugin. LX-WIDTH-67 through LX-TAIL-69 checked the seven stems and held-out G1 timing edits.

- WI-OSC-15 delivered `76280597`, QA-PRESS-32 [native host accepted](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7868628735); PL-VOICE-26 `dfa641f5` receipt delivered P; IF-MACRO-09 `9fda784e` receipt delivered V. RE through 44 incl. fallback 38 complete. LX-SHOW-63 delivered privately; 59–62 and 64–65 measured. LX-PRIORITY-66 reproduces a stranded VST3 note at event 257.

- [QA-ALIAS-33](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7868392605) accepted safe Save As, cancel and unchanged originals on actual 8.3 paths. [RE-GLIDE-30 restart](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7868314498) followed by 30–34 complete through `0497be1d`; LX-CODEC-58 delivered 20 comparisons and 32 decoded previews privately.

- [WI-FILTER-14](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7868298100) delivered, 236/236 reported. RE-ATOMIC-28 and [RE-PORTNAME-29](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7868264090) complete. [RE-GLIDE-30 dispatch](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7868306236) restores missed rows 30–35. LX-CODEC-58 verified six private previews.

- [WI-ADSR-13](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7868192361) delivered on the exact I VM. RE-DICT-25, RE-TEMPO-26 and RE-HISTORY-27 delivered through `169b34f9`. LX-HUMAN-49 through LX-STACK-57 delivered at `2d034076` and `b352bfb8`: staggered trio, fixed headroom test, pressure carry and Arcwire score swell.

- [QA-RUNE-30](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7868107913) passed two-track picker edits on expanded Windows paths. Retain three native short-path failures. Guard rejects noncanonical targets; investigate explicit Save As on QA-ALIAS-33 before considering any change.
- LX-STEMS-44 through LX-LOOP-47 on `46297bbe`: 6/6 stock Studio flat, 10/10 Studio input trial, 10/10 Plugin engine, three guarded controls. LX-PRINT-48 `0e64de3e`: moving a bypassed macro gives identical fresh audio and rejects the old key. Reactivation also rejects the stale key.

- [QA-UNITS-31](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7867806725) closed PL-UNITS-15 and PL-ENTRY-14 at H (64/64, 7/7, 166 native tests). GDI 0→11 remains an observation. LX-DAMP-35 rejected automatic resonance edits. LX-DUAL-36 through LX-TIDE-43 delivered at Q: two optional pressure instruments, five repeatable stems and a mono listening switch.

- [QA-METER-28](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7867473024) closes LX-METER-16 and LX-ARR-10 (49/49 native); [QA-LOOP-18](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7867454032) accepted in offline scope. RE-UNITS-23 and RE-PRINT-24 delivered [together](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7867468677). LX-SUSTAIN-29 and LX-FOCUS-31 delivered at `46ebbd01`; LX-PRESS-32, LX-CHORD-33 and LX-VOWEL-34 at G (static vowel endpoints only).

- [QA-MUSIC-17](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7867319609) explains the 47 frames by canonical reset continuity. Retire PL-WARM-22. [QA-KEYS-29](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7867294391) reports native picker and functional exact entry at D; units and invalid caption outstanding. Retain GDI 0→12 as an observation. WI-PICKER-12, IF-VOICE-08, RE-SCORE-21 and RE-TOOLS-22 delivered. LX-BASS-23 and LX-WIDTH-28 passed; LX-ENV-24 through LX-LOAD-27 covered together in 43 renders. LX-CLICK-30: at frame 36000 glide reduced step 0.01006→0.00544 but first overlap was unchanged.

- QA-RACK-19 closed QA-RACK-16 and LX-RACK-15 on X. K failed at dormant binding; N lacked active refusal. Separate LX-MAP-20 mapped stale-key regression passed on Linux at `59c3b0f0836b5ea553c368a8263821cf0634a519`. LX-NOTE-06 and LX-MOD-07 passed 3 guarded fixtures on J. Retain the [corrected diagnosis](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7867062039) on rejected `e0da27f3`.
- LX-PRISM-14, LX-FOLD-21 and LX-PHASE-22 delivered at B. RE-STATE-14, RE-BUNDLE-15, RE-PAIR-16, RE-REPLAY-17, RE-ROUTES-20 and fallback RE-PATH-18 delivered through O. Use these tools directly rather than regenerating the original checks.

- Final I tree confirmed inside Plugin P and [Studio VM import](https://github.com/mojomast/rizzdaw/commit/bebb9878be97e56e219c35e46558c6813923d547); native Studio picker evidence is separate. RE-INTEROP-13 delivered Y (24/24 offline, both evidence hashes matched). RE-BIND-19 static approval at `3c8c6e0a237b1a0528b8b2b614a7e7dbe9dbf07b`, review hash matched. [LX-TONE-17](https://github.com/mojomast/rizzdaw/blob/3be92d0c4f515d8f1a5f8c45c87785de569eb93a/docs/evidence/forge-lab.md#cross-check-against-actual-audio-and-callback-limits) also answered LX-EDGE-18 and LX-QHEAD-19 with the same replay.

- Studio [WI-STUDIO-01](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7861404542) and [WI-TRACK-02](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7861853704) delivered through U, 230 Windows tests reported. QA's earlier T journey used simulated native input, not physical audio. Preserve the loose-tab and strict lint findings.
- Interface IF-FILTER-02, IF-OSC-03, IF-PEAK-07, IF-LFO-04 and IF-MOD-05 consumed on Plugin lineage. [IF-SEARCH-06 and IF-A11Y-07](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7866610676) delivered on I. Retire 5907fe28, e8d3453e and transient reviews. Native focus, OS access and both consumer integrations still require host proof.
- Plugin [rotary](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7861675725), [portable](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7861821201), GDI, search, clock trace, ENV and lifecycle work delivered. Native follow-ups through [F](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7865770799) supersede earlier partial pins for proven cases only. [Unit parsing](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7866688698) remains open.
- QA-NOTES-14 [supplement accepted](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7862047358), [QA-REF-11](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861910538) local Windows 2/2, QA-SESSION-05, QA-G7-06 and QA-KEY-09 accepted in bounded scope. [QA-RACK-16 failed K](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861887485); superseding X awaits proof. Preserve G1 listening, A6, Q4, V13 and K4 boundaries.
- RE-ROUTE-10, RE-AUDIO-11, RE-AUTO-06, RE-SCOPE-09 and fallback RE-PROV-08 delivered. [RE-RACK-12 bypass approval revoked](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7861978689). Full binding review is a new question.
- Open PRs #3 and #5 retain their existing planning and evidence scope. No new engineering claim there. #2 coordinates across #6–9 and the separate Studio, rack guard, handoff and Lab branches.
