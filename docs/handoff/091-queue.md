# Round 7 · rolling engineering queue

Resume and handoff: read [inbox 7819939091](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091), `git fetch --no-tags origin task/091-team-handoff` then `git show FETCH_HEAD:docs/handoff/091-queue.md`. Read every eligible row. One primary; newer valid receipts override this snapshot. ACTIVE is assigned; only receiver evidence establishes commencement. Post `ACK ID role full-SHA STARTED` or `BLOCKED — reason` on section PR only at start/blockage. Self-dispatch first eligible READY or independent fallback without waiting. Refill at handoff; maintain ≥10 READY and two FALLBACK per role. [Historical receipts and claims](091-queue-r6.md) · [owner session](091-convergence.md). Carry Round 6 passes; no repeat of unchanged exercises.

Use each input independently on a compatible branch successor; report actual source and parent, tests and limitations. No independent merges. Serialize heavy jobs on admitted warm targets. Preserve host IDs, real-time invariants, original media, recovery and one undo per edit. 1920×1080 recommended, compact smoke. Never publish private fixtures. C1 `251cba2f` frozen · PUBLICATION HOLD · RizzForge suspended.

| Alias | Exact input |
|---|---|
| G | `cd41c53f559518f10e44cdec0e2eb25438d5418e` Windows Studio |
| W | `a2f7212638e3870c0d1fc3f0a231a7e884a92115` Windows native step entry |
| P | `f95d6f4cf7b46c2a1a765a6e0954772746eddb9f` VST3 playable keybed |
| S | `99cd54af23b35d7aae281fcf5863944230b2c2c9` Windows native scale highlights |
| O | `03ae1c3044bef226f2c148c42223c1904ec5fa58` combined automation projection, scheduler model and fixture lint repairs |
| J | `4937fc85b05416c1e77328c427506c35460bfd71` shared paired LFO periods |
| B | `426c83a433a9cf4f63c2d8bc30e2ac74b354076b` stopped return isolation, slipped note reveal, Snap guard and linked search norms |
| K | `7793a0bb84136687fd0bd5af317c0665462a03a2` combined repeat, margin notices, return-clock probes, cue delivery and peak diagnostics |
| U | `5f19504450ee21d963183a1ac5efcac4247b6f4b` accessible cutoff ruler and LFO rate controls |
| I | `17c773fce5b82a2a2e27f03a931a8f2dbffd8cf9` Windows Lantern comparison harness |
| Y | `38f8a662a6d6287bc6125fe8f0bf569ca341fcfd` cross-clip MIDI, held-key cancellation and resident source generation guards |
| X | `1b6d6e7fba0d66a21fd19285da5e94392df86f6f` combined scoped MIDI, chord carry, isolated retirement and delay fanout |
| Z | `f9ed5118235075cb504337532a7126306c1b86a3` Windows chord stamp and single-note repeat |
| V | `33193033d2bd7f6c5b7c9b9a1905359bf287dd01` grouped split, cue, trim ruler, dynamic hop and return automation trials |
| Q | `157aad38f064c41db584e90d7d943bd7229711e2` combined timing transforms, Swell and return-chain trials |
| M | `650dcd45e45bc4d6a61d7034a2846a608cec390c` Q plus mixer range editor |
| H | `3a452530d5156897fd35fd58c1068b24e546de14` Round 6 musician pin |
| R | `9f0cb60068ab834f9fd9c180870c127e485bda24` combined Linux units and timing |
| D | `df543d28693dea220ebd257e3f8188ede6be8bcf` DSP mip and direct freeze trials |
| N | `e85da7cdb026e8ed6738bc06b184fabbae2db972` [engineering inventory](091-round7-engineering.md), includes restored Studio control API and session benchmark |
| F | `c4399b3f339c0f1afb3e3800f036c222e4f2f160` VST3 |
| E | `c284c6bf10e59226d66a2072e2a32a941cca919e` shared VM through matrix |
| A | `790a4be3f1523a3abbb592c3f2eba4d774eb5b34` Lantern generator |
| L | `6196e56ed10f8f8e0c94943e51b98c876b12ab3f` independent Lab stock engine |
| T | `74a13c755a6e95f081a236416aa33fc260d8164b` pre-single-pass comparator |
| C | `251cba2fcef174b59c52d2cba01e2ea59245409e` frozen read only |

### Windows Integrator · #8

