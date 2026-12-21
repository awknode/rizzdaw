# Round 7 · rolling engineering queue

[Joint Round 7 development checkpoint](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7896893960) · [Native exercise](091-live.md#round-7--studio-composition-and-delivery) · [Verified build and branch inventory](091-round7-engineering.md). Use Z for independent composition and acceptance.

Resume and handoff: read [inbox 7819939091](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091), `git fetch --no-tags origin task/091-team-handoff` then `git show FETCH_HEAD:docs/handoff/091-queue.md`. Read every eligible row. One primary; newer valid receipts override this snapshot. ACTIVE is assigned; only receiver evidence establishes commencement. Post `ACK ID role full-SHA STARTED` or `BLOCKED — reason` on section PR only at start/blockage. Self-dispatch first eligible READY or independent fallback without waiting. Refill at handoff; maintain ≥10 READY and two FALLBACK per role. [Historical receipts and claims](091-queue-r6.md) · [owner session](091-convergence.md). Carry Round 6 passes; no repeat of unchanged exercises.

Use each input independently on a compatible branch successor; report actual source and parent, tests and limitations. No independent merges. Serialize heavy jobs on admitted warm targets. Preserve host IDs, real-time invariants, original media, recovery and one undo per edit. 1920×1080 recommended, compact smoke. Never publish private fixtures. C1 `251cba2f` frozen · PUBLICATION HOLD · RizzForge suspended.

| Alias | Exact input |
|---|---|
| G | `cd41c53f559518f10e44cdec0e2eb25438d5418e` Windows Studio |
| W | `f8053bafe23d2da66b9de05755a6b92098f614d4` combined release alignment, Room, bypass, stereo PWM and beat slicing trials |
| P | `949e7c98aed8f414cadd551f36412a3fbbd7fd6c` VST3 composite oscillator pitch entry |
| S | `a64d64eacaea4c056b1edaf845c94537e6e3b270` Windows chord inversion, degrees and release times |
| O | `dfaf58cedf5413f34d648595294ee1848fd5829a` editor: exact scaling from either end of the rehearsal pass |
| J | `5c34abcd12a26609ee536f21752c46f3074a8cbe` shared LFO boundary enumeration, linked filter bounds, patch differences, VM `de112b6c9ae2bb7316b15af2127f41aa747c4940` |
| B | `426c83a433a9cf4f63c2d8bc30e2ac74b354076b` stopped return isolation, slipped note reveal, Snap guard and linked search norms |
| K | `b9018ffccf2aa89d55b383c15dc20957fa082c8f` combined route rank correction, worker cue tickets, gates and parallel drain |
| U | `68106283f7e8ec98fc814aa0f68bf2aa1d12366b` research: checked sinc length, exact crop ranges and repeated detector changes |
| I | `17c773fce5b82a2a2e27f03a931a8f2dbffd8cf9` Windows Lantern comparison harness |
| Y | `9b2a79dda332e9d83fac32ee109ff902d78b5a5d` combined octave shifts, repeat dynamics, phrase move, PWM and room trial |
| X | `02a5d8a72390d79ac23a53f54f80537b78c87844` research: reordered tracks, reversible warp splits, cancellable PCM validation and origin pickup |
| Z | `302ca335afd2ef5d706b452d556c501e0b0ff8a6` verified Round 7 musician checkpoint, combined inspector corrective on `14bfa80d` |
| V | `d505935bee69d53016855c0f0f1cc83d22376d09` Windows previous empty step and split fade preview |
| Q | `014697f1e6b7582f4e6014ce0a8144d0cd9a34fd` editor: one-pass Notes copy and audible fade preservation at EOF |
| M | `ea32c845b385184a2134f97090076a4961b28053` combined loop copy, cue bridge, stricter tail admission and margin release |
| H | `c6673f5ecad3e3bf2f22246ef2014a9f3b59738d` research: looped crop audition and raw/preview levels |
| R | `9f0cb60068ab834f9fd9c180870c127e485bda24` combined Linux units and timing |
| D | `09a3bdf5813a8d8850a5b6cd2681f65fe6b4ab2a` editor: earlier and later fade-safe split choices |
| N | `e85da7cdb026e8ed6738bc06b184fabbae2db972` [engineering inventory](091-round7-engineering.md), includes restored Studio control API and session benchmark |
| F | `c4399b3f339c0f1afb3e3800f036c222e4f2f160` VST3 |
| E | `c284c6bf10e59226d66a2072e2a32a941cca919e` shared VM through matrix |
| A | `790a4be3f1523a3abbb592c3f2eba4d774eb5b34` Lantern generator |
| L | `39bc4d2cfe31c32dae62cbe3717aa4f3870eb076` editor: cross-rate splice and release loss, modified vertical arrow guard |
| T | `74a13c755a6e95f081a236416aa33fc260d8164b` pre-single-pass comparator |
| C | `251cba2fcef174b59c52d2cba01e2ea59245409e` frozen read only |

### Windows Integrator · #8

Native composition → precision editing → reopened arrangement. Own task/forge-studio-playable, -j4 max. Preserve earlier work through G.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| WI-DUPRANGE-99 | ACTIVE | V | [Exact bar-count duplicate](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7895248877) for audio. Preview placements and refuse protected or occupied ranges before one undoable edit. | QA |
| WI-EDGEGUARD-100 | READY | V+Z | [Corrective](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7898663489) for [native Ctrl+Right mutation](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7898698124). Adapt Z guard ahead of selection/nudge, exercise both Ctrl mappings and blocked seek. | QA |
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
| QA-LOOPEND-113 | ACTIVE | O | [Started](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7899346029). Shift+Page Up/Down in Notes: double and halve from the release. Check enabled state, odd lengths, negative starts, selection and Undo/Redo. | Linux |
| QA-SPLITPAIR-114 | READY | D | Use 48 kHz PCM at 120 BPM on ticks 3–43 with fades 13/23. At tick 18 verify separate common cuts 16 and 20. Apply the later one, undo, extend the release one tick and confirm the later option disappears. | Linux |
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
| PL-PHASEPAIR-105 | ACTIVE | P+J | [Assigned](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7899358619). Display both synchronized LFO positions and next common boundary. Check negative pickup, transport discontinuity, stale tempo and no host writes. | IF |
| PL-DIFFRESTORE-106 | READY | P | Exercise the loaded baseline through patch import, host state replacement and preset changes. Reject retained reset gestures from an earlier parameter generation, including matching effective values. | QA |
| PL-RULER-73 | READY | F+E | Render envelope time ruler from shared geometry across resize; preserve drag bounds. | IF |
| PL-TRAVEL-74 | READY | F+E | Paint bipolar destination travel and clipped extents including inverted via routes. | IF |
| PL-FOCUS-75 | READY | F+E | Implement host traversal of collapsed controls and modal focus restoration from VM vectors. | QA |
| PL-LEVEL-76 | READY | F+E | Expose measured sample peak and unavailable true peak in editor status with independent hold reset. | QA |
| PL-DIAG-77 | READY | F | Surface rejected state or missing recipe in host editor while preserving last valid sound. | Linux |
| PL-COMPARE-78 | READY | P+J | Mount shared patch_diff_view with section filters, accessibility text and jump to control. No host parameter write on navigation. | WI |
| PL-ZERO-79 | READY | F | Add bounded regression harness for zero-frame flush then dense bend and program generation swap. | Linux |
| PL-BUDGET-80 | READY | F | Report dropped event counters from non-audio editor polling without changing queue sizes. | Linux |
| PL-DIVSTEP-93 | READY | P+J | Mount the exact shared division stepper for both synced LFOs. Disable endpoints, issue one host gesture per step and preserve automation identity. | IF |
| PL-FILTERSPAN-107 | READY | P+J | Mount linked filter transpose bounds. Revalidate both cutoff wires on commit, reject stale automation before either write and bracket both host gestures on success. | IF |
| PL-UTF-81 | FALLBACK | F | Preserve normalized display of very long patch names under scale and resize without truncating state. | QA |
| PL-TRACE-82 | FALLBACK | F | Add offline host gesture trace comparison for double-click reset vs text entry. | QA |
| PL-TAB-18 | BLOCKED | F | Retain earlier section restoration claim pending receiver disposition. | QA |
| PL-HOST-08 | BLOCKED | F | Requires additional approved commercial host. | QA |

### Shared Forge Interface · #8

Accessible interaction → edit summaries → cross-host vectors. Own task/forge-shared-ui. No host publication or synthesis.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| IF-KEYTRACK-73 | DONE | J | [Started](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7899128100). Show signed tracking slope and effective filter frequency across a keyboard interval. Compare zero and negative tracking against the reference note. | Hosts (done at pin `f81b45a0`) |
| IF-DIFFROUTE-74 | DONE | J | Group effective matrix changes by routing slot. Identify reassignments separately from depth, via and enablement changes; retain stable jump targets through filter changes. | Plugin (done at pin `29f40a8a`) |
| IF-FILTERMATCH-75 | DONE | J | Compute a target second cutoff from the first and a signed pitch interval. Preserve cents, bound both directions and reject unrepresentable requested intervals without silently clamping. | Hosts (done at pin `d7f5ac34`) |
| IF-BEND-43 | DONE | E | Shared bend display from normalized input, center detent, semitones, cents and accessibility descriptions. | Hosts (done at pin `fd48ff44`) |
| IF-VOICECOUNT-44 | DONE | E | Held, releasing and stolen voice count presentation from host snapshots; unknown states must be explicit. | Hosts (done at pin `27295ee2`) |
| IF-MULTI-45 | DONE | E | Render multi-destination macro summary with deterministic order, range direction and overflow detail. | Hosts (done at pin `a50e933d`) |
| IF-MATRIXSEARCH-46 | DONE | E | Search matrix by source/via including disabled rows, stable row identities and selection return. | Plugin (done at pin `26d22a01`) |
| IF-ADSRLOCK-47 | DONE | E | Axis-constrained envelope handle gestures with fine mode, bounds and cancel vectors. | WI (done at pin `8514a11e`) |
| IF-ORIGIN-48 | DONE | E | Distinguish known factory, renamed embedded, edited and missing patch origins without deriving fallback sounds. | Linux (done at pin `e1602112`) |
| IF-MEASURE-49 | DONE | E | Shared numerical precision labels for near-zero and sub-ms values; avoid displaying nonzero times as zero. | Hosts (done at pin `59fad9f2`) |
| IF-PIN-50 | DONE | E | Pinned performance controls layout model keyed by descriptors, invalidation after bank changes. | Hosts (done at pin `4dd3f33c`) |
| IF-CYCLECOUNT-63 | DONE | J | Derive complete LFO cycles and fractional remainder over a host beat range. Distinguish unavailable tempo and unsupported ramps from zero cycles. | Hosts (done at pin `d7f5ac34`) |
| IF-LABEL-38 | DONE | E | Unicode-safe custom-label elision with accessible full names. | Hosts (done at pin `88ea93c2`) |
| IF-EMPTY-51 | DONE | E | Empty filtered preset list and keyboard reset vectors retaining active patch identity. | WI (done at pin `27295ee2`) |
| IF-ENVPOINTS-76 | DONE | E | Exact envelope segment endpoints in seconds and sustain ratio for visualization, covering implicit defaults, edited wires and cancellation without quantization. | Hosts (done at pin `8095259b`) |
| IF-OSCPOS-77 | DONE | E | Oscillator wavetable position and waveform-choice presentation exact across both oscillators, including bipolar positions and implicit defaults. | Hosts (done at pin `e9a42498`) |
| IF-MATRIXSLOT-78 | DONE | E | Per-slot occupancy summary across all canonical destinations in stable order, distinguishing enabled, depth-zero and override-disabled routes without renumbering. | Plugin (done at pin `e04c62b0`) |
| IF-PRESETDIRTY-79 | DONE | E | Preset modified-state presentation vectors distinguishing factory-exact, scalar-edited, matrix-edited and representation-only states through canonical effective comparison. | Hosts (done at pin `e9a42498`) |
| IF-GLIDE-80 | DONE | E | Exact glide time readout in milliseconds across descriptor endpoints and log-taper wires, including zero and cancellation. | Hosts (done at pin `488051d2`) |
| IF-DRIVEPAIR-81 | DONE | E | Paired filter drive readout distinguishing independent values, with exact canonical units and reset vectors. | Hosts (done at pin `a3e97095`) |
| IF-UNISON-82 | DONE | E | Unison count and detune presentation exact across integer steps, including single-voice collapse and endpoint vectors. | Hosts (done at pin `3e83ba4a`) |
| IF-VELOBLOCK-83 | DONE | E | Velocity-sourced routing visibility per canonical matrix destination, exact effective depth signs and disabled-state disclosure. | Plugin (done at pin `5b28a2ef`) |
| IF-CASCADE-84 | DONE | E | Cascade and negative-routing readout exact across all mode combinations, distinguishing series ordering without approximation. | Hosts (done at pin `695b55f3`) |
| IF-VOWEL-85 | DONE | E | Vowel parameter presentation exact across the canonical range, including endpoints, fine adjustment and cancellation vectors. | Hosts (done at pin `3b83e321`) |
| IF-KEYBEDSPAN-86 | DONE | E | Keyboard span presentation for a held chord with exact semitone distances from the reference note. | Hosts (done at pin `bd54dfd4`) |
| IF-QUERYWRAP-87 | DONE | E | Browser cursor wraparound vectors at both filtered-list ends retaining query and active patch identity. | WI (done at pin `901425a3`) |
| IF-WARPPAIR-88 | DONE | E | Oscillator warp mode and amount presentation exact across both oscillators, distinguishing inert warp amounts when the mode bypasses warping, with endpoints and cancellation vectors. | Hosts (done at pin `4175d880`) |
| IF-SPREADPAIR-89 | DONE | E | Unison spread and blend readout exact across the canonical ratio range, including center detent, endpoints and independence between oscillators. | Hosts (done at pin `8546d313`) |
| IF-ENVCURVE-90 | DONE | E | Envelope attack/decay/release curve presentation exact in signed percent, distinguishing linear center from bent segments without quantization. | Hosts (done at pin `2452ff64`) |
| IF-LFOGLOBAL-91 | DONE | E | Per-LFO global/local timing visibility exact across all four LFOs, distinguishing shared timing ownership from independent rates without renumbering. | Plugin (done at pin `cd1a86e2`) |
| IF-MACROPAIR-92 | DONE | E | Macro performance-range presentation exact for paired minimum and maximum wires, including inverted ranges and exact endpoint readout. | Hosts (done at pin `5acb21f1`) |
| IF-BENDRANGE-93 | DONE | E | Bend range presentation exact in semitones across the canonical range, including signed range interaction with bend display zero. | Hosts (done at pin `d18ee9f6`) |
| IF-KEYFOLLOW-94 | DONE | E | Key-sourced routing visibility per canonical matrix destination mirroring velocity coverage, with exact effective depth signs. | Plugin (done at pin `0a368035`) |
| IF-RANDOMSCAN-95 | DONE | E | Random-sourced routing visibility exact across slots, distinguishing per-note random reseed semantics in accessibility text. | Hosts (done at pin `1bc53eec`) |
| IF-PATTERNCOUNT-96 | DONE | E | Rate-pattern step count and division summary exact across all four LFOs, including mixed straight/dotted/triplet steps without approximation. | Hosts (done at pin `a549edf0`) |
| IF-DRIVEPATH-97 | DONE | E | Filter drive gain staging readout exact in dB relative to the canonical 36 dB maximum, including zero-drive bypass disclosure. | Hosts (done at pin `e3837573`) |
| IF-METASEARCH-98 | DONE | E | Scoped factory metadata query vectors for bank, genre and character fields with exact quoting and no full-text leakage. | WI (done at pin `e3837573`) |
| IF-RETRIGTEXT-99 | DONE | E | Envelope retrigger-mode presentation exact across restart, legato and reset-to-zero, including gate interaction accessibility text. | Hosts (done at pin `2ae83127`) |
| IF-OSCMIX-100 | DONE | E | Oscillator mix balance presentation exact across the canonical crossfade range, including center detent, endpoints and per-patch cancellation vectors. Done at pin `f962ba2c`. | Hosts |
| IF-ENVTIMESUM-101 | DONE | E | Total envelope duration readout exact in milliseconds excluding sustain hold, covering implicit defaults and edited wires without quantization. Done at pin `6d6006b2`. | Hosts |
| IF-FILTERROUTE-102 | DONE | E | Filter serial/parallel routing presentation exact with audible-consequence accessibility text, distinguishing canonical routing states without inventing unsupported topologies. Done at pin `68b4bde9`. | Hosts |
| IF-VOICEMODE-103 | DONE | E | Poly/mono voice-mode presentation exact with mono retrigger interaction disclosure, covering explicit and implicit defaults. Done at pin `af7edc04`. | Hosts |
| IF-LFOSHAPE-104 | DONE | E | Per-LFO waveform-shape readout exact across all canonical shapes including random/sample-and-hold variants, with per-voice vs global interaction text. Done at pin `b84b7438`. | Hosts |
| IF-MATRIXDEPTHPAIR-105 | DONE | E | Paired preset-versus-override matrix depth presentation exact per slot, distinguishing effective depth source without renumbering. Done at pin `e3b2387e`. | Plugin |
| IF-PRESETTAG-106 | DONE | E | Factory preset tag presentation exact in canonical order, distinguishing immutable factory tags from custom preset absence without inventing metadata. Done at pin `422d3c44`. | Hosts |
| IF-MACROSLOTS-107 | DONE | E | Macro slot occupancy summary across all canonical macro targets in stable order, distinguishing assigned, inverted and empty assignments. Done at pin `878397bb`. | Hosts |
| IF-DRIVEMIX-108 | DONE | E | Filter drive interaction with mix readout exact, distinguishing pre-saturation gain staging from post-filter level without conflating the two. Done at pin `1a9e8543`. | Hosts |
| IF-ENVVELOCITY-109 | DONE | E | Envelope velocity sensitivity presentation exact across the canonical range, including zero-sensitivity disclosure and endpoints. Done at pin `1a9e8543`. | Hosts |
| IF-BROWSERCOUNT-110 | DONE | E | Filtered/unfiltered preset count readout exact during query editing, retaining active patch identity and never conflating cursor with selection. Done at pin `1de1661d`. | WI |
| IF-GAINPAIR-111 | DONE | E | Oscillator level pairing readout exact in canonical units across both oscillators, including zero-level inaudibility disclosure and endpoints. Done at pin `1de1661d`. | Hosts |
| IF-GLIDETRIGGER-112 | DONE | E | Glide trigger mode presentation exact across always and legato with mono/poly interaction disclosure, covering implicit defaults and explicit overrides. Done at pin `2151d7ae`. | Hosts |
| IF-POLYPHONY-113 | DONE | E | Polyphony limit readout exact as integer voices across the canonical 1-32 range, distinguishing mono-mode independence without renumbering. Done at pin `2151d7ae`. | Hosts |
| IF-LFOORIGIN-114 | DONE | E | Per-LFO phase origin presentation exact across transport, note and free anchors with per-voice versus shared phase interaction exact. Done at pin `2151d7ae`. | Plugin |
| IF-LFOBIPOLAR-115 | DONE | E | Bipolar/unipolar LFO output presentation exact with signed output range per shape and canonical default states. Done at pin `4ad52aa2`. | Hosts |
| IF-OSCRANDOM-116 | DONE | E | Oscillator random phase presentation exact across both oscillators, distinguishing per-note reseed semantics in accessibility text. Done at pin `4ad52aa2`. | Hosts |
| IF-RESPAIR-117 | DONE | E | Filter resonance pairing readout exact in canonical ratio units across both filters, including zero-resonance disclosure and endpoints. Done at pin `4ad52aa2`. | Hosts |
| IF-KEYRANGE-118 | DONE | E | Factory preset key-range presentation exact in note names across the canonical library, honestly absent for custom presets. Done at pin `7b641d2d`. | Hosts |
| IF-MATRIXVIA-119 | DONE | E | Via-modulated matrix depth presentation exact per slot, distinguishing unscaled effective depth from via-scaled runtime depth without conflation. Done at pin `7b641d2d`. | Plugin |
| IF-ENVSUSTAIN-120 | DONE | E | Envelope sustain level readout exact in percent across the canonical ratio range, including zero-sustain disclosure and endpoints. Done at pin `7b641d2d`. | Hosts |
| IF-BANKPARTITION-121 | DONE | E | Factory bank partition summary exact with per-bank preset counts across the canonical library, never approximated. Done at pin `7b641d2d`. | Hosts |
| IF-STEALING-122 | DONE | E | Voice stealing presentation exact for mono, legato and poly modes at the polyphony limit, distinguishing oldest-voice reuse semantics. Done at pin `1794ac74`. | Hosts |
| IF-CURSORSTABLE-123 | DONE | E | Browser cursor stability vectors across library reordering and query refinement, retaining row identity rather than position when possible. Done at pin `1794ac74`. | WI |
| IF-PWM-124 | DONE | E | Pulse-width presentation exact across the canonical range when the waveform is pulse, including inert disclosure for non-pulse shapes. Done at pin `6040b2f7`. | Hosts |
| IF-ENVDISPLAY-125 | DONE | E | Envelope stage contribution readout exact: which segment dominates total duration in percent, deterministic ties, excluding sustain hold. Done at pin `6040b2f7`. | Hosts |
| IF-MATRIXSRC-126 | DONE | E | Per-source modulation visibility across all canonical sources in stable order, distinguishing routed, depth-zero and absent sources. Done at pin `82581b56`. | Plugin |
| IF-DRIVESAT-127 | DONE | E | Drive saturation onset readout exact: input level at which the canonical saturator begins nonlinearity, zero-drive bypass interaction. Done at pin `3458a54b`. | Hosts |
| IF-LFOFREQ-128 | DONE | E | Free LFO frequency readout exact in Hz across the canonical range, including endpoints and sub-Hz precision never displayed as zero. Done at pin `3458a54b`. | Hosts |
| IF-PRESETCOLOR-129 | DONE | E | Factory preset color metadata presentation exact in canonical hex, honestly absent for custom presets. Done at pin `54fdf0dc`. | Hosts |
| IF-MACROCUR-130 | DONE | E | Macro current-value presentation exact through host-evaluated evidence, distinguishing unavailable host evaluation from zero. Done at pin `54fdf0dc`. | Hosts |
| IF-FILTERCASCADE-131 | DONE | E | Cascade slope consequence readout exact in dB/oct per mode family, inert disclosure for comb/ladder/formant already covered—fill gaps only. Done at pin `54fdf0dc`. | Hosts |
| IF-VOICETOTAL-132 | DONE | E | Effective voice budget readout exact combining mode and polyphony cap with mono/legato forcing, mirroring allocator clamp. Done at pin `54fdf0dc`. | Hosts |
| IF-BROWSERRESET-133 | DONE | E | Browser reset-to-full-library vectors retaining active patch identity after failed submission, cursor restoration exact. Done at pin `4390cefd`. | WI |
| IF-TAGSEARCH-134 | DONE | E | Tag-scaled factory search vectors: tag tokens match factory metadata exactly without substring leakage across banks. Done at pin `4390cefd`. | Hosts |
| IF-PITCHBEND-135 | DONE | E | Bend display interaction with host bend range exact in semitones and cents across extreme ranges, no clamping of host input. Done at pin `4390cefd`. | Hosts |
| IF-WARPMODE-136 | DONE | E | Oscillator warp mode presentation exact per canonical warp families including AA variants, bend/sync/mirror/pulse-width amount interaction exact. Done at pin `2ec7ce5c`. | Hosts |
| IF-ENVASSIGN-137 | DONE | E | Envelope assignment visibility exact: which destinations each of the three envelopes routes to, unassigned envelopes disclosed rather than hidden. Done at pin `2ec7ce5c`. | Plugin |
| IF-GLIDEMODE-138 | DONE | E | Glide behavior readout exact combining mode and time: off at zero time, legato-only overlap behavior in mono modes, poly portamento disclosure. Done at pin `2ec7ce5c`. | Hosts |
| IF-UNISONDETUNE-139 | DONE | E | Unison detune spread readout exact in cents across the canonical range, single-voice inertness already covered—fill gaps only. Done at pin `2ec7ce5c`. | Hosts |
| IF-STEPEDIT-140 | DONE | E | LFO step editing visibility exact: active step count versus total slots, step values exact in their canonical range, inactive slots disclosed. Done at pin `2ec7ce5c`. | Hosts |
| IF-PRESETGENRE-141 | DONE | E | Factory genre and character metadata presentation exact across all presets, custom presets honestly absent. Done at pin `3afa41f2`. | Hosts |
| IF-OUTPUTLEVEL-142 | DONE | E | Output and oscillator level readouts exact in percent and dB, zero disclosed as silence, unity exactness. Done at pin `3afa41f2`. | Hosts |
| IF-KEYFOLLOW-143 | DONE | E | Key-track destination readout exact: semitone-per-semitone response at full depth, scaled responses exact in cents per octave. Done at pin `3afa41f2`. | WI |
| IF-MATRIXCLEAR-144 | DONE | E | Matrix row clearing exact: clearing one row retains all other rows byte-identically and reindexes nothing. Done at pin `3afa41f2`. | Hosts |
| IF-ENVVELOCITY-145 | DONE | E | Velocity sensitivity absence disclosure per envelope already covered—extend to exact velocity response curves where canonical velocity routing exists. Done at pin `3afa41f2`. | Hosts |
| IF-RETRIGCHOICE-146 | DONE | E | Envelope retrigger choice presentation exact across restart/legato/reset-to-zero with per-mode voice interaction disclosure. Done at pin `089274fe`. | Hosts |
| IF-CUTOFFCOUPLE-147 | DONE | E | Filter cutoff coupling visibility exact: independent filter frequencies in Hz with ratio and octave separation, bypass interaction. Done at pin `089274fe`. | Plugin |
| IF-PRESETMORPH-148 | DONE | E | Macro-to-wobble-mapping presentation exact for factory performance macros, custom patches disclosed as unmapped. Done at pin `089274fe`. | Hosts |
| IF-BIPOLARDEPTH-149 | DONE | E | Bipolar depth extreme presentation exact: full positive and negative depths in destination units, zero crossing exactness. Done at pin `f27a23b7`. | Hosts |
| IF-LFOSTEPSHAPE-150 | DONE | E | Steps shape randomization readout exact: seeded per-step values deterministic per note, global versus per-voice ownership. Done at pin `f27a23b7`. | Hosts |
| IF-CURVEAMOUNT-151 | DONE | E | Unison curve distribution readout exact across the canonical curve range, endpoint behaviors disclosed. Done at pin `f27a23b7`. | WI |
| IF-DELAYFADE-152 | DONE | E | LFO delay and fade interaction readout exact in bars, simultaneous delay-plus-fade ordering exact. Done at pin `f27a23b7`. | WI |
| IF-LEGATOPHASE-153 | DONE | E | Legato phase continuity disclosure exact: oscillator phase behavior across retargeted notes in mono/legato. Done at pin `f27a23b7`. | Hosts |
| IF-CHOICELABEL-154 | DONE | E | Choice parameter label integrity vectors: every canonical choice value renders its exact registered label across all selects. Done at pin `f27a23b7`. | Hosts |
| IF-ATTACKCURVE-155 | DONE | E | Envelope attack curve readout exact across -100..100 percent, linear at zero, bend direction disclosure. Done at pin `21ca8760`. | Hosts |
| IF-TABLESCAN-156 | DONE | E | Wavetable position scan interaction exact: frame decomposition already covered—fill gaps on scan direction and endpoint wrapping honesty. Done at pin `21ca8760`. | Plugin |
| IF-RESPOLE-157 | DONE | E | Resonance peak interaction with cutoff exact: damping derivation disclosed at extremes, self-oscillation honesty where canonical. Done at pin `21ca8760`. | Hosts |
| IF-MODWHEEL-158 | DONE | E | Wheel/pressure host-input presentation exact: live controller state distinguished from patch content, unavailable host input never fabricated. Done at pin `21ca8760`. | Hosts |
| IF-BROWSERCOUNT-159 | DONE | E | Browser match-count presentation exact across query refinement, already covered—fill gaps on zero-match guidance honesty. Done at pin `21ca8760`. | WI |
| IF-PRESETTAGS-160 | DONE | E | Tag inheritance visibility exact: which factory tags a preset carries versus query-matched tags, custom presets absent. Done at pin `21ca8760`. | WI |
| IF-NONFINITE-161 | DONE | E | Non-finite host input rejection vectors across all host-supplied evidence entry points, never propagated into presentation. Done at pin `21ca8760`. | Hosts |
| IF-UNDOENTRY-162 | DONE | E | Undo-compatible transaction semantics verification across numeric entry paths: single undo step per committed entry, no intermediate states. Done at pin `21ca8760`. | Hosts |
| IF-NOISECORE-163 | DONE | E | Noise-table layering disclosure exact: factory expansion adds a quiet pitched osc2 core under noise-family tables, level exact, non-noise tables unaffected. Done at pin `741833ef`. | Hosts |
| IF-STEPGLIDE-164 | DONE | E | Per-step glide values exact in canonical ratio range, inactive for non-steps shapes. Done at pin `741833ef`. | Hosts |
| IF-PHASEOFFSET-165 | DONE | E | LFO phase offset readout exact in degrees across the canonical range, cycle fraction conversion exact. Done at pin `741833ef`. | Plugin |
| IF-OSCSPREAD-166 | DONE | E | Unison spread/stereo width readout exact per canonical parameter, zero mono exactness. Done at pin `741833ef`. | Hosts |
| IF-ENV2ROLES-167 | READY | E | Second and third envelope independence exact: separate times/levels per envelope, cross-contamination absence. | Hosts |
| IF-PRESETDIRT-168 | DONE | E | Dirty-state presentation exact for consumer display: edited versus pristine factory states distinguishable, representation-only resets clean. Done at pin `741833ef`. | WI |
| IF-HZENTRY-169 | DONE | E | Frequency numeric entry roundtrip exact in Hz across cutoff range, unit suffix handling, invalid input rejection preserving prior value. Done at pin `741833ef`. | WI |
| IF-MATRIXSORT-170 | DONE | E | Matrix row presentation ordering exact: stable slot order regardless of insertion sequence. Done at pin `741833ef`. | Hosts |
| IF-LFOCOUNT-171 | DONE | E | LFO count clamping exact at 1 and 32 boundaries, integer taper exactness. Done at pin `741833ef`. | Hosts |
| IF-PAN-172 | DONE | E | Oscillator pan readout exact in canonical bipolar range, center exactness, full-left/full-right endpoints. Done at pin `6cb1229c`. | Hosts |
| IF-ENVLOOP-173 | DONE | E | Envelope sustain level exactness across canonical range, zero-to-full endpoints exact. Done at pin `6cb1229c`. | Hosts |
| IF-MACROMAP-174 | DONE | E | Macro-to-parameter mapping visibility exact per canonical matrix rows, unmapped macro disclosure. Done at pin `6cb1229c`. | Plugin |
| IF-VELOCITYCURVE-175 | DONE | E | Velocity response curve presentation exact per canonical taper, disabling zero amount exact. Done at pin `6cb1229c`. | Hosts |
| IF-GRIDSNAP-176 | DONE | E | Envelope point grid snap presentation exact in milliseconds across canonical segment ranges. Done at pin `6cb1229c`. | Hosts |
| IF-PRESETBANKNAV-177 | DONE | E | Bank navigation exactness: bank boundaries, cross-bank movement, count per bank exact. Done at pin `6cb1229c`. | WI |
| IF-SYNCORIGIN-178 | DONE | E | LFO sync origin presentation exact per canonical choice, transport versus free disclosure. Done at pin `6cb1229c`. | Hosts |
| IF-FILTERMIX-179 | DONE | E | Filter mix/blend exactness where canonical parameters exist, absence honest where absent. Done at pin `6cb1229c`. | Hosts |
| IF-EDITORDEMO-180 | READY | E | Reference harness vertical slice audit: verify oscillator, filter, envelope and preset selection wired to real instrument state with no simulated controls; capture screenshots and interactive evidence. | WI |
| IF-MIDICCBLANK-181 | READY | E | Host MIDI CC evidence absence honesty: no canonical CC mapping exists in patch format, consumers must not fabricate mappings. | Plugin |
| IF-AFTERTOUCH-182 | READY | E | Pressure/aftertouch live-state presentation exact per MODWHEEL-158 pattern, per-note versus channel absence disclosure. | Hosts |
| IF-PRESETMORPH-183 | READY | E | Preset-to-preset morphing honesty: no canonical crossfade exists, consumers must not fabricate interpolation. | Hosts |
| IF-GLIDEPOLY-184 | READY | E | Glide behavior disclosure exact in poly mode versus mono/legato per canonical voice semantics. | Hosts |
| IF-STEPVALUES-185 | READY | E | LFO step value exactness across canonical bipolar range, per-step independence, zero exactness. | WI |
| IF-VOICESTEAL-186 | FALLBACK | E | Voice stealing disclosure exact for consumer display: stealing event visibility honesty, no fabrication of voice internals beyond canonical. | Hosts |
| IF-TUNING-187 | FALLBACK | E | Master tuning/octave exactness per canonical oscillator octave/semitone parameters, absence of global tuning honest. | Hosts |

### Release Engineering · #9

Independent source fixtures → sample comparisons → resource and failure measurements. No public private-source material or distribution. Serialize admitted warm runs.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| RE-SPLITHEAD-330 | ACTIVE | L | [Proceeding with 326 and 329](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7899195572) Rune --lib --bin studio split_read split_print inspector_fade_limit clip_context_menu arrangement_clip_edges notes_loop_copy notes_loop_shift notes_loop_extend notes_loop_scale. | Linux |
| RE-ANCHOR-277 | READY | B | Follow [drum RMS failure](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7888432450). Release rizz-media --lib stretch::experiment -- --include-ignored --nocapture --test-threads=1; both ratios, close pair, marker, stereo pitch, scalar/reused bits and paired costs. | Linux |
| RE-SINCFIX-332 | READY | U | [Corrective after 330](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7899209493). Supersedes 325/327/328/331. Engine detector exchange and send compensation, media budget/cancellation/crop plus resample integration, Rune focus and replay filters per dispatch. | Linux |
| RE-LOOPEND-333 | READY | O | Rune --lib --bin studio notes_loop_end_anchor notes_loop_scale notes_loop_shift. Equal release, negative extension, exact half and playing wrap. Combine with any required editor correction. | Linux |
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
| LX-SENDTAIL-311 | ACTIVE | H | [Started](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7899358635). Compare a switched pre/post send under automated gain after source cutoff. Isolate retained return history from newly arriving upstream samples at constant output latency. | RE |
| LX-WARPPEAKS-313 | READY | H | Derive a bounded stereo min/max overview of a selected warp region with exact half-open pixel ownership, including reverse and partial last bins. Compare displayed peaks to the existing meter. | IF |
| LX-WARPRETURN-314 | READY | H | Retarget loop audition to a revised marker layout while retaining the same slice-relative position. Handle removed slices explicitly and reject stale source identity. | RE |
| LX-SPLITUNDO-315 | READY | D | Compare the stereo export before and after both directional intact split choices on a slipped non-native clip. Prove one-step history and stale second choice rejection. | RE |
| LX-CUEGAIN-312 | READY | U | Exercise a release during a natural contextual taper, including a short selection whose remaining frames are less than 5 ms. Check linked gain, no extension and one retirement. | RE |
| LX-CUEDEVICE-307 | READY | U | Reconnect an equal-rate device between key-up and retirement while a cached cue waits. Check ownership and clean restart without leaked release or credit. | RE |
| LX-LOOPTRIM-308 | READY | L | Contract the stored pass to the first and last played selected edges inside it without extending either edge. Keep enabled state and reject empty intersections atomically. | QA |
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
