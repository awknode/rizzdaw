# T-250 · independent Astra review · Linux · 208404c..338c208

**Verdict: changes requested.** The standalone V1–V5 path has a bounded
renderer, but a seek can change the pitch of a real boundary note. References
below are to `crates/rizz-engine/src/forge_node.rs` at 338c208.

## Reproducible findings (static traces, not rendered audio)

1. **High — chase suppresses a new glide.** At 48 kHz, Mono or Legato,
   constant-time glide 1 s, hold key 60 on lane 0 across T, start 72 on lane
   1 exactly at T. Jump directly to T. Chase sets `snap_pitch` on the held
   slot (657–669); the normal edge generates `Retarget` (409–411, 535–541),
   leaving the flag set. Lines 547–550 force zero glide, so `Voices::advance`
   visits 72 immediately instead of 60.00025 on sample one and 66 halfway.
   With multiple held notes, just clearing the flag can still start from the
   wrong pitch: the manager hasn't advanced any reconstructed retargets yet.
   Resolve held pitch **before** T edges without rendering history, then
   process those edges normally. Assert `VoiceFrame.cycles` via a recording
   hook on direct seek and wrap; cover both modes and release back to 60.
2. **Medium — synthetic steals double the seek fade.** Polyphony 1, two
   notes already held on different lanes, seek from silence. Reconstruction
   invokes `Start` twice, so the second replaces a zero slot residual
   (393–395, 639–656). Both 584 and 593 then fade the survivor. At 48 kHz
   its dry weight is `(k/48)^2`, only 0.25 instead of 0.5 at sample 24.
   Clear synthetic residuals after reconstruction, before actual T gates.
   Compare against just the surviving held note with inserts bypassed.
3. **Medium — transfer can switch sound discontinuously.** Lines 607–631
   swap the complete boxed state for matching score/map and selected topology,
   which preserves cursor, tails, filters and ramps on identical swaps. But
   replacing a table with a polarity-inverted bank also returns true; 367
   reads the new table immediately at old phase, without a transition. Use
   stable table-content/topology identity, not allocation addresses, and
   chase or crossfade incompatible replacements. Exercise an equal rebuilt
   bank, a changed bank and a negative transfer mid-note. Non-matrix controls
   such as drive also step immediately if changed via replacement patch.

## Stability, timing and RT inspection

- 218–300 enforce lane, score and interval bounds. Off sorts before on;
  the cursor consumes all edges before modulation, including block starts.
  Chase excludes both endpoints and leaves T for normal delivery. A lane
  search over 4096 notes plus a separate edge cursor search is bounded.
  Absolute fractional ticks plus frame metadata support the rounded 140 BPM
  triplet edge at 6857. The unit test compares clock values, not audio or
  smoothed cutoff across the wrap.
- No direct callback heap operation, lock, logging or I/O found in the default
  path. `Voices::prepare` uses inline arrays, ZDF reset invalidates history,
  held sorting is in-place, and transfer swaps boxes. Hooks remain a separate
  RT obligation. A one-frame loop can reconstruct 32 voices every sample;
  bounded work is not evidence of meeting a callback deadline.
- ZDF bounds each channel to ±16; serial and averaged parallel outputs retain
  that bound. With unit velocity and ENV1, the nominal pre-insert bound is
  `32 × 16 × 0.16 = 81.92` plus rounding, including convex steal fades.
  This is not clipping protection. `clean` zeros subnormals and counts
  nonfinite channels, not large finite insert output. The guarded test injects
  invalid inserts but uses ordinary filter settings. Still exercise sustained
  coherent voices, maximum drive/resonance, comb resets, repeated steals,
  44.1/192 kHz and recovery after invalid oscillator output under the guard.

## Modulation and lead handoff

- Seven local destinations only (48–64, 430–449, 497–532): cutoff, position,
  level pairs and glide. Global LFOs run once; note clocks use original tick.
  Matrix receives plain bases and offsets before internal routes and owns
  the ramp. Verify first target 1124.68265 Hz for 200 Hz, +1 external and
  −0.75 constant route; verify a subsequent 240-sample ramp at 48 kHz.
  Remap registry IDs explicitly. Macros/depths are static, controllers zero,
  and the hook cannot automate other destinations. Reject unsupported routes
  rather than silently substituting. Validate full physical ranges off-thread:
  `prepare` checks only a subset; e.g. NaN macro passes. Supply bounded plain
  bases (zero offset bypasses matrix clamping), never pre-clamp offset sums.