Native composition → precision editing → reopened arrangement. Own task/forge-studio-playable, -j4 max. Preserve earlier work through G.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| WI-STEPGATE-75 | ACTIVE | S | [Separate step advance from gate duration](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7890479876). Half/three-quarter/full gate, retain velocity, disable fractional ticks and keep Back symmetric. | Linux |
| WI-KEYLABEL-80 | READY | S | Display tonic and diatonic degree beside row names when space permits, including accidentals outside the key, without hiding pitch or changing hit areas. Verify compact and full-height layouts. | Linux |
| WI-PICKUP-76 | READY | Z | Place step cursor at selected onset without changing note data, reveal it horizontally on long scores, guard stale selection, maintain keyboard focus. | QA |
| WI-RELABEL-77 | READY | Z | Add exact editable clip name in the arrangement inspector, preserve IDs, MIDI and source file names; handle whitespace, cancellation, undo and reopen. | QA |
| WI-INVERT-78 | READY | Z | Add root, first and second inversion to chord stamping. Show the exact voicing, reject out-of-range top notes, preserve one undo and keyboard operation. | Linux |
| WI-RATCHET-79 | READY | Z | Subdivide one selected note into a typed number of strikes, distributing residual ticks exactly. Refuse zero-length gates or attacks colliding with stationary notes, preview before commit. | Linux |
| WI-NUDGE-62 | READY | G | Add exact numeric source-offset editor to slip controls with available head/tail and cancellation. | QA |
| WI-XCURVE-63 | READY | G | Offer supported fade shape choices at overlap, show both resulting lengths and reopen. | Linux |
| WI-REGION-64 | READY | G | Set rehearsal loop from multiple selected clips with exact first/last edge and visible bounds. | QA |
| WI-CHANNEL-65 | READY | G | Selected mixer channel strip: expose insert count, pan reset and linked device navigation with keyboard focus return. | Linux |
| WI-SOLO-66 | READY | G | Add explicit clear solos action with affected track count and single undo. | QA |
| WI-CURSOR-67 | READY | G | Navigate arrange to previous/next clip edge by keyboard, deterministic ties, no accidental clip move. | QA |
| WI-SEARCH-68 | FALLBACK | G | Add clear and restore keyboard focus for a sample query without restarting playback. | Linux |
| WI-ZOOM-69 | FALLBACK | G | Fit selected notes to visible range preserving active pitch in compact and full layouts. | QA |
| WI-LANTERN-73 | READY | I | Compare 4096-frame f32-LE stereo blocks against [Linux fingerprints](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7889002908). Instrument sine-table entry bits and test an isolated table substitution to establish causality; preserve external expectations. | RE |
| WI-REST-70 | READY | W | Advance step cursor without inserting a note, with explicit rest length and clip end stop. Test pickup, pitch retention and unchanged undo depth. | Linux |

### Windows Verification · #7

Independent native input → recovery → adversarial output. Separate physical observations from simulated input. Keep original projects intact.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| QA-FADE-82 | ACTIVE | G | [Interrupt linked fades](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7890301321), Alt slip and adjacent crossfade by Escape and focus loss; verify originals and history. | WI |
| QA-DOCK-95 | READY | V | Native docked Notes: select trimmed on an untrimmed clip, then Delete, Backspace, Ctrl+X and Ctrl+D. Prove both MIDI and arrangement survive. Check split, repeat split and Undo separately. | Linux |
| QA-MARGIN-96 | READY | K | Verify new right-margin notices on click, sweep and reverse drag, last-cell hit and viewport vs clip boundary on native Windows. Exercise R on two notes, fractional refusal, Esc, Undo, and save/reopen. Text results only. | Linux |
| QA-MIXER-83 | READY | G | Native narrow strip numeric gain rejection, keyboard navigation and retained mixer scroll. | WI |
| QA-REPLACE-84 | READY | G | Dirty edited instrument A/B then replacement cancel and confirm; reopen and compare original MIDI. | WI |
| QA-ENDPOINT-85 | READY | G | Device picker keyboard cancel, unavailable remembered device and stopped Apply, distinguish null endpoint. | WI |
| QA-STALE-86 | READY | G | Browser no-match reset while preview active; check selection identity before import and undo. | WI |
| QA-LOCK-87 | READY | R | NTFS competing destination during final publication; keep competing bytes, no partial directory. | Linux |
| QA-CRASH-88 | READY | R | Dirty MIDI recovery at non-ASCII path after forced shutdown; prove guarded save and original backup. | Linux |
| QA-BANKPATH-89 | READY | R | NTFS junction, read-only and case-fold duplicate bank identities; preserve imported source. | Linux |
| QA-UNITS-90 | READY | R | Native mapped cutoff and glide text entry, wrong-unit refusal and single undo across focus switches. | Linux |
| QA-FULL-91 | READY | R | Disposable constrained destination during stem writing: inspect cleanup, session survival and fresh retry. | Linux |
| QA-GUARD-92 | READY | R | Malformed direct markers versus absent marker, open preserving and worker export on Windows. | Linux |
| QA-TITLE-93 | FALLBACK | G | Long Unicode titles and compact output action hit areas under software scale changes. | WI |
| QA-CLIPBOARD-94 | FALLBACK | H | Switch projects with copied notes; check stale selection, unavailable targets and cancel paths. | Linux |

