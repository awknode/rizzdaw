# Round 7 · rolling engineering queue

Resume and handoff: read [inbox 7819939091](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091), `git fetch --no-tags origin task/091-team-handoff` then `git show FETCH_HEAD:docs/handoff/091-queue.md`. Read every eligible row. One primary; newer valid receipts override this snapshot. ACTIVE is assigned; only receiver evidence establishes commencement. Post `ACK ID role full-SHA STARTED` or `BLOCKED — reason` on section PR only at start/blockage. Self-dispatch first eligible READY or independent fallback without waiting. Refill at handoff; maintain ≥10 READY and two FALLBACK per role. [Historical receipts and claims](091-queue-r6.md) · [owner session](091-convergence.md). Carry Round 6 passes; no repeat of unchanged exercises.

Use each input independently on a compatible branch successor; report actual source and parent, tests and limitations. No independent merges. Serialize heavy jobs on admitted warm targets. Preserve host IDs, real-time invariants, original media, recovery and one undo per edit. 1920×1080 recommended, compact smoke. Never publish private fixtures. C1 `251cba2f` frozen · PUBLICATION HOLD · RizzForge suspended.

| Alias | Exact input |
|---|---|
| G | `cd41c53f559518f10e44cdec0e2eb25438d5418e` Windows Studio |
| W | `a2a3dc6c7361a6d694015f67cd4c35ae8a3e3355` combined onset gather, played loops and stereo PWM trial |
| P | `83c8f9142ed57d3c20e3ab2e76ff55e7bb98d0dc` VST3 nearest division |
| S | `a64d64eacaea4c056b1edaf845c94537e6e3b270` Windows chord inversion, degrees and release times |
| O | `a2cd9c0dfb98cda1e0e33a6008b23f3e351b9d88` combined gated I subdivision, arrangement edges, cold collected thaw, keyed drains and glide bins |
| J | `7e512fd4e2f97c3a1984f9b4fe2db8034e59b3a3` shared filter interval, VM `b7a1fc8d08dc388afd27095cc533f45cf1baa751` |
| B | `426c83a433a9cf4f63c2d8bc30e2ac74b354076b` stopped return isolation, slipped note reveal, Snap guard and linked search norms |
| K | `b9018ffccf2aa89d55b383c15dc20957fa082c8f` combined route rank correction, worker cue tickets, gates and parallel drain |
| U | `ee8beed850b4c3be7901bf8cbec23a426d12211d` shared division stepper, VM `eb8865a905db8e6aa48a0e46f451d011c45d8708` |
| I | `17c773fce5b82a2a2e27f03a931a8f2dbffd8cf9` Windows Lantern comparison harness |
| Y | `9b2a79dda332e9d83fac32ee109ff902d78b5a5d` combined octave shifts, repeat dynamics, phrase move, PWM and room trial |
| X | `1b6d6e7fba0d66a21fd19285da5e94392df86f6f` combined scoped MIDI, chord carry, isolated retirement and delay fanout |
| Z | `ac4c07f79de563e94096938f446b2c267ac67e45` combined Notes Escape corrective |
| V | `c080ad615d5c06833c647362a0ceaecdeb682bb7` Windows strum and onset gather |
| Q | `b60416eea5b2ede1f41bc0bb01993154c274b698` combined master prediction and render identity, selection by source range, detector mismatch guard |
| M | `ea32c845b385184a2134f97090076a4961b28053` combined loop copy, cue bridge, stricter tail admission and margin release |
| H | `3a452530d5156897fd35fd58c1068b24e546de14` Round 6 musician pin |
| R | `9f0cb60068ab834f9fd9c180870c127e485bda24` combined Linux units and timing |
| D | `78a8d61fbf9d9817b9cd5b155ffda668ab541bef` shared tempo-guarded sync conversion, VM `ce9a549eb3120972b63186b2094792d4f6c41a6d` |
| N | `e85da7cdb026e8ed6738bc06b184fabbae2db972` [engineering inventory](091-round7-engineering.md), includes restored Studio control API and session benchmark |
| F | `c4399b3f339c0f1afb3e3800f036c222e4f2f160` VST3 |
| E | `c284c6bf10e59226d66a2072e2a32a941cca919e` shared VM through matrix |
| A | `790a4be3f1523a3abbb592c3f2eba4d774eb5b34` Lantern generator |
| L | `fe17fc36f9b851a7277204f46e680a73a9882df8` combined held audition and peak persistence trials |
| T | `74a13c755a6e95f081a236416aa33fc260d8164b` pre-single-pass comparator |
| C | `251cba2fcef174b59c52d2cba01e2ea59245409e` frozen read only |