- Lead: compile globally ordered trimmed notes with original signed tick,
  select one source or whole-track fallback, and feed equal-length absolute
  positions and planar scratch. Prelink by DeviceId, coordinate hook state
  and retirement, retain host transport fades. V6 needs a post-filter voice
  seam for unfiltered noise; `oscillators` currently always feeds both filters.
  Account for added FX/oversampling latency beyond the node's zero. Provide
  tail activity for print rejection; output silence alone cannot prove idle.
  Preflight the inclusive 600 s prefix and replay the complete graph from
  origin for exact ranges. Host parity, freeze and preview remain lead-owned.

## Evidence limits

`git diff --check 208404c..338c208` exited 0. Inline `python3` arithmetic
returned 60.00025/60.012/66 for glide samples 1/48/24000, fade weights
0.00043402778/0.25/1 at 1/24/48, `32*0.16 = 5.12`, `200*1000**.25 =
1124.6826503806983`, and 6857.142857 frames per triplet. These are independent
reference calculations, not Rust execution. Static review only; no builds,
tests, timing measurements or WAV generation. I did not access forbidden
sources (§0.2).

## Independent Astra re-review · Linux · 75abd30..3c27d87

**Approve the standalone V1–V5 node.** All three requested fixes are in
place. This verdict does not cover engine integration.

- **Boundary glide:** `chase` (forge_node.rs:791–835) reconstructs only
  strictly held notes, sets zero glide and advances the manager once with
  an empty visitor, before `sample` processes T. No oscillator, filter or
  clock sample is consumed. The guarded pitch hook checks Mono and Legato,
  one and multiple held notes, direct seek and wrap: 60.00025 → 66 → 72,
  then 71.99975 → 60 on release. The old deferred snap is gone.
- **Synthetic fades:** reconstruction clears survivor fades before real T
  gates, leaving the single transport transition. The polyphony-one test
  compares all 48 stereo frames against the survivor alone and guards
  against a silent midpoint. Normal steals still capture `slot.last`.
- **Transfer:** worker-built `Bank` hashes all frame sample bits. The
  compatibility key includes sorted lanes, banks, structural settings,
  non-ramped constants and ordered routes; the map is compared separately.
  Only the seven smoothed bases may vary. Equal rebuilt banks transfer;
  inverted content, drive, shape, source, macro and curve edits refuse.
  The negative bank test checks the old left sample's declining contribution
  through frame 48. This process-local u64 fingerprint is not a print key.
- **Controls:** `control_id` maps exact unprefixed cutoff, position, level
  pairs and glide only. `prepare` validates local IDs, source/via indices,
  depth, bases and physical constants. Invalid hook bases fall back to patch
  values; nonfinite offsets become zero. The +1/−0.75 test checks 1124.68265
  Hz and every step of the 240-sample ramp across a compatible base edit.
  Callers must reject unmapped names; raw registry ordinals can alias local IDs.
- **RT and blocks:** hashing and storage construction stay off callback;
  transfer swaps boxes, chase uses bounded arrays and in-place ordering.
  No new callback allocation, free, lock, I/O, logging or panic path found.
  Guarded tests cover repeated steals, 32 voices, comb resets, maximum drive
  and resonance at 44.1/192 kHz, invalid oscillator and insert output and
  subsequent finite signal. Absolute edges remain off-first. `exact_prefix_and_swap`
  compares stereo samples across 64/256/480/512/4096, including the frame
  24000 handoff, and repeats live seek at two sizes. Equality is numeric,
  not signed-zero bit inspection. The eight-bar phase assertion remains a
  clock test; no release CPU timing or all-size wrap audio comparison supplied.

`git diff --check 75abd30..3c27d87` exited 0. Reviewed the supplied
`/tmp/opencode/nl1-8894eaf/T-250-chase.log` with lines ≥250 characters
filtered out: initial integration run 5 passed/5 failed (glide, fade, bank,
constants, validation); final node units 2/2 and integration 11/11 passed,
followed by a completed dev check. No independent Cargo run. Host hooks,
retirement and full-graph verification remain lead-owned. I did not access
forbidden sources (§0.2).