### Forge Plugin · #6

VST3 playable controls → host-state integrity → native expression. Own task/forge-plugin; host-neutral dependencies from E or explicitly pinned successors, no new audio owner.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| PL-ROUTE-70 | ACTIVE | F+E | [Mount destination inspection](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7890033710) and recover row focus after route deletion in VST3. | IF |
| PL-RATE-87 | READY | P+U | Mount shared LFO coarse/fine increments in VST3, preserving one host gesture per click, endpoint disabled state, sync and focus. | IF |
| PL-CUTOFF-88 | READY | P+U | Mount the physical-frequency ruler in the plugin. Preserve keyboard increments, exact-value cancellation, host gesture boundaries, pointer capture and disabled reason. | IF |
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
| PL-UTF-81 | FALLBACK | F | Preserve normalized display of very long patch names under scale and resize without truncating state. | QA |
| PL-TRACE-82 | FALLBACK | F | Add offline host gesture trace comparison for double-click reset vs text entry. | QA |
| PL-TAB-18 | BLOCKED | F | Retain earlier section restoration claim pending receiver disposition. | QA |
| PL-HOST-08 | BLOCKED | F | Requires additional approved commercial host. | QA |

### Shared Forge Interface · #8

Accessible interaction → edit summaries → cross-host vectors. Own task/forge-shared-ui. No host publication or synthesis.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| IF-BANDS-55 | ACTIVE | J | [Add octave-band readout](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7890474792) and nearest musical pitch to frequency inspection with cents, non-finite and disabled states, no parameter quantization. | Hosts |
| IF-SYNCPREVIEW-57 | READY | J | Add read-only nearest synchronized division preview from a free LFO rate and host tempo. Report signed timing error, deterministic ties and unavailable tempo, without modifying the patch. | Hosts |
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
| IF-LABEL-38 | FALLBACK | E | Unicode-safe custom-label elision with accessible full names. | Hosts |
| IF-EMPTY-51 | FALLBACK | E | Empty filtered preset list and keyboard reset vectors retaining active patch identity. | WI |

### Release Engineering · #9