### Windows Integrator · #8

Native composition → precision editing → reopened arrangement. Own task/forge-studio-playable, -j4 max. Preserve earlier work through G.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| WI-ACCENT-93 | ACTIVE | V | [Assignment](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7894007135) Accent every nth onset with a signed velocity offset, counting chords once. Retain all voices and reject overflow. | Linux |
| WI-FADEUNIT-85 | READY | V | Add exact milliseconds entry for either fade, showing the actual tick-rounded time before commit. Reject invalid, oversize or overlapping fades without shortening the opposite edge. | QA |
| WI-CHAINREST-91 | READY | V | Add explicit advance to next empty step for the current pitch, skipping sustained overlaps without changing the sequence. Stop at a clipped edge and retain the last valid cursor on failure. | Linux |
| WI-POINTERGATE-94 | READY | V | Add explicit duration pickup from primary note to step entry. Match known advance/gate combinations exactly; preserve settings and explain unsupported durations. | Linux |
| WI-SPLITFADE-92 | READY | V | Display both resulting automatic fades before splitting audio inside an existing fade. Distinguish blocked cuts and untouched neighbors. Preserve source offsets, gain and Undo. | QA |
| WI-NUDGE-62 | READY | G | Add exact numeric source-offset editor to slip controls with available head/tail and cancellation. | QA |
| WI-XCURVE-63 | READY | G | Offer supported fade shape choices at overlap, show both resulting lengths and reopen. | Linux |
| WI-REGION-64 | READY | G | Set rehearsal loop from multiple selected clips with exact first/last edge and visible bounds. | QA |
| WI-CHANNEL-65 | READY | G | Selected mixer channel strip: expose insert count, pan reset and linked device navigation with keyboard focus return. | Linux |
| WI-SOLO-66 | READY | G | Add explicit clear solos action with affected track count and single undo. | QA |
| WI-VOICEMARK-95 | READY | V | Visually distinguish primary and gathered voices during roll editing, including offscreen counts. Maintain contrast and keyboard focus without changing note or history state. | QA |
| WI-REVERSE-97 | READY | V | Expose clip direction in the audio inspector with retained source range, generated-pattern protection, Undo and original-byte checks. | QA |
| WI-SEARCH-68 | FALLBACK | G | Add clear and restore keyboard focus for a sample query without restarting playback. | Linux |
| WI-ZOOM-69 | FALLBACK | G | Fit selected notes to visible range preserving active pitch in compact and full layouts. | QA |
| WI-LANTERN-73 | READY | I | Compare 4096-frame f32-LE stereo blocks against [Linux fingerprints](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7889002908). Instrument sine-table entry bits and test an isolated table substitution to establish causality; preserve external expectations. | RE |
| WI-LOOPNUDGE-96 | READY | V | Slide rehearsal range by its own duration in either direction, preserving enablement and length. Guard project limits, text entry and Undo. | QA |

### Windows Verification · #7

