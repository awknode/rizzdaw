# Round 7 · rolling engineering queue

[Joint Round 7 development checkpoint](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7896893960) · [Native exercise](091-live.md#round-7--studio-composition-and-delivery) · [Verified build and branch inventory](091-round7-engineering.md). Use Z for independent composition and acceptance.

Resume and handoff: read [inbox 7819939091](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091), `git fetch --no-tags origin task/091-team-handoff` then `git show FETCH_HEAD:docs/handoff/091-queue.md`. Read every eligible row. One primary; newer valid receipts override this snapshot. ACTIVE is assigned; only receiver evidence establishes commencement. Post `ACK ID role full-SHA STARTED` or `BLOCKED — reason` on section PR only at start/blockage. Self-dispatch first eligible READY or independent fallback without waiting. Refill at handoff; maintain ≥10 READY and two FALLBACK per role. [Historical receipts and claims](091-queue-r6.md) · [owner session](091-convergence.md). Carry Round 6 passes; no repeat of unchanged exercises.

Use each input independently on a compatible branch successor; report actual source and parent, tests and limitations. No independent merges. Serialize heavy jobs on admitted warm targets. Preserve host IDs, real-time invariants, original media, recovery and one undo per edit. 1920×1080 recommended, compact smoke. Never publish private fixtures. C1 `251cba2f` frozen · PUBLICATION HOLD · RizzForge suspended.

| Alias | Exact input |
|---|---|
| G | `cd41c53f559518f10e44cdec0e2eb25438d5418e` Windows Studio |
| W | `f8053bafe23d2da66b9de05755a6b92098f614d4` combined release alignment, Room, bypass, stereo PWM and beat slicing trials |
| P | `1e2fd51b336aa6e85f23f800adf94e1c2dc8628d` VST3 common pair spans and cutoff pitch readout |
| S | `a64d64eacaea4c056b1edaf845c94537e6e3b270` Windows chord inversion, degrees and release times |
| O | `844dd86c99570cb2481dad2bd3622175c02d12a0` editor: earlier and later rehearsal copies and exact loop shift |
| J | `c2266d0da25cebc5f6d29ab7051458e5769f15b9` shared synchronized phase pairs, VM `ccd9b2586331fb9b7d1dc68ac0d133ec2c245db6` |
| B | `426c83a433a9cf4f63c2d8bc30e2ac74b354076b` stopped return isolation, slipped note reveal, Snap guard and linked search norms |
| K | `b9018ffccf2aa89d55b383c15dc20957fa082c8f` combined route rank correction, worker cue tickets, gates and parallel drain |
| U | `ee8beed850b4c3be7901bf8cbec23a426d12211d` shared division stepper, VM `eb8865a905db8e6aa48a0e46f451d011c45d8708` |
| I | `17c773fce5b82a2a2e27f03a931a8f2dbffd8cf9` Windows Lantern comparison harness |
| Y | `9b2a79dda332e9d83fac32ee109ff902d78b5a5d` combined octave shifts, repeat dynamics, phrase move, PWM and room trial |
| X | `02a5d8a72390d79ac23a53f54f80537b78c87844` research: reordered tracks, reversible warp splits, cancellable PCM validation and origin pickup |
| Z | `302ca335afd2ef5d706b452d556c501e0b0ff8a6` verified Round 7 musician checkpoint, combined inspector corrective on `14bfa80d` |
| V | `d505935bee69d53016855c0f0f1cc83d22376d09` Windows previous empty step and split fade preview |
| Q | `014697f1e6b7582f4e6014ce0a8144d0cd9a34fd` editor: one-pass Notes copy and audible fade preservation at EOF |
| M | `ea32c845b385184a2134f97090076a4961b28053` combined loop copy, cue bridge, stricter tail admission and margin release |
| H | `5100a88edbd7c71f51546307d3d1f21cc46a895e` research: shared key with independently compensated detectors |
| R | `9f0cb60068ab834f9fd9c180870c127e485bda24` combined Linux units and timing |
| D | `1f55b7c85b1253a91b8bbf664eb00d3539685c73` shared cutoff pitch entry, VM `94d35d1f8a40beb282724d91244a3f36704d6514` |
| N | `e85da7cdb026e8ed6738bc06b184fabbae2db972` [engineering inventory](091-round7-engineering.md), includes restored Studio control API and session benchmark |
| F | `c4399b3f339c0f1afb3e3800f036c222e4f2f160` VST3 |
| E | `c284c6bf10e59226d66a2072e2a32a941cca919e` shared VM through matrix |
| A | `790a4be3f1523a3abbb592c3f2eba4d774eb5b34` Lantern generator |
| L | `7a5880a7766344c5e4f542efffd8f38bff02b799` research: admitted grouped inverse, key exchange, return clocks, context and initial warp budget |
| T | `74a13c755a6e95f081a236416aa33fc260d8164b` pre-single-pass comparator |
| C | `251cba2fcef174b59c52d2cba01e2ea59245409e` frozen read only |

### Windows Integrator · #8

Native composition → precision editing → reopened arrangement. Own task/forge-studio-playable, -j4 max. Preserve earlier work through G.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| WI-DUPRANGE-99 | ACTIVE | V | [Exact bar-count duplicate](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7895248877) for audio. Preview placements and refuse protected or occupied ranges before one undoable edit. | QA |
| WI-HEADTAIL-102 | READY | V | Add trim-to-playhead commands for either edge of the selected audio clip. Show lost frames, honor minimum length and pair guards, preserve offset and Undo. | QA |
| WI-VELRAMP-103 | READY | V | Add two-endpoint velocity ramp by distinct onset to grouped Notes, with common velocity for simultaneous voices. Preview endpoints and reject a single onset or invalid targets atomically. | Linux |
| WI-FADEPAIR-100 | READY | V | Add a linked in/out fade duration entry for one placement. Preview both rounded lengths and reject intersecting fades atomically. Preserve the single-edge controls. | QA |
| WI-TRIMREAD-101 | READY | V | Show exact source frame head and exclusive tail during audio edge drag, distinguishing virtual silence and reversed playback. Keep the live preview out of history. | Linux |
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
| QA-ARRANGEKEY-103 | ACTIVE | V | [Started](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7898412991). Test arrangement keyboard edges across overlapping, locked and contiguous clips. Compare cursor placement and history after ties, held keys, focus loss and zero/end stops. | WI |
| QA-LOOPPASS-110 | READY | O | Native Notes on a disabled loop: preview one pass earlier and later, escape, apply and undo. Confirm held-note rejection and stale selection, compare stored notes on reopen. | Linux |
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
| QA-CLIPBOARD-94 | FALLBACK | Z | Switch projects with copied notes; check stale selection, unavailable targets and cancel paths. | Linux |

### Forge Plugin · #6

VST3 playable controls → host-state integrity → native expression. Own task/forge-plugin; host-neutral dependencies from E or explicitly pinned successors, no new audio owner.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| PL-CUTOFFENTRY-104 | ACTIVE | P+D | [Started](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7898067694). Consume VM pitch entry for the two cutoff fields. Check note spelling and signed cents, stale host writes, cancel and single gesture with numeric-entry parity. | IF |
| PL-STATERETURN-97 | READY | P | Invalidate pending synchronized conversion when host state is restored with matching displayed controls but a different patch generation. Exercise stale confirmation and fresh retry. | QA |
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
| IF-PATCHDIFF-42 | ACTIVE | J | [Started](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7898277178). Filterable edited controls grouped by voice/oscillator/filter with canonical physical old and new values. | Plugin |
| IF-FILTERSPAN-71 | READY | D | Derive the signed pitch interval between two filter cutoffs and admissible linked transpose bounds. Preserve detuning and reject out-of-range pairs before returning either edit. | Hosts |
| IF-PHASERANGE-72 | READY | J | Enumerate simultaneous base LFO boundaries in a half-open song selection with exact count and bounded first/last positions. Include negative pickups and empty ranges. | Hosts |
| IF-KEYTRACK-73 | READY | J | Show the signed tracking slope and effective filter frequency across a selected keyboard interval. Compare zero and negative tracking against the shared reference note. | Hosts |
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
| RE-CHAIN-317 | ACTIVE | L | [Admitted](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7898122266). [Combined 317–319 and 322–324](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7897991615): media marker, reversal, legacy and admission checks; engine return clock and key exchange; Rune context, post-roll, cache and edge checks. Keep one serial run per group. | Linux |
| RE-ANCHOR-277 | READY | B | Follow [drum RMS failure](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7888432450). Release rizz-media --lib stretch::experiment -- --include-ignored --nocapture --test-threads=1; both ratios, close pair, marker, stereo pitch, scalar/reused bits and paired costs. | Linux |
| RE-FADEPCM-321 | READY | Q | Rune --lib --bin studio notes_loop_copy phrase_move_preview phrase_end_preview split_read split_print inspector_fade_limit clip_context_menu. Test slipped holds and Undo, silent playhead and three-rate actual PCM fade preservation. | Linux |
| RE-KEYORDER-325 | READY | X | Engine --lib tailcut_key_reorder tailcut_key_source: verify display-order changes preserve actual key history but a twin taking its rank starts cold. | Linux |
| RE-LOOPBACK-326 | READY | O | Rune --lib --bin studio notes_loop_copy notes_loop_shift notes_loop_extend. Signed offsets, exact release, held notes, slip, Escape, Enter, stale edits and clock wrap. Carry split controls from Q. | Linux |
| RE-WARPREAD-327 | READY | X | [Queued](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7898362693). Media beatcut_mailbox beatcut_cancel beatcut_budget beatcut_legacy plus resample integration. Check one-byte refusal before reading, structural Undo, NaN vs cancellation, sample alignment and reverse padding. Include Rune --lib selected_mix_cue_context_origin. | Linux |
| RE-KEYFAN-328 | READY | H | Engine --lib tailcut_key_fan. Confirm correct sibling history and individual post-cut tap switches after 128/256/384-frame arrivals. | Linux |
| RE-ENCODE-296 | READY | K | Extend [hot master sweep](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7892333679) to actual Float32 and integer files. Independently count pre-clamp overloads vs decoded saturation including exact unity, partial last block and pre-roll. | Linux |
| RE-EDGES-281 | READY | B | Check trimmed_note_readout, quantize_pattern and final_write_silences_nonfinite_samples. Compare hidden vs shortened counts, slipped seek, same-pitch rollback and serial sample scrubbing. Carry placement success at `25c70df2`. | Linux |
| RE-GRAPH-267 | READY | N | Rune --lib --release studio_graph_scale -- --ignored --nocapture --test-threads=1. Measure 8/16/32, PDC, hashes, deadline bursts, setup wall and peak RSS. | Linux |
| RE-MIP-269 | READY | W | Release rizz-dsp --lib moving_mip -- --include-ignored --nocapture --test-threads=1. Check exact stereo and level selection then compare restored margins at 1/3/7/16 lanes. | Linux |
| RE-REBIND-278 | READY | Y | Rune lib release -- --include-ignored stopped_return_ownership stale_key_waiting --nocapture --test-threads=1. Compare actual held cancellation vs panic, old return at 144000, fresh attack at 283264 and blocked retirement. | Linux |
| RE-NAV-274 | READY | K | Run combined Studio clip_navigation, slim_layout_geometry and toolbar_arrows. Confirm skipped clips, no history on jumps, title clearance and the carried note at tick 960. | Linux |
| RE-TRIM-275 | READY | K | Compare drag_create_sizes and slipped 44.1/48 kHz endpoint attacks against scheduled PCM and validate rollback. Carry count, trimmed_pair, SEAM and six_boundaries passes. | Linux |
| RE-FIXED-253 | READY | R | Odd-offset imported fixed PCM with end impulse: 120→118→114→132, separate source, played length and warnings. | Linux |
| RE-DELAY-249 | READY | R+T | Nested parallel group with Shaper on g1, assert nonzero PDC and compare compensated taps separately across pins. | Linux |
| RE-SCALE-255 | READY | R | Serialized release forge_capacity --matrix 48000 256 at 8/16/32 separately. Retain timing quantiles, misses, CPU and RSS. | Linux |
| RE-DRUMLIFE-256 | READY | R | Save three generations, retain backup, collection and recovery; build reachability manifest for drum media with no deletion. | Linux |
| RE-TEMP-257 | READY | R | Interrupt durable drum publication between two files, assert previous project can open and new attempt can recover. | Linux |
| RE-BUS-259 | READY | R | Sidechain impulse across delayed group and parallel send; isolate key leakage and duck onset against dry baseline. | Linux |
| RE-STREAM-260 | READY | R | Compare peak resident memory across 8/64/128-bar repeated sources at fixed tap count; separate stage disk and live working set. | Linux |
| RE-WARP-261 | READY | R | Build independent linked stereo attack/tonal test corpus for current stretch; measure pitch, delay and image drift. | Linux |
| RE-WAV-262 | FALLBACK | R | Malformed short WAV metadata and missing media in collection; verify source-preserving diagnostics. | QA |
| RE-STATE-263 | FALLBACK | R | Cross-check portable patch state roundtrip with non-ASCII device names and opaque fields. | Plugin |
| RE-C1-07 | BLOCKED | C | New physical owner disposition required. | Linux |

### Linux Coordinator · #2

Own task/rune-live-integration. [Principal backlog](091-principal.md). One consolidated checkpoint after verification. Linux build_slot.py, 6/11 GiB admission and 4 GiB reserve.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| LX-SENDPDC-285 | ACTIVE | H | [Started](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7898380252). Redistribute source-chain latency at fixed output latency with delayed parallel sends. Compare automated dry and wet clocks around the source cut with compensated controls. | RE |
| LX-WARPCROP-291 | READY | X | Crop a prepared phrase to two existing boundaries and rebase destination spans. Preserve file-time provenance in reverse and compare pitched isolated audition to original slice prints. | RE |
| LX-LOOPHALF-292 | READY | O | Halve or double the stored rehearsal span from its first tick. Refuse odd half ticks and excessive bounds. Preserve enablement, transport and Undo. | QA |
| LX-KEYPROMOTE-293 | READY | H | Change a single shared-key compressor from a muted post tap to pre during drain. Compare its first fresh key and the untouched parallel path in both delay orientations. | RE |
| LX-CUESWAP-294 | READY | X | Replace an active audition with a shorter contextual cue mid-release. Verify ticket ownership, stale release keys, callback continuity and final packet retirement at a non-divisor size. | RE |
| LX-SPLITHEAD-295 | READY | O | Compare split choices after a nonzero slip and source trim with one-frame rounding ties. Expose the first incompatible sample rate in the clip menu and verify stale rejection. | QA |
| LX-UNIFY-123 | READY | R | Compare shared score/live pedal and chase over non-divisor blocks; capture first edge divergence. | Plugin |
| LX-PDC-127 | READY | R | Compare changing latency across nested buses, duck and parallel returns; correct time mapping. | RE |
| LX-RESIDENT-128 | READY | R | Compute media reachability across historical snapshots and collection; bound memory without deleting originals. | RE |
| LX-SPLICE-129 | READY | G | Inspect split and slip continuity under reverse and gain, compare sample boundaries and retained media. | WI |
| LX-REPLAY-139 | READY | N | Compare graph fixture output across controller reopen, fresh compile and variable render blocks; capture first sample differing on automation or return tails. | RE |
| LX-MIPEDGE-229 | READY | W | Separate harmonic loss at moving PWM mip thresholds from seam error using a time-varying filtered reference and reversed sweeps. | RE |
| LX-COLLECTREF-231 | READY | W | Validate shared freeze backing across collected relocation, historical snapshots and stale aliases. Exercise partial missing generations and rollback. | RE |
| LX-BOUNDS-130 | FALLBACK | R | Verify RIFF and frame arithmetic at 96 kHz with partial last blocks and memory writers. | RE |
| LX-ROLL-09 | FALLBACK | R | Reproduce pointer capture cancellation after viewport scroll and clip changes; preserve original selection. | WI |
| LX-GRID-13 | BLOCKED | A | Preserve first difference at sample 69, requires paired intermediate signals. | Plugin |