Independent source fixtures → sample comparisons → resource and failure measurements. No public private-source material or distribution. Serialize admitted warm runs.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| RE-EDITOR-284 | ACTIVE | X | [Compiling together with ENTRY-287 and DELTA-288](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890127695): grouped lengths, step carry, preview, pickup, Back, legato, chord stamp, scoped selection and signed delay fanout. | Linux |
| RE-CEIL-252 | READY | R | Sweep master ±6 dB around limiter, capture pre/post peaks and Float32 vs integer saturation. | Linux |
| RE-ANCHOR-277 | READY | B | Follow [drum RMS failure](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7888432450). Release rizz-media --lib stretch::experiment -- --include-ignored --nocapture --test-threads=1; both ratios, close pair, marker, stereo pitch, scalar/reused bits and paired costs. | Linux |
| RE-HOP-289 | READY | K | Serialized engine release --lib tonal_warp::motion isolated_return_rearm -- --include-ignored --nocapture --test-threads=1. Compare independent pitch RMS/p95, leakage, width and shared vs isolated peak maps; retain paired hop costs. Test wet renewal vs expired input one sample apart. | Linux |
| RE-CUE-290 | READY | K | [Combined warm delta](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890477462): Rune lib selected_mix_cue, note_span, split_notes_at, repeat_notes, fanout_pdc_return; Studio open_roll_select_all, trimmed_ruler, split_notes_at, repeat_notes, roll_margin, drawn_notes_respect. Guarded playback, invalidation and left return at 6775/6776. | Linux |
| RE-RESERVE-283 | READY | Y | Engine release --lib resident_reserve -- --include-ignored --nocapture --test-threads=1. Require hits, generation and range rejection, output bits, allocation guard and serial/copy/exchange timing including miss bursts. | Linux |
| RE-EDGES-281 | READY | B | Check trimmed_note_readout, quantize_pattern, placement_rejects_partial_timing_edits and final_write_silences_nonfinite_samples. Compare hidden vs shortened counts, slipped seek, same-pitch rollback and serial sample scrubbing. | Linux |
| RE-GRAPH-267 | READY | N | Rune --lib --release studio_graph_scale -- --ignored --nocapture --test-threads=1. Measure 8/16/32, PDC, hashes, deadline bursts, setup wall and peak RSS. | Linux |
| RE-MIP-269 | READY | D | Release rizz-dsp --lib moving_mip -- --include-ignored --nocapture --test-threads=1. Check exact stereo and level selection then compare restored margins at 1/3/7/16 lanes. | Linux |
| RE-FREEZE-270 | READY | D | Rune --lib --release freeze_probe -- --include-ignored --nocapture --test-threads=1. Check verified source roundtrip, rollback, direct-vs-backing samples downstream of filter, pan and fader. | Linux |
| RE-REBIND-278 | READY | Y | Rune lib release -- --include-ignored stopped_return_ownership stale_key_waiting --nocapture --test-threads=1. Compare actual held cancellation vs panic, old return at 144000, fresh attack at 283264 and blocked retirement. | Linux |
| RE-NAV-274 | READY | Q | Run combined Studio clip_navigation, slim_layout_geometry, toolbar_model_matches and toolbar_arrows. Confirm skipped clips, no history on jumps, title clearance and the carried note at tick 960. | Linux |
| RE-TRIM-275 | READY | X | Check trimmed_pair, note_count_readout, drawn_notes_respect and drag_create_sizes. Compare slipped 44.1/48 kHz endpoint attacks against scheduled PCM and validate rollback. Carry SEAM and six_boundaries passes. | Linux |
| RE-MIXRANGE-276 | READY | M | Rune lib and Studio mixer_range filters. Independently compare stored mixer automation before/after duplication, leading gap, end guard, stale undo, rejected collisions and swap failure. Preserve static faders and send routing. | Linux |
| RE-FIXED-253 | READY | R | Odd-offset imported fixed PCM with end impulse: 120→118→114→132, separate source, played length and warnings. | Linux |
| RE-EMPTY-254 | READY | R | Mutate known preset to unknown plus empty set, verify each mutation, classify info/validate/overview/render and Studio with anonymous control. | Linux |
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
| LX-TAILCUT-174 | ACTIVE | V | [Model bounded post-range DSP drain](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7890509582) on a shadow export graph. Feed source silence after the cut, exclude following clips, compare to an explicit silent continuation. | RE |
| LX-KEYROWS-176 | READY | K+S | Adapt document scale and root to combined Notes. Keep trim shading and group selection, preserve chromatic edits and protect exact-entry focus. Verify stored/reopened root and unchanged score. | WI |
| LX-CUEBRIDGE-177 | READY | K | Exercise the single-credit cue through the real test renderer after monitoring. Include partial Stop, delayed wet input and same-rate renegotiation; prioritize the original transport and verify zero callback allocations. | RE |
| LX-PHASESCAN-178 | READY | K | Measure the minimum resolvable two-note spacing under linked rotation by sweeping unison separation and channel overlap. Compare first independent peak, demixed pitch drift and side energy against isolated controls. | RE |
| LX-MIXSEAM-179 | READY | K | Add a grouped copy-to-loop transform for mixer automation with strict half-open destination, deterministic overlap refusal, immutable revision checks, and exact first/last tick preview. | WI |
| LX-PWM-126 | READY | R | Measure moving PWM junctions against oversampled reference and prototype local slope correction. Require preserved harmonics, alias and cost pairs. | RE |
| LX-VOICEBOUND-169 | READY | X | Add bounded missing-attack diagnostics for same-pitch retrigger and release stealing under real pedal overlaps. Preserve source identity, sample timing and allocation guards. | Plugin |
| LX-UNIFY-123 | READY | R | Compare shared score/live pedal and chase over non-divisor blocks; capture first edge divergence. | Plugin |
| LX-FREEZE-124 | READY | D | Extend source prototype to versioned archive and independently verified thaw. Check project namespace collisions, edits and history before any UI mount. | RE |
| LX-PDC-127 | READY | R | Compare changing latency across nested buses, duck and parallel returns; correct time mapping. | RE |
| LX-RESIDENT-128 | READY | R | Compute media reachability across historical snapshots and collection; bound memory without deleting originals. | RE |
| LX-SPLICE-129 | READY | G | Inspect split and slip continuity under reverse and gain, compare sample boundaries and retained media. | WI |
| LX-REPLAY-139 | READY | N | Compare graph fixture output across controller reopen, fresh compile and variable render blocks; capture first sample differing on automation or return tails. | RE |
| LX-BOUNDS-130 | FALLBACK | R | Verify RIFF and frame arithmetic at 96 kHz with partial last blocks and memory writers. | RE |
| LX-ROLL-09 | FALLBACK | R | Reproduce pointer capture cancellation after viewport scroll and clip changes; preserve original selection. | WI |
| LX-GRID-13 | BLOCKED | A | Preserve first difference at sample 69, requires paired intermediate signals. | Plugin |
