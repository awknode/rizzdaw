# RizzDAW · rolling engineering queue

[Live inbox](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091) · [Receipts](091-next-wave.md#assignment-receipts) · [Only C1 checklist](091-convergence.md) · [PDC projection](091-next-wave.md#linux-integration-witness)

**Standing authorization.** Each section names the receiver and its sole write boundary.
ACTIVE is the assigned primary; only a linked receiver receipt proves start. On completion or
blockage, report the result/reason and immediately take the first eligible READY item. A released
dependency can take priority at that boundary. Use FALLBACK if other work cannot run. One in
flight per receiver. Skip anything already delivered; reference the evidence instead. Do not
wait for owner or coordinator. Include one standalone `ACK <ID> <role> <full source SHA> STARTED`
line in the claim or first work report **only when starting**, on the section's PR. BLOCKED
requires a reason. No queue ACKs. A successor claim supersedes the snapshot until refreshed.

Linux checks the active rows, archives completions and refills at normal handoffs. Keep at least
three independent READY rows plus one independent FALLBACK per lane; top up as work moves,
immediately if fewer than two remain. Blocked, completed and fallback items do not count toward
the 18-ready floor. Preserve pins and IDs on reminder. Use the pinned input even if another host
is late; build on your own compatible successor only and report its actual parent and tree.
No merges, tag, publication, repackaging, shared-root changes or writes to another role's branch.
Frozen C1 `251cba2f` / `f2958f1e…19e5` is read-only. RizzForge suspended.

### Input pins

First alias in each row is the receipt source. Extra aliases are already available read-only
inputs. For BLOCKED handoffs take the receiving host's exact source plus the supplied completion
pin. Never import another lane's full tree. Use detached copies for verification.

| Alias | Exact SHA / purpose |
|---|---|
| S | `7336051e0a9ec8ea336675f841c773e2e9dce5b5` native bound editor |
| T | `8bd5097a4735f4d2995a71c119b67d812aaa8df8` [playable Rune instrument](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7861404542) and journey tests |
| E | `b31bd8a2875d2e839162d3c94ad15b97079f1180` [shared ENV1](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7861257314), VM `a6712ac2dabd8b1b01f0cceb2bde05b5b485ce8f`. Use for envelope work after browser checkpoint. |
| V | `985694382d0ce79f2e326f03ed6d5d42b08cd81c` [cleared browser](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7860724999), VM tree `e47f18a27dcc5260383810ef78ca09f08e9b51ab`; reference UI only |
| P | `faff3555a19c7a77c2a94cc6620a79cf86bb3596` Plugin including stale-gesture and host automation fixtures |
| B | `3d4b2a915841a6758327c25a004c11078ee27658` [factory browser host](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7861366013), Linux checked tree `a59da4d3` and exact V VM |
| W | `6196e56ed10f8f8e0c94943e51b98c876b12ab3f` [Windows executable checkpoint](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7860522142) |
| M | `c25af0a077c43aa63b4f1d87abb117c097a25ade` combined MIDI preview |
| N | `e0045cf365cb2fd4ed608a96919b8f95aba7fe9c` cumulative MIDI, Formant, sequencer, intents and dynamics telemetry |
| D | `dfa23a755a0d1c3d43bc04d25dba2b5de22ee94a` only the four-file delta from `ade891149c697030cdfde09803f814e01df3aea9` onto N; temporary tree `4280aaded62caab611d92de671bb2a14f10034a0` |
| L | `405340f3e6e8101263a3b70c8591ad6bb5bd4bd8` [NL1 Windows journeys](https://github.com/mojomast/rizzdaw/blob/405340f3e6e8101263a3b70c8591ad6bb5bd4bd8/docs/handoff/next-level-nl1-windows.md) |
| R | `017daefe2cb3ae5d492d01c65a5298ca53ac68ce` RE checker and NL2 review |
| C | `251cba2fcef174b59c52d2cba01e2ea59245409e` original extracted C1 only |
| A | `01f23916aa565aaf9b3a638cf04c7ca3c6aa2051` Linux lab examples only; use exact stock parents for controls |
| H | `90ef89386a87b0a97e6e721167d9a602522b248b` isolated two-file pedal delta only |
| J | `b2d7f21d4bb81731b7752a34169112737673a508` [Plugin sustain adoption](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7861597872), exact engine + lifetime test diff matched H |
| K | `ddf803fa6724d669e1c4bb686829b49752ced847` isolated active rack conversion guard and CLI regression on N |

### Windows Integrator · #8

`task/forge-studio-playable`, new Rune Studio host surface, journeys and minimal mount only.
Do not touch `task/forge-rune-editor`. Use **-j4 maximum**, smaller under pressure. Owner C1
sessions preempt. Target 1080p, prefer 1440p, one compact smoke. S already has draft, audition,
controls and document commands; use them. Fallback and core work stay inside the isolated branch.

| ID | State | Input | Outcome, scope and acceptance | To |
|---|---|---|---|---|
| WI-STUDIO-01 | COMPLETED | S | [Bound playable surface](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7861404542): audition, Cancel, one Apply, undo/redo, reload and two tracks. Independent native QA next. | QA + Interface |
| WI-TRACK-02 | ACTIVE | S | In audition/draft journeys, alternate two distinct tracks during preparation, remove/rebind one; no stale play, wrong-slot edit or sibling history change. | QA |
| WI-LINT-11 | READY | T | [Native QA findings](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861638264): fix the seven Forge strict Clippy errors on playable lineage. Verify focused journeys and strict Rune all-targets Clippy; triage unkeyed sibling warnings separately. | QA |
| WI-SCORE-10 | READY | T | Use the Lab portable schedule through native project/track binding. Reopen the applied patch, render before the mixer and compare frames, patch identity and stereo samples for programs 0 and 32. | Linux + QA |
| WI-BROWSE-03 | READY | S+V | Mount VM browser inside the existing draft, clip scrolled hit targets, distinguish saved/local changes. Search → preview → change preset → discard or commit, reopening correct identity. | Interface + QA |
| WI-KEYS-04 | READY | S | Native dock focus/keyboard: traverse seven scalars, fine edit, escape drag and return focus; no transport or save leakage; action strip reachable at compact width. | Interface |
| WI-ROLL-05 | READY | S | Studio notes/score journey: select, move and resize across snap boundaries; fix reproducible focus or selection loss, prove cancel restores and undo restores timing. | QA |
| WI-LAYOUT-06 | READY | S | Existing dock/fit hierarchy: long track titles, filter section labels and sticky draft actions; verify no overlap at recommended and compact workspaces. | Interface |
| WI-ENV-07 | READY | S+E | Mount envelope in native draft, audition attack/release, revert and commit once; preserve factory identity across reload. | QA |
| WI-MOD-08 | BLOCKED | S | After IF-MOD-05: bind matrix depth to preview, cancel and undo without a second host mapping. | QA |
| WI-FIND-09 | FALLBACK | S | Improve Studio sample-browser keyboard recovery after filtering a scrolled list to zero rows: visible clear/reset, preserve focus, first match reachable, no stale audition. | QA |

### Windows Verification · #7

Independent Windows probes, disposable fixtures and evidence only. Prioritize the one C1
case at the next boundary. One result batch per new question; mark absent hardware separately.

| ID | State | Input | Outcome, scope and acceptance | To |
|---|---|---|---|---|
| QA-MIDI-01 | COMPLETED | M | [Native automation accepted](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861027668): 59 focused tests including collisions, focus loss and wrap. | Linux |
| QA-QUIT-01 | COMPLETED | C | [7,440 s cloud supplement accepted](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7861027789). | RE + Linux |
| QA-G1-02 | COMPLETED | L | [Pressure Lock seed 7](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861119118): native automated edits, reopen and null output. Physical listening NOT RUN. | Linux |
| QA-PDC-03 | COMPLETED | N+D | [Native PDC acceptance](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861178853) on exact projection and K5 fixture. | Linux + RE |
| QA-EXPR-10 | COMPLETED | N | [Prototype tests and gaps](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861346510): v2 admission, note expression UI and hosted playback remain open. | Linux |
| QA-ARR-04 | COMPLETED | N | [Windows arrangement report](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861261442): pattern edit, duplicate, automation, undo/redo and persistence. | Linux |
| QA-KEY-12 | COMPLETED | N | [Compensated rebind on Windows](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861395779) passed. | Linux |
| QA-VST-08 | COMPLETED | B | [Native input, automation, independent recall, teardown and pluginval 5/10 passed](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861494668). Replaces QA-VST-13. GDI and native text entry follow-ups remain. | Plugin |
| QA-STUDIO-07 | COMPLETED | T | [Windows functional journey and three captures](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861638264): 222 passed, 2 ignored. Strict Clippy exit 101 → WI-LINT-11; physical audio not run. | Integrator |
| QA-PEDAL-15 | COMPLETED | J | [Native regression reproduced on parent; 123 plugin and six lifetime tests passed on J](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861686007). | Plugin + Linux |
| QA-NOTES-14 | ACTIVE | N | Edit notes across repeated loop passes and tempo changes; switch track while holding a preview, undo/redo, reload and verify no wrong-track event or orphan note. Use the real app path and distinguish simulated input. | Linux + Integrator |
| QA-RACK-16 | READY | K | Verify Forge conversion guard via CLI forge_host regression on K; confirm pre-fix failure with just the test on N, active/malformed refusal before print and bypassed preservation. | Linux + RE |
| QA-REF-11 | READY | W+S | [Portable score and live engine references](https://github.com/mojomast/rizzdaw/blob/84a4d662947d0e2b6dc6fddcbfd26cb9c09f41a2/docs/evidence/forge-lab.md#shared-host-input): compare programs 0 and 32 at 48 kHz on Windows. Report local first differing frame if present; separate cross-platform fingerprints from local parity. | Linux + Plugin |
| QA-SESSION-05 | READY | N | Windows session fixtures: same-name projects in separate folders, moved media and stale save target; verify relink stays local, original preserved, reopen chosen sibling. | RE |
| QA-G7-06 | READY | L | Capture G7 creation and drop evidence and D1 guided bass journey on matching preview. Label physical listening NOT RUN if unavailable. | Linux |
| QA-KEY-09 | FALLBACK | N | Built-in sidechain key matrix: compressor/gate, mute/bypass, remove source, undo and reopen; verify meter follows selected key and falls silent on removal. | Linux |

### Forge Plugin · #6

Own `task/forge-plugin`, VST3 adapter, native editor and host fixtures. Keep one engine,
Option A and legacy state. No new parameter IDs; flag unexposed controls to Interface.

| ID | State | Input | Outcome, scope and acceptance | To |
|---|---|---|---|---|
| PL-BROWSER-01 | COMPLETED | P+V | [128-program selector, modified feedback and session checkpoints](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7861366013). Windows review queued. | QA + Interface |
| PL-AUTO-02 | COMPLETED | P | [Automated drag/replacement, same-block write and restart](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7861481872) at `420b457c`; Linux matched exact VM and test-only diff. | QA |
| PL-GDI-11 | READY | B | [Win32 visual findings](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7861494668): honor text baseline, ensure compact overlay intercepts covered controls, check 720×532 and 1280×720. Supply native comparison points. | QA + Interface |
| PL-SEARCH-10 | READY | B | Native Windows browser text input, search-only key capture and focus release. Verify typing, Backspace, Escape and host shortcut return without changing parameter IDs. | QA + Interface |
| PL-STATE-03 | COMPLETED | P | [Reversed restore, independent values and PCM](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7861540876) at `40c21506`; Linux matched VM and test-only diff. | RE + QA |
| PL-PEDAL-04 | COMPLETED | P+H | [Adopted isolated sustain predicate at J](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7861597872) after reproducing the lane and VST3 fault. | Linux |
| PL-CLOCK-12 | READY | B | Replay valid → missing PPQ for several playing blocks → recovered PPQ through existing VST3 context fixtures. Include stopped/restart and seek. Capture historical onset and output hashes; no timing change. | Linux |
| PL-ROTARY-05 | ACTIVE | P+V | Adapter modifier continuity, reserved Delete, host capture loss and fine entry with shared vectors; no retroactive rescaling or unbalanced end. | Interface |
| PL-PORT-06 | READY | P+S | Use existing Studio patch JSON as input to Plugin import/export fixtures, including routes and patterns. Verify semantic round trip, stable program ID and no mutation on invalid input. | Integrator + RE |
| PL-ENV-07 | READY | P+E | Bind supported ADSR lanes, display canonical curve and prove per-instance restore without new automation IDs. | QA |
| PL-HOST-08 | BLOCKED | P | When an additional approved host is available, verify resize, automation playback and session reopening; report host/version and observed lifecycle. | QA |
| PL-LIFE-09 | FALLBACK | P | Native lifecycle fixture: resize while dragging, detach with queued events, reattach to a new parent; no late writes, leaked callbacks or stuck capture. | QA |

### Shared Forge Interface · #8

Own `task/forge-shared-ui`, `rizz-vm`, reference harness and vectors only. Use existing
catalog ranges, tapers and DSP responses. Every section ships as one coherent compact and
expanded view with logical hit geometry, focus order, labels and change/cancel vectors.

| ID | State | Input | Outcome, scope and acceptance | To |
|---|---|---|---|---|
| IF-BROWSER-01 | COMPLETED | V | [Delivered](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7860724999) replacement rotary, session, search and modified-state contracts from `ea563814`; Linux matched all three tree identities. | Both hosts |
| IF-ENV-01 | COMPLETED | V | [ENV1 ADSR shared section](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7861257314): `b31bd8a2`. Linux matched repository and VM trees. | Both hosts |
| IF-FILTER-02 | ACTIVE | V | Pair cutoff and resonance with mode-aware response, unit readouts and safe reset; verify control endpoints and preview against canonical analysis. | Both hosts + Linux |
| IF-PEAK-07 | READY | V | Prototype an accessible read-only peak/over indicator using supplied host levels, including over-range and unavailable states. Simulate held peaks and reset, label risk without a resonance threshold, no audio callback or automatic gain changes. | Plugin + Integrator |
| IF-OSC-03 | READY | V | Coherent oscillator source, position, mix and tuning section; show active frame and verify independent A/B edits, defaults and pitch labels. | Both hosts |
| IF-LFO-04 | READY | V | Free/sync rates, note/transport origin and modulation preview. Check division labels, phase and inactive states without a second clock. | Both hosts |
| IF-MOD-05 | READY | V | Existing routes: source, destination, bipolar depth and removal; validate full matrix, invalid route, cancellation and canonical patch restore. | Both hosts |
| IF-SEARCH-06 | READY | V | Extend scoped category/search navigation: clear, restore selected identity after filtering, no stale activation, visible keyboard cursor in compact lists. | Both hosts |
| IF-A11Y-07 | FALLBACK | V | Seven-control keyboard/precision/accessibility vectors: invalid entry, unit formatting, tab wrap, Escape, fine reset and readable value announcements. | Both hosts |

### Release Engineering · #9

Own RE-side offline checks and fixtures only. Reconcile genuinely new C1 evidence in the
existing checklist; preserve gates and final-note refusal until dispositions. No new formats.

| ID | State | Input | Outcome, scope and acceptance | To |
|---|---|---|---|---|
| RE-WININV-01 | COMPLETED | W+R | [Locked Windows runtime inventory](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7860788660): Linux checked inventory and lock hashes. Actual module/notice comparison awaits a bundle. | Plugin + QA |
| RE-XPLAT-02 | COMPLETED | R+W | [Windows/Linux checker fixtures](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7860881863): swapped platform, missing module, identity and case collision. Linux verified both evidence hashes, synthetic Windows scope. | Plugin |
| RE-PORT-03 | COMPLETED | P+S | [352 canonical patch matches](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7861077982); via scaling and depth override coverage still open. | Plugin + Integrator |
| RE-ROLLBACK-04 | COMPLETED | L+N | [CLI rollback and rejection fixtures](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7861402898); old and current format controls. | QA |
| RE-ROUTE-10 | ACTIVE | P+S | Extend offline compatibility checker with synthetic via-scaled route and depth override round trips. Detect stripped via and stale depth independently. No adapter edits. | Plugin + Integrator |
| RE-NL-05 | COMPLETED | N+L | [Review complete; approval withheld](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7861653648). Rack print and telemetry tracked separately. | Linux |
| RE-RACK-12 | READY | N+K | Review conversion admission boundaries, historical reopen, reprint and malformed rack handling; flag any alternate entry bypassing the shared check. Static scope independent of Windows. | Linux |
| RE-AUDIO-11 | READY | B+T | Check musical reference portability: swapped channel order, sample format, changed schedule, wrong preset or missing frame rejected. Synthetic comparisons only, no host reruns. | Linux + QA |
| RE-AUTO-06 | READY | R | Reusable evidence check: bind toolchain, lock, commit, tree and module identity; reject stale/mixed input and suppress unchanged work without accepting missing rows. | Linux + QA |
| RE-SCOPE-09 | READY | R+W | Derive notice scope deltas from locked Windows inventory. Distinguish missing runtime licenses from build-only differences; test one missing runtime and one build-only row. | Plugin + Linux |
| RE-C1-07 | BLOCKED | C | On new owner dispositions or QA evidence, bind only the delta, retain MPL/rollback/PE limits and check the private notes gate. | Linux |
| RE-PROV-08 | FALLBACK | R | Deterministic manifest fixtures: shuffled files yield identical digest, missing entry or changed bytes fail. Use synthetic files, no new package. | Plugin + QA |

### Linux Coordinator · #2

Own isolated engine probes and `task/forge-dsp-warp` experiments. No audible adoption from
synthetic wins. Serialized 6/11 GiB admission, 4 GiB reserve. Keep unmodified/level-matched
renders private. Voice-tail change remains deferred. No shared branch integration.

| ID | State | Input | Outcome, scope and acceptance | To |
|---|---|---|---|---|
| LX-K5PDC-01 | COMPLETED | N+D | [Cross-feature test](probes/k5_delayed.rs): K5 once into Forge plus downstream tempo automation. Aligned stereo bit-exact to explicit notes through two swaps; untuned single-note control differs. | RE + QA |
| LX-FILTER-02 | COMPLETED | A+W | [72 whole-node cases](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7860876727), nine matched copies; peak 4.23 on extreme cascade. | Interface + Plugin |
| LX-CLOCK-03 | COMPLETED | W+A | [Eight paired traces](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7860914716) confirmed equivalent-grid PCM divergence. Preserve legacy. | Plugin |
| LX-KEY-04 | COMPLETED | N | [Source replacement](probes/key_rebind.rs) passed: no queued stale detector pulse, correct mute/tap semantics and restored alignment across three buffers. | QA |
| LX-LAB-12 | COMPLETED | W | [Initial Forge Lab delivery](https://github.com/mojomast/rizzdaw/blob/84a4d662947d0e2b6dc6fddcbfd26cb9c09f41a2/docs/evidence/forge-lab.md): 128 presets, 32 paired engine cases, private player and incremental comparison. Includes LX-STAGE-11 and first grid experiment. | Both hosts + QA |
| LX-PW-05 | COMPLETED | A | [Rich-frame reference + held-instrument cost](https://github.com/mojomast/rizzdaw/blob/fa6f54e8bffc919b0dc67191e790da7339083ff1/docs/evidence/forge-lab.md#whole-instrument-stress-and-pulse-width). Reject adaptive rule for live use; no oscillator adoption. | Plugin |
| LX-NOTE-06 | READY | P+H | Stress dense pedal release, re-ID, steal and panic at block boundaries with allocation guard. Compare lane retirement and render identity at 1/8/32 voices. | Plugin |
| LX-MOD-07 | READY | W | Check interrupted 200→2000 Hz ramps with a fresh voice halfway, envelope timing and state transfer; verify plain units and frame accuracy. | Interface |
| LX-LISTEN-08 | COMPLETED | A | [Six factory voices and interrupted velocity route](https://github.com/mojomast/rizzdaw/blob/ffc99d7f5d6ab2440b776a45a7d39172ae24b553/docs/evidence/forge-lab.md#factory-legato), matched private review delivered. CPU triage only. | Plugin + owner |
| LX-RACK-15 | ACTIVE | N | Address the silent layer-loss finding in the shared conversion gate. K implemented, strict test pending admission or Windows QA. Preserve existing projects and bypassed metadata. | QA + RE |
| LX-METER-16 | READY | N | Trace virtual layer IDs to track owners, test peak reduction on a compressor inside an instrument rack, isolation on two owners, bypass/removal reset and unchanged rendered audio. | RE + QA |
| LX-PRISM-14 | READY | W | Prototype a private expressive patch using velocity-scaled motion via the existing matrix: sustained center with an accent-dependent harmonic answer. Compare repeated soft/hard notes, mono fold-down, peak, recall and an unmodulated control. | Interface + owner |
| LX-ARR-10 | READY | N | Test duplicate arrangement region with automation and note endings at loop boundaries. Verify command undo and reopened event positions, and reject hanging voices. | QA |
| LX-GRID-13 | READY | W+A | Follow the corrected 44.1 kHz tie with adversarial equivalent host conversions, PPQ loss/reacquisition and paired callback timing on the same song. Check validity behavior and legacy recall before migration. | Plugin |
| LX-ROLL-09 | FALLBACK | M | Piano-roll snap/drag and preview regression fixture: duplicate pitch, loop wrap, cancel, single undo and focus loss. Isolate any fix for QA. | QA |

For NL1, G1/G7/D1 remain open until their actual evidence is returned. Preserve A6, Q4 and
V13 exceptions. K4 expression stays a test prototype. Do not substitute offline measurements
for owner listening or native hardware evidence. Prioritize usable music workflows over sweeps.