Independent native input → recovery → adversarial output. Separate physical observations from simulated input. Keep original projects intact.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| QA-NOTEESC-105 | ACTIVE | Z | [Assignment](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7893966607) Windows Escape after rejected or invalid I input. Preserve roll focus and history; second Escape exits. Carry passing QA-RATCHET-101 rows forward. | Linux |
| QA-HEADROOM-104 | READY | Q | Native compact and full mixer plus render preview. Check fixed −1 dB limiter, +6 dB fader, bypass, stem-only and last-mix label after change/Undo. No file publication from stale confirmation. | Linux |
| QA-ARRANGEKEY-103 | READY | V | Test arrangement keyboard edges across overlapping, locked and contiguous clips. Compare cursor placement and history after ties, held keys, focus loss and zero/end stops. | WI |
| QA-CLIPNAME-102 | READY | W | Native rename in inspector with live typing armed. Verify text input, invalid name correction, OS blur and Undo. Reopen a renamed overlapping pair with automatic crossfades on and compare its PCM. | Linux |
| QA-LOOPCOPY-97 | READY | M | Native volume and cutoff Copy to loop with disabled rehearsal playback. Verify preview and exclusive-end guard, occupied-loop refusal, one Undo and reopen. | Linux |
| QA-GATE-98 | READY | K | Native Notes: combine O onset pickup, P pitch/velocity, half and three-quarter gates with chords. Check final-cell Back, same-key destination refusal, one Undo and reopen. | Linux |
| QA-INVERSION-100 | READY | S | Stamp both inversions on native desktop. Compare actual pitches, edge refusals, compact keyboard access, history, original media and reopen. | WI |
| QA-ENDPOINT-85 | READY | G | Device picker keyboard cancel, unavailable remembered device and stopped Apply, distinguish null endpoint. | WI |
| QA-STALE-86 | READY | G | Browser no-match reset while preview active; check selection identity before import and undo. | WI |
| QA-LOCK-87 | READY | R | NTFS competing destination during final publication; keep competing bytes, no partial directory. | Linux |
| QA-CRASH-88 | READY | R | Dirty MIDI recovery at non-ASCII path after forced shutdown; prove guarded save and original backup. | Linux |
| QA-BANKPATH-89 | READY | R | NTFS junction, read-only and case-fold duplicate bank identities; preserve imported source. | Linux |
| QA-UNITS-90 | READY | R | Native mapped cutoff and glide text entry, wrong-unit refusal and single undo across focus switches. | Linux |
| QA-FULL-91 | READY | R | Disposable constrained destination during stem writing: inspect cleanup, session survival and fresh retry. | Linux |
| QA-GUARD-92 | READY | R | Malformed direct markers versus absent marker, open preserving and worker export on Windows. | Linux |
| QA-GATHER-106 | READY | W | Native Ctrl+Shift+U across offscreen attacks and doubles, then velocity edit, Undo and L on a slipped group. Check typing isolation and rehearsal limits. | Linux |
| QA-TITLE-93 | FALLBACK | G | Long Unicode titles and compact output action hit areas under software scale changes. | WI |
| QA-CLIPBOARD-94 | FALLBACK | H | Switch projects with copied notes; check stale selection, unavailable targets and cancel paths. | Linux |

### Forge Plugin · #6

VST3 playable controls → host-state integrity → native expression. Own task/forge-plugin; host-neutral dependencies from E or explicitly pinned successors, no new audio owner.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| PL-PERIOD-92 | ACTIVE | P+U | [Assignment](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7893969838) Connect ms/s input to free-rate VST3 LFOs. Single reciprocal gesture, refuse sync or changed host state. Verify reload and automation IDs. | IF |
| PL-BANDPAIR-91 | READY | P+J | Mount the shared two-filter interval in VST3. Update during host automation, show bypass and reversed intervals, preserve all parameter IDs and gesture counts. | IF |
| PL-TIME-71 | READY | F+E | Feed host tempo into LFO rate captions; show unavailable transport distinctly. | IF |
| PL-PITCH-72 | READY | F+E | Install composite pitch entry with signed cents and one host gesture per commit. | QA |
| PL-RULER-73 | READY | F+E | Render envelope time ruler from shared geometry across resize; preserve drag bounds. | IF |
| PL-TRAVEL-74 | READY | F+E | Paint bipolar destination travel and clipped extents including inverted via routes. | IF |
| PL-FOCUS-75 | READY | F+E | Implement host traversal of collapsed controls and modal focus restoration from VM vectors. | QA |
| PL-LEVEL-76 | READY | F+E | Expose measured sample peak and unavailable true peak in editor status with independent hold reset. | QA |
| PL-DIAG-77 | READY | F | Surface rejected state or missing recipe in host editor while preserving last valid sound. | Linux |
| PL-COMPARE-78 | READY | F | Offer read-only loaded versus edited parameter difference list with jump to control, no automation write. | WI |
| PL-ZERO-79 | READY | F | Add bounded regression harness for zero-frame flush then dense bend and program generation swap. | Linux |
| PL-BUDGET-80 | READY | F | Report dropped event counters from non-audio editor polling without changing queue sizes. | Linux |
| PL-DIVSTEP-93 | READY | P+U | Mount the exact shared division stepper for both synced LFOs. Disable endpoints, issue one host gesture per step and preserve automation identity. | IF |
| PL-UTF-81 | FALLBACK | F | Preserve normalized display of very long patch names under scale and resize without truncating state. | QA |
| PL-TRACE-82 | FALLBACK | F | Add offline host gesture trace comparison for double-click reset vs text entry. | QA |
| PL-TAB-18 | BLOCKED | F | Retain earlier section restoration claim pending receiver disposition. | QA |
| PL-HOST-08 | BLOCKED | F | Requires additional approved commercial host. | QA |

