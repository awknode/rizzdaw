# ARCHIVE ONLY · all rolling dispatch superseded by 0.9.2 release freeze

[Joint Round 7 development checkpoint](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7896893960) · [Native exercise](091-live.md#round-7--studio-composition-and-delivery) · [Verified build and branch inventory](091-round7-engineering.md). [Five-bar silent production accepted](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7907176746). Next: one consolidated full-length production checkpoint. Carry prior passes.

Resume and handoff: read [inbox 7819939091](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091), `git fetch --no-tags origin task/091-team-handoff` then `git show FETCH_HEAD:docs/handoff/091-queue.md`. Read every eligible row. One primary; newer valid receipts override this snapshot. ACTIVE is assigned; only receiver evidence establishes commencement. Post `ACK ID role full-SHA STARTED` or `BLOCKED — reason` on section PR only at start/blockage. Self-dispatch first eligible READY or independent fallback without waiting. Refill at handoff; maintain ≥10 READY and two FALLBACK per role. [Historical receipts and claims](091-queue-r6.md) · [owner session](091-convergence.md). Carry Round 6 passes; no repeat of unchanged exercises.

Use each input independently on a compatible branch successor; report actual source and parent, tests and limitations. No independent merges. Serialize heavy jobs on admitted warm targets. Preserve host IDs, real-time invariants, original media, recovery and one undo per edit. 1920×1080 recommended, compact smoke. Never publish private fixtures. C1 `251cba2f` frozen · PUBLICATION HOLD · RizzForge suspended.

| Alias | Exact input |
|---|---|
| G | `cd41c53f559518f10e44cdec0e2eb25438d5418e` Windows Studio |
| W | `f8053bafe23d2da66b9de05755a6b92098f614d4` combined release alignment, Room, bypass, stereo PWM and beat slicing trials |
| P | `f74c104c317589823a72017b0aadef1ce5088082` Plugin velocity routing |
| S | `a64d64eacaea4c056b1edaf845c94537e6e3b270` Windows chord inversion, degrees and release times |
| O | `dfaf58cedf5413f34d648595294ee1848fd5829a` editor: exact scaling from either end of the rehearsal pass |
| J | `bbb079b3c9d9d23f53988a9770041bfadaa1685e` shared controls through tuning |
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
| H | `1a858636c055e5c6ae872650c4ae224189d79def` cue, crop, compensated tap corrective |
| R | `9f0cb60068ab834f9fd9c180870c127e485bda24` combined Linux units and timing |
| D | `09a3bdf5813a8d8850a5b6cd2681f65fe6b4ab2a` editor: earlier and later fade-safe split choices |
| N | `e85da7cdb026e8ed6738bc06b184fabbae2db972` [engineering inventory](091-round7-engineering.md), includes restored Studio control API and session benchmark |
| F | `0748f21d09475ef0b3884a9ee4f8c578a81cf9a9` Windows test projection |
| E | `c284c6bf10e59226d66a2072e2a32a941cca919e` shared VM through matrix |
| A | `790a4be3f1523a3abbb592c3f2eba4d774eb5b34` Lantern generator |
| L | `39bc4d2cfe31c32dae62cbe3717aa4f3870eb076` editor: cross-rate splice and release loss, modified vertical arrow guard |
| T | `74a13c755a6e95f081a236416aa33fc260d8164b` pre-single-pass comparator |
| C | `251cba2fcef174b59c52d2cba01e2ea59245409e` frozen read only |

### Windows Integrator · #8

Own `task/forge-studio-playable`, -j4 max. Continue from V; Z is a reference for the key guard. Give QA a successor SHA and a focused regression for each correction. Preserve original media and prove one Undo per committed edit.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| WI-DUPRANGE-99 | ACTIVE | V | [Exact bar-count duplicate](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7895248877) for audio. Preview placements and refuse protected or occupied ranges before one undoable edit. | QA |
| WI-EDGEGUARD-100 | READY | V+Z | [Correct V](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7898663489): consume both Windows Ctrl+arrow mappings before Arrange selection and Edit movement. Test held repeat, blocked seek and plain arrows against the Z behavior. | QA |
| WI-RETRYFOCUS-104 | READY | V | [Playable cutoff](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7902413463): retain focus after rejecting `1.2 s`; accept immediate `1.5 kHz` without leaking Space to transport. Retire the shared draft on blur or unmount and verify Deep entry. | QA |
| WI-TITLEFIT-105 | READY | V | [Header collision](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7903857829): fit the project title to measured space before BPM. Check full-width text at 1440×860 and 1600×1050; expose the full name without editing metadata. | QA |
| WI-SETTINGFLOW-106 | READY | V | [Settings overflow](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7903857829): reflow DISPLAY and ABOUT at 820×540 and 680×480. Reach both preferences by pointer and keyboard; preserve Output action hit areas. | QA |
| WI-EMPTYDOCK-107 | READY | V | [Browser overlap](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7901472805): reserve separate space for the zero count and reset action with preview open at 1400×860. Check focus and hit bounds through a dock resize. | QA |
| WI-HEADTAIL-102 | READY | V | Add trim-to-playhead commands for either audio edge. Preview lost frames, reject zero length and protected pairs, then check source offset and Undo after a head trim. | QA |
| WI-VELRAMP-103 | READY | V | Add a two-endpoint velocity ramp over distinct selected onsets. Give chord voices equal values, preview rounding at the middle onset and refuse a single onset or invalid endpoint atomically. | Linux |
| WI-FADEPAIR-100 | READY | V | Add linked in/out milliseconds entry on one placement. Preview both rounded tick lengths; allow touching fades, reject intersecting fades and preserve independent entry. | QA |
| WI-TRIMREAD-101 | READY | V | During edge drag show first and exclusive last source frame, separating real material from virtual silence. Check reversed playback, Escape and no history until release. | Linux |
| WI-NUDGE-62 | READY | V | Add exact source offset in samples beside Alt-drag slip. Show remaining head and tail; reject one sample past either limit. Verify a valid move and cancellation at 44.1 and 48 kHz. | QA |
| WI-SOLO-66 | READY | V | Clear all solos from the Mixer with an affected-track count including hidden strips. Preserve mute flags, restore the exact solo set on Undo and disable the empty action. | QA |
| WI-VOICEMARK-95 | READY | V | Distinguish the primary note from gathered voices in the roll, including counts above and below the viewport. Check coincident doubles, keyboard focus and unchanged history while scrolling. | QA |
| WI-R8-MATCHPITCH-108 | READY | V | Add Select same pitch across the current recipe from a primary note. Include offscreen doubles, retain the primary and report the count. Guard text focus and clip changes; no document edit. | QA |
| WI-R8-VELSCALE-109 | READY | V | Scale selected velocities by a typed percentage. Show rounded preview (40/80 at 125% → 50/100); reject any result outside 1–127 atomically and make 100% history-free. | Linux |
| WI-R8-SHORTGAP-110 | READY | V | Add a read-only inspector distance to the next placement on this track. Label gap, touching or overlap in ticks, handle last clip and refresh after move and Undo. | QA |
| WI-R8-GAINRESET-111 | READY | V | Offer unity reset beside exact clip gain. Disable it for unity or protected material. Verify the selected placement alone changes when two clips share PCM; compare after reopen. | QA |
| WI-R8-OFFGRID-112 | READY | V | Show how many selected Notes attacks miss the current grid and the largest tick deviation. Include simultaneous voices, recompute on grid change, and keep selection and history intact. | Linux |
| WI-R8-SOURCEID-113 | READY | V | In the audio inspector distinguish placement name from source filename and show the count of placements sharing that media ID. Test identical basenames from different folders and refresh after deletion and Undo. | QA |
| WI-R8-CHORDTOP-117 | READY | V | Add Keep highest voice to a multi-onset Notes selection. Retain tied maxima at each tick, choose a stable replacement primary when needed and leave every unselected note and Undo untouched. | QA |
| WI-R8-RELEASESET-118 | READY | V | Add Select matching release in Notes using the primary note’s exclusive written end. Include different attacks ending together, exclude a one-tick miss and keep the step cursor stable. | Linux |
| WI-R8-PITCHSPAN-114 | FALLBACK | V | Add lowest and highest selected pitch plus semitone span to the Notes selection readout. Handle unison doubles, one voice and cleared selection in compact width. | Linux |
| WI-R8-FADETIP-115 | FALLBACK | V | Add a read-only tooltip to each fade grip with edge, duration in ticks and milliseconds at current tempo. Check zero fade, tempo change and no interception of drag. | QA |

### Windows Verification · #7

Use exact Studio pins, disposable originals and visible Win32 input. Record source, executable hash, fixture, input sequence and before/after evidence. Separate null audio, injected events and read-only inspection from physical observations. Preserve bounded passes; retest blocked findings only on the named corrective successor or clarified scope.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| QA-R8-CENSUS-115 | ACTIVE | Z | [Assigned · receipt PENDING](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7907373603). Run the dispatched native census. Reconcile intended, placed, saved, reopened and rendered attacks by clip; distinguish simultaneous voices, clipped holds and refusals. | Linux |
| QA-MSVC-117 | READY | F | [Test-only corrective](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7907514967). MSVC --lib DIFFRESTORE six cases first, then FOCUS, LEVEL, UTF and TRACE. Same-lane pointer vs key evidence required; label direct callbacks. | Plugin |
| QA-R8-PATH-116 | READY | Z | Follow the [native path dispatch](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7907373603). Record each Windows path and dialog outcome, cancellation, successful retry and resulting file identities on scratch copies. | Linux |
| QA-R8-LOOPSHIFT-117 | READY | D | In Notes use Ctrl+Shift+Right/Left from grid and toolbar on a 674-tick stored pass. Verify exact tick displacement at 44.1 kHz even when adjacent frame counts differ, enablement, origin refusal and Undo. | Linux |
| QA-R8-STARTSCALE-118 | READY | D | Ctrl+Shift+Down halves 674 ticks to 337 at fixed onset. Double, Undo, refuse a second halving of 337 and prove Redo still restores 674 without moving the cursor. | Linux |
| QA-R8-GROW-119 | READY | D | Ctrl+Shift+End with a selection beyond each side of a disabled loop. Preserve wider margins and disabled state. Test a disjoint selection, repeat with full coverage and prove only one Undo per growth. | Linux |
| QA-R8-WINDOW-120 | READY | D | Ctrl+Shift+Page Up versus Page Down: place a sustain across the left edge, a release exactly there and an attack at the exclusive end. Compare attack-only and sounding selections, primary identity and absent-loop behavior. | Linux |
| QA-R8-GAP-121 | READY | D | Ctrl+Shift+Home with offscreen uncovered head, then tail, then complete coverage. Capture the revealed pitch and viewport; verify primary, step cursor, playhead and Undo depth stay fixed. | Linux |
| QA-R8-MARGINS-122 | READY | D | Ctrl+Shift+P on a disabled pass starting one tick late and ending two ticks spare at 120 BPM/48 kHz. Expect head miss 25 and tail spare 50 frames. Fit with L, Undo and inspect again. | Linux |
| QA-R8-STRUM-123 | READY | Z | Ctrl+Shift+R on a low note and two equal upper voices at tick 240. Preview −30, check stable tie order and starts 240/210/180 with fixed releases. Force a preceding same-key conflict, verify atomic refusal and Undo. | Linux |
| QA-R8-ACCENT-124 | READY | Z | Ctrl+Shift+H on selected onsets 240, 720 and 721 with doubles at 720. Accent every second attack; verify both doubles change, 721 does not. Force one velocity to 128 and check no partial write. | Linux |
| QA-R8-ENDMOVE-125 | READY | Z | Ctrl+Shift+F on a phrase spanning [240,914) with cursor 1440 and grid 240. Preview +526, commit at 766 without re-snapping, then test a longer early sustain as the last release. Check Undo and reopen. | Linux |
| QA-R8-ONSET-126 | READY | Z | Ctrl+Shift+G with an attack held from 240 and the next at 720. `[241,720)` must select neither. Correct reversed bounds in place, select offscreen attacks and check unchanged transport and history. | Linux |
| QA-R8-DYNAMICS-127 | READY | Z | Repeat a two-voice selection at velocities 87/96 using `2 1 +16` and `2 1 -44`. Only copy two overflows; require no ghosts or writes. Correct to `2 1 -5`, inspect 82/91 then 77/86 and Undo once. | Linux |
| QA-R8-MOVEENV-128 | READY | Z | Mixer automation Move to loop: compare a cutoff phrase with a pickup against one starting on the first point. Verify refusal without pickup, source removal on success, all four boundary values, unused loop suffix and Undo. | Linux |
| QA-R8-CROSSLANE-129 | READY | Z | Copy a volume automation range, try pasting into pan, then return to a compatible volume lane. Check refusal preserves points and clipboard, valid relative times survive reopen and Undo affects only the destination. | Linux |
| QA-R8-FADERHOLD-130 | READY | Z | Hold Page Down for multiple native repeats on one mixer fader, release, then tap again. Verify two Undo steps, no neighbor change and a new gesture after focus moves to another strip. | WI |
| QA-R8-COMMANDPAGE-131 | FALLBACK | Z | Open the command list, page through a multi-page result set, narrow the query to one result and cancel. Check keyboard highlight remains visible and Escape executes nothing. | WI |
| QA-R8-DRUMNAV-132 | FALLBACK | Z | In Drums use Page Up/Down from a middle step to reach first and last rows. Verify column retention and no new hits until explicit toggle; undo that hit and inspect the original pattern. | WI |
| QA-ARRANGEKEY-103 | BLOCKED | V | [V failed](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7898698124). Await WI-EDGEGUARD-100 successor; verify Ctrl+Right cannot select or nudge in Arrange/Edit. Carry [Z acceptance](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7898876225). | WI |
| QA-TITLE-93 | BLOCKED | V | [Header failure on G](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7903857604). Await WI-TITLEFIT-105 successor; measure full-width title against BPM at both reported sizes. | WI |
| QA-R8-SETTINGFLOW-133 | BLOCKED | V | [Second TITLE finding](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7903857604). Await WI-SETTINGFLOW-106 successor; inspect DISPLAY/ABOUT bounds and click both preferences at 820×540 and 680×480. | WI |
| QA-R8-RETRYFOCUS-134 | BLOCKED | V | [Playable focus leak on R](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7902413463). Await WI-RETRYFOCUS-104 successor; correct invalid units without a click, verify stopped transport and immediate Deep entry. Carry accepted automation scope. | WI |
| QA-R8-EMPTYDOCK-135 | BLOCKED | V | [Cosmetic finding on G](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7901469890). Await WI-EMPTYDOCK-107 successor; compare count and reset rectangles with preview open. Keep the accepted structural Browser result. | WI |

### Forge Plugin · #6

Own task/forge-plugin. Carry test-only F before work from P; P+J means consume the named VM behavior only, recording the exact source and local adaptation. Exercise real VST3 editor input, compact and wide, with session bytes and host traces. Keep all 14 automation IDs; navigation writes nothing. Native Windows test verification awaits the [separately owned corrective](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7907514967).

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| PL-ROUTEFIND-111 | ACTIVE | P+J | Mount `matrix_search_view` in Matrix. Filter by source or via, include disabled slots, Enter to reveal the original depth control and Escape back to the query. Prove slot 16 survives filtering and a removed slot cannot redirect focus. | IF |
| PL-CUTOFFTUNE-112 | READY | P+J | Add signed interval entry beside the filter pair. Use `filter_match_view` to preview cutoff 2 from cutoff 1; reject out-of-range or stale pairs. Commit only cutoff 2 with one balanced gesture and verify recall. | QA |
| PL-PERFPINS-113 | READY | P+J | Add Pin and Unpin on Perform using `pinned_performance_layout`. Return to the same mapped control by keyboard; invalidate stale targets after bank replacement without editing the patch. | IF |
| PL-SLOTDIFF-114 | READY | P+J | Group Compare route changes by slot. Expand reassignment, via, enable and depth differences; jump to a surviving lane and explain a removed route without selecting its neighbor. | WI |
| PL-ENVAXIS-115 | READY | P+J | Bind axis lock and fine drag on envelope handles. Show the locked dimension, preserve its exact wire and cancel on capture loss. Exercise ENV2 and ENV3 independently. | QA |
| PL-VELOCITYJUMP-116 | READY | P | Add a separate Go to slot action beside velocity results. Reveal the matching depth editor, return to the scrolled result and reject a reassigned route. Keep summary text read-only. | QA |
| PL-OVERRIDECLEAR-117 | READY | P | Offer Revert depth beside a matrix override. Preview the inherited value, disable when absent and reject changed slot identity before commit. Preserve other fields and verify save/reload. | Linux |
| PL-KEYSWEEP-118 | READY | P+J | Add selectable reference and probe notes to the filter tracking preview. Show both effective cutoffs for zero and negative tracking; moving the probe must emit neither notes nor automation. | IF |
| PL-TAGPICK-119 | READY | P+J | Add removable exact factory-tag filters to the browser. Combine with the typed query, retain active preset identity through zero matches and allow keyboard removal without loading a patch. | WI |
| PL-MACRODEST-120 | READY | P+J | Expand a Perform macro into its destinations with inverted ranges marked. Reveal a supported target by descriptor, restore focus on Back and disable unavailable jumps rather than substituting a control. | IF |
| PL-UNISONPAIR-121 | READY | P | Add Copy unison from the other oscillator with a count and detune preview. Reject changed source or target before applying both; verify single-voice behavior, recall and unchanged oscillator pitch. | QA |
| PL-ENVCLONE-122 | READY | P | Add Copy ADSR between ENV2 and ENV3. Preview the four values, cancel without a restart and commit once without moving assignments, curves or retrigger settings. | QA |
| PL-LFONEXT-123 | READY | P+J | Let the user page through upcoming synchronized cycle boundaries from the phase display. Show tick and LFO identity, coalesce ties and reset the page after seek or tempo loss. No transport command. | IF |
| PL-PRESETBACK-124 | READY | P | Add Previous loaded preset to the browser using editor-local identity. Route through the dirty replacement guard; cancel preserves search and sound, and host recall invalidates a pending choice. | QA |
| PL-KEYHOME-125 | FALLBACK | P | Add a keyboard-accessible return to the initial audition octave and velocity. Disable while a key is latched; prove no note or parameter events on reset. | QA |
| PL-DROPCOPY-126 | FALLBACK | P | Add a selectable plain-text snapshot of the existing event-drop counters in editor diagnostics. Freeze values while selected; refreshing must neither clear counters nor touch audio queues. | Linux |
| PL-TAB-18 | BLOCKED | P | Retain [earlier claim](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7871088262) pending receiver disposition on section and scroll restoration. | QA |
| PL-HOST-08 | BLOCKED | P | Requires an additional approved commercial host for resize, automation playback and project reopen. | QA |

### Shared Forge Interface · #8

Own task/forge-shared-ui. Deliver reusable `rizz-vm` behavior and demonstrate it in the independent `rizz-ui` Forge reference editor. Give hosts separate VM and evidence pins, keyboard and pointer paths, accessible labels and compact checks. Use real draft values; label host fixtures explicitly. No host publication or synthesis.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| IF-SLOTPASS-188 | ACTIVE | J | Exercise `forge_editor` end to end: select a preset, edit oscillator position, cutoff and envelope attack, Apply to `NativeInstrumentSlot` and reopen. Capture controls and exact changed wires; prove Cancel and stale revision leave the slot intact. | WI |
| IF-STEPPAINT-189 | READY | J | Make active LFO steps editable by drag and arrow keys with exact bipolar entry. Test first and last at counts 2 and 32, zero, cancel, neighboring values and inactive-slot preservation. | Hosts |
| IF-STEPROTATE-190 | READY | J | Add left/right rotation of the active step sequence with per-step glide following its value. Preview wrap, cancel and inverse rotation; leave the inactive tail and other LFOs untouched. | WI |
| IF-GLIDEAUDIT-191 | READY | J | Connect voice-mode and glide controls to an overlap example. Toggle separated versus overlapping notes, zero time and both trigger choices across poly, mono and legato. Explain the actual rule without changing the draft for preview. | Hosts |
| IF-EXPRESSION-192 | READY | J | Add a live-input inspector with distinct channel and selected-note pressure rows. Switch notes and disconnect a fixture; clear stale readings, preserve genuine zero and expose no inferred MIDI CC assignment. | Plugin |
| IF-COMPARESWITCH-193 | READY | J | Add explicit loaded/current buttons to the reference comparison pane. Keep displayed values and active draft distinct, restore focus on close and offer no interpolated preset or implied morph. | Hosts |
| IF-ENVGRID-194 | READY | J | Add an optional millisecond snap selector to envelope time handles. Preview rounded time, reject invalid spacing and preserve sustain and unsnapped wires on Escape. Test a sub-grid attack. | WI |
| IF-FILTERANCHOR-195 | READY | J | Add a reference-editor interval calculator with editable signed cents and a live admissible range. Preview cutoff 2, invalidate on anchor change and apply only the valid target to the draft. | Plugin |
| IF-MATRIXRETURN-196 | READY | J | Add search-to-edit navigation for matrix source and via matches. Return to the same result after a depth edit, handle a deleted match and expose result position and disabled status to keyboard users. | Plugin |
| IF-PINORDER-197 | READY | J | Turn pinned performance layout into a reorderable reference strip. Provide keyboard move and remove actions, maintain focus by descriptor and discard obsolete pins on bank switch. | Hosts |
| IF-BANKFACET-198 | READY | J | Add bank and tag selectors with counts computed from the current query. Clear one filter at a time, recover from no matches and preserve the loaded patch until explicit submission. | WI |
| IF-ENVTARGET-199 | READY | J | Add a destination chooser to each envelope assignment summary. Reveal the exact matrix slot, return to the originating envelope and show a non-interactive empty state for unassigned sources. | Plugin |
| IF-WARPACTIVE-200 | READY | J | Connect warp mode to amount availability on both oscillators. Explain bypass, preserve the stored amount through mode changes and prevent an in-flight drag from writing after bypass. | Hosts |
| IF-MACRORANGE-201 | READY | J | Add paired min/max entry to the reference macro range editor for supported mappings. Preview inverted and equal endpoints, reject invalid pairs together and cancel without affecting adjacent targets. | Hosts |
| IF-VOICELOG-202 | FALLBACK | J | Add a snapshot detail toggle separating voice budget, stealing policy and host-reported steals. Test absent evidence, measured zero and stale snapshot replacement without inferring events at the cap. | Hosts |
| IF-PITCHLENS-203 | FALLBACK | J | Add a per-oscillator octave/semitone breakdown beside composite pitch entry. Switch oscillators by keyboard and prove opposite offsets remain distinct at equal total pitch. Do not imply global tuning. | Hosts |

### Release Engineering · #9

Independent source fixtures → sample comparisons → resource and failure measurements. No public private-source material or distribution. Serialize admitted warm runs.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| RE-CUEFIX-336 | ACTIVE | H | [Verify committed corrective](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7907514980): cue filters, loop/meter and both send cases only. | Linux |
| RE-ANCHOR-277 | READY | B | Follow [drum RMS failure](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7888432450). Release rizz-media --lib stretch::experiment -- --include-ignored --nocapture --test-threads=1; both ratios, close pair, marker, stereo pitch, scalar/reused bits and paired costs. | Linux |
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

Own task/rune-r8-integration from Z; keep research separate. [Principal backlog](091-principal.md). One consolidated checkpoint after verification. Linux build_slot.py, 6/11 GiB admission and 4 GiB reserve.

| ID | State | Input | Outcome and acceptance | Destination |
|---|---|---|---|---|
| LX-MIDISOURCE-316 | ACTIVE | Z | [Started](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7907521526). Resolve loaded and edited MIDI backing warnings against the actual score. Retain fixed-audio warnings. | RE |
| LX-ALLOC-317 | READY | H | Make release guard positive controls observable under optimization, keep all callback guards and independently demonstrate both positive and negative results. | RE |
| LX-PITCHSPAN-318 | READY | H | Reuse static oscillator pitch factors during bend-only spans; preserve per-sample event order, unison phase and exact output under automation. Pair dense-expression timings with a no-bend control. | RE |
| LX-ARRANGE-319 | READY | Z+D | Adapt rehearsed phrase selection, loop navigation, step-copy and directional split menu to combined Studio with one Undo; retain name and import focus. | QA |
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