### Shared Forge Interface · #8

Accessible interaction → edit summaries → cross-host vectors. Own task/forge-shared-ui. No host publication or synthesis.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| IF-SYNCRATIO-62 | ACTIVE | D | [Assignment](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7894194724) Reduced synchronized LFO ratio and first shared cycle across straight, dotted and triplet divisions. | Hosts |
| IF-ROLL-56 | READY | U | Add shared gesture rollback state for cutoff ruler edits. Retain exact initial value across focus escape, cancellation and incoming host replacement; distinguish commit from no-op. | Hosts |
| IF-BANKERR-41 | READY | E | Specific portable-session vs raw patch import diagnostics with malformed envelope and empty-set vectors. | Hosts |
| IF-PATCHDIFF-42 | READY | E | Filterable edited controls grouped by voice/oscillator/filter with canonical physical old and new values. | Plugin |
| IF-BEND-43 | READY | E | Shared bend display from normalized input, center detent, semitones, cents and accessibility descriptions. | Hosts |
| IF-VOICECOUNT-44 | READY | E | Held, releasing and stolen voice count presentation from host snapshots; unknown states must be explicit. | Hosts |
| IF-MULTI-45 | READY | E | Render multi-destination macro summary with deterministic order, range direction and overflow detail. | Hosts |
| IF-MATRIXSEARCH-46 | READY | E | Search matrix by source/via including disabled rows, stable row identities and selection return. | Plugin |
| IF-ADSRLOCK-47 | READY | E | Axis-constrained envelope handle gestures with fine mode, bounds and cancel vectors. | WI |
| IF-ORIGIN-48 | READY | E | Distinguish known factory, renamed embedded, edited and missing patch origins without deriving fallback sounds. | Linux |
| IF-MEASURE-49 | READY | E | Shared numerical precision labels for near-zero and sub-ms values; avoid displaying nonzero times as zero. | Hosts |
| IF-PIN-50 | READY | E | Pinned performance controls layout model keyed by descriptors, invalidation after bank changes. | Hosts |
| IF-CYCLECOUNT-63 | READY | U | Derive complete LFO cycles and fractional remainder over a host beat range. Distinguish unavailable tempo and unsupported ramps from zero cycles. | Hosts |
| IF-LABEL-38 | FALLBACK | E | Unicode-safe custom-label elision with accessible full names. | Hosts |
| IF-EMPTY-51 | FALLBACK | E | Empty filtered preset list and keyboard reset vectors retaining active patch identity. | WI |

### Release Engineering · #9

Independent source fixtures → sample comparisons → resource and failure measurements. No public private-source material or distribution. Serialize admitted warm runs.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| RE-COLLECT-300 | ACTIVE | O | [Assignment](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7893888645) Rune and Studio groups running after KEYCUT 3/3. Collected cold thaw, cue identity, teardown, indexed navigation and gated subdivision. | Linux |
| RE-ANCHOR-277 | READY | B | Follow [drum RMS failure](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7888432450). Release rizz-media --lib stretch::experiment -- --include-ignored --nocapture --test-threads=1; both ratios, close pair, marker, stereo pitch, scalar/reused bits and paired costs. | Linux |
| RE-STAMP-301 | READY | Y | [Successor batch](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7893810175) Studio master_ceiling compact_strips_stay_contained onset_range phrase_move repeat_notes ratchet_note step_octave chord_stamp_inversion step_pick toolbar_is_one and strict lint. Engine tailcut_room tailcut_rejects_stale_channel under allocator guard. | Linux |
| RE-PWM-302 | READY | Y | DSP release --lib moving_pwm_junctions -- --ignored --nocapture --test-threads=1. Compare 21 controls with both references and paired lane costs. | Linux |
| RE-CUECACHE-303 | READY | L | [Release Rune lib](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7894126537) selected_mix_cue_cached selected_mix_cue_queue selected_mix_cue_press note_span; Studio notes_loop notes_escape. Verify interruption, failed progress, retirement credit and replay. | Linux |
| RE-ENCODE-296 | READY | K | Extend [hot master sweep](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7892333679) to actual Float32 and integer files. Independently count pre-clamp overloads vs decoded saturation including exact unity, partial last block and pre-roll. | Linux |
| RE-EDGES-281 | READY | B | Check trimmed_note_readout, quantize_pattern and final_write_silences_nonfinite_samples. Compare hidden vs shortened counts, slipped seek, same-pitch rollback and serial sample scrubbing. Carry placement success at X. | Linux |
| RE-GRAPH-267 | READY | N | Rune --lib --release studio_graph_scale -- --ignored --nocapture --test-threads=1. Measure 8/16/32, PDC, hashes, deadline bursts, setup wall and peak RSS. | Linux |
| RE-MIP-269 | READY | W | Release rizz-dsp --lib moving_mip -- --include-ignored --nocapture --test-threads=1. Check exact stereo and level selection then compare restored margins at 1/3/7/16 lanes. | Linux |
| RE-REBIND-278 | READY | Y | Rune lib release -- --include-ignored stopped_return_ownership stale_key_waiting --nocapture --test-threads=1. Compare actual held cancellation vs panic, old return at 144000, fresh attack at 283264 and blocked retirement. | Linux |
| RE-NAV-274 | READY | K | Run combined Studio clip_navigation, slim_layout_geometry and toolbar_arrows. Confirm skipped clips, no history on jumps, title clearance and the carried note at tick 960. | Linux |
| RE-TRIM-275 | READY | K | Compare drag_create_sizes and slipped 44.1/48 kHz endpoint attacks against scheduled PCM and validate rollback. Carry count, trimmed_pair, SEAM and six_boundaries passes. | Linux |
| RE-FIXED-253 | READY | R | Odd-offset imported fixed PCM with end impulse: 120→118→114→132, separate source, played length and warnings. | Linux |
| RE-EMPTY-254 | READY | R | Mutate known preset to unknown plus empty set, verify each mutation, classify info/validate/overview/render and Studio with anonymous control. | Linux |
| RE-DELAY-249 | READY | R+T | Nested parallel group with Shaper on g1, assert nonzero PDC and compare compensated taps separately across pins. | Linux |
| RE-SCALE-255 | READY | R | Serialized release forge_capacity --matrix 48000 256 at 8/16/32 separately. Retain timing quantiles, misses, CPU and RSS. | Linux |
| RE-DRUMLIFE-256 | READY | R | Save three generations, retain backup, collection and recovery; build reachability manifest for drum media with no deletion. | Linux |
| RE-TEMP-257 | READY | R | Interrupt durable drum publication between two files, assert previous project can open and new attempt can recover. | Linux |
| RE-BUS-259 | READY | R | Sidechain impulse across delayed group and parallel send; isolate key leakage and duck onset against dry baseline. | Linux |
| RE-STREAM-260 | READY | R | Compare peak resident memory across 8/64/128-bar repeated sources at fixed tap count; separate stage disk and live working set. | Linux |
| RE-WARP-261 | READY | R | Build independent linked stereo attack/tonal test corpus for current stretch; measure pitch, delay and image drift. | Linux |
| RE-PEAKHOLD-304 | READY | L | Release engine moving_pitch_hold including ignored rows. Report circular phase, pitch, losses, coupled frames, runs and paired cost. | Linux |
| RE-STACK-305 | READY | W | Release DSP moving_pwm_stack including ignored rows under allocator guard. Report carrier controls, stereo residuals and paired costs. Studio notes_gather after serialized run. | Linux |
| RE-WAV-262 | FALLBACK | R | Malformed short WAV metadata and missing media in collection; verify source-preserving diagnostics. | QA |
| RE-STATE-263 | FALLBACK | R | Cross-check portable patch state roundtrip with non-ASCII device names and opaque fields. | Plugin |
| RE-C1-07 | BLOCKED | C | New physical owner disposition required. | Linux |

### Linux Coordinator · #2

Own task/rune-live-integration. [Principal backlog](091-principal.md). One consolidated checkpoint after verification. Linux build_slot.py, 6/11 GiB admission and 4 GiB reserve.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| LX-KEYBYPASS-216 | ACTIVE | Q | [Assignment](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7894186515) Compressor bypass and re-enable across unequal PDC. Measure pending key ownership, dry continuity and detector reset. | RE |
| LX-ROOMBOUND-224 | READY | Y | Quantify quiet-gap termination on isolated room buses after burst and sparse one-sided impulses. Include downstream delayed feedback and mandatory hard time limit. | RE |
| LX-PHRASEALIGN-225 | READY | W | Align the end of a selection to the cursor with a checked common offset. Reject clipped pickups, held pitches and stale previews. Keep one undo and the primary index. | WI |
| LX-VOICEBOUND-169 | READY | X | Add bounded missing-attack diagnostics for same-pitch retrigger and release stealing under real pedal overlaps. Preserve source identity, sample timing and allocation guards. | Plugin |
| LX-UNIFY-123 | READY | R | Compare shared score/live pedal and chase over non-divisor blocks; capture first edge divergence. | Plugin |
| LX-PDC-127 | READY | R | Compare changing latency across nested buses, duck and parallel returns; correct time mapping. | RE |
| LX-RESIDENT-128 | READY | R | Compute media reachability across historical snapshots and collection; bound memory without deleting originals. | RE |
| LX-SPLICE-129 | READY | G | Inspect split and slip continuity under reverse and gain, compare sample boundaries and retained media. | WI |
| LX-REPLAY-139 | READY | N | Compare graph fixture output across controller reopen, fresh compile and variable render blocks; capture first sample differing on automation or return tails. | RE |
| LX-STRUMSET-227 | READY | W+V | Integrate signed chord spreads with fixed release edges, duplicate identities and stationary collision protection. Preview every onset. | WI |
| LX-CUEBLUR-228 | READY | W | Revoke held cue requests on lost focus and session changes before first callback or during release, even after queued replacement. | RE |
| LX-MIPEDGE-229 | READY | W | Separate harmonic loss at moving PWM mip thresholds from seam error using a time-varying filtered reference and reversed sweeps. | RE |
| LX-RETURNCLOCK-230 | READY | W | Check automation through stopped pre/post sends into a tempo-dependent return. Compare rounded event frames across rates and cuts. | RE |
| LX-COLLECTREF-231 | READY | W | Validate shared freeze backing across collected relocation, historical snapshots and stale aliases. Exercise partial missing generations and rollback. | RE |
| LX-BEATCUT-232 | READY | W | Prototype source-preserving phrase slicing at explicit warp anchors. Refuse reversal or ambiguous cuts and prove adjacent frame continuity. | RE |
| LX-BOUNDS-130 | FALLBACK | R | Verify RIFF and frame arithmetic at 96 kHz with partial last blocks and memory writers. | RE |
| LX-ROLL-09 | FALLBACK | R | Reproduce pointer capture cancellation after viewport scroll and clip changes; preserve original selection. | WI |
| LX-GRID-13 | BLOCKED | A | Preserve first difference at sample 69, requires paired intermediate signals. | Plugin |
