# rizz-forge-visual-model

Standalone pure mathematical model for Forge ADSR presentation geometry and
inverse gestures. It is not audio DSP, voice state, UI, a plugin ABI or host
integration. It exists so Rune/Shared Interface/Astra can share one exact
interpretation of the stable Forge envelope laws and control descriptors.

## Boundary

Owned here:

- stable `env1`/`env2`/`env3` envelope key stems, units, ranges and defaults;
- exact rational curve shape and algebraic inverse for presentation math;
- integer-rounded segment frame conversion used by Forge;
- segment-local time/level points for attack, decay and release;
- canonical note-on attack/decay geometry and independent gate-off release geometry;
- strict inverse horizontal time and vertical unit-level gestures;
- inverse curved segment progress where mathematically unique;
- inverse curve percent at fixed interior normalized progress;
- restart/legato/reset-to-zero visual start-state math.

Explicitly unavailable or outside scope:

- sustain has no time endpoint and no inverse curved progress because it is constant while gated;
- inverse progress is unavailable when endpoint mapping is flat or a requested level is outside endpoint range;
- curve inversion is unavailable at normalized progress 0 or 1 because every curve maps endpoints identically;
- release placement in an absolute song timeline is host state and is not inferred;
- no renderer, widget, automation lane, preset, audio callback, DSP fork or MIDI lifecycle behavior is implemented.

## DTO semantics

`AdsrControlValues` uses stable descriptor units: attack/decay/release in
seconds, sustain as normalized ratio-unit `r` `0..1`, and curves in percent `-100..100`. Descriptors also expose the stable Linear/Log/Choice taper and 5 ms/0 ms smoothing metadata.
`TimeLevelPoint` uses mathematical upward-positive level coordinates; screen
vertical inversion remains renderer responsibility. `ShapedLevelPoint.time_s`
is segment-local. `EnvelopeGeometry` deliberately separates note-on-relative
attack/decay time from gate-off-relative release time.

Inverse gesture functions are strict: coordinates outside normalized windows,
non-finite input or times outside Forge descriptor domains return `None`
rather than pretending a mathematically unsupported edit exists. Accepted time
gestures report both requested seconds and the effective integer-frame time
that Forge will render.


## FW4a upstream meter vectors

At exact isolated Manifold pin `8c14b6a11244e1106467c0eccd4d72ed6c41aa02`,
the crate also verifies presentation meter semantics through the real upstream
EQ8 and Multiband Dynamics code. These are measurement/geometry receipts, not
copied DSP and not a UI join.

EQ8 meter bands are exactly 64 log-spaced frequency bins:
`20 * 1000^(band/63)` Hz for bands `0..63`, so band 0 is 20 Hz and band 63 is
20 kHz. Meter values are dB and must match the upstream
`Eq8::response_db_at` query at the same frequency; band 64 is unavailable.
The generated fixture uses band1 low shelf enabled at 150 Hz with +12 dB gain,
Q 1, output 0 dB and mix 1 after reset-to-target.

Multiband Dynamics meter bands `0..2` are signed dB gain adjustments: upward
expansion is positive and downward compression is negative. Band 3 is
unavailable. The fixture uses a 1 kHz stereo sine with threshold -16 dB,
downRatio 8, upDepth 0.85, attack 1 ms, release 50 ms and mix 1. Quiet
amplitude 0.008 yields positive mid meter; loud amplitude 0.75 yields negative
mid meter. Exact full three-band sign vectors are committed because loud input
can leave low/high side bands in upward-positive territory.

Regenerate and compare with:

```bash
cargo run --locked --release --example fw4a_meter_vectors > /tmp/fw4a-meter-vectors.json
cmp /tmp/fw4a-meter-vectors.json fixtures/fw4a-meter-vectors.json
```

## FW4b wavefolder transfer-plot audit

At the same exact Manifold pin, `fw4b-wavefolder-transfer.json` compares the
65-point input contract used by upstream `mountCurve` (`x = -1 + 2i/64`) with
controlled probes through the real upstream `Wavefolder` kernel. The generic
`mountCurve` default sampler is included only as the existing presentation
comparison; it is a normalized tanh shaper and is not a wavefolder model.

The exact memoryless raw wavefolder transfer plot is **unavailable at this
pin** without upstream API support. `fold_raw` is private upstream and is not
copied here. The complete public processor is also not a memoryless transfer
function: it includes anti-aliasing, pre/post history, a 5 Hz DC blocker, tone
damping, smoothing and optional factory oversampling. The fixture therefore
contains two honest real-processor probes at 48 kHz with folds 2.5, symmetry 0,
dampHz 14000 and mix 1:

- `stepOutput`: output at the second frame after a fresh `0 -> x` transition;
- `rampOutput`: output at the final frame of a fresh 64-frame linear `0 -> x` ramp.

Their mismatch is evidence of input-path dependence. In particular, the
asymmetric topology is rectifying and does not follow the odd-sign shape of the
generic UI shaper. These vectors must not be presented as exact raw static
`fold_raw` samples; they are measured nonlinear-system responses.

Regenerate and compare with:

```bash
cargo run --locked --release --example fw4b_wavefolder_transfer > /tmp/fw4b-wavefolder-transfer.json
cmp /tmp/fw4b-wavefolder-transfer.json fixtures/fw4b-wavefolder-transfer.json
```

## FW2 oscillator waveform truth vectors

`fw2-oscillator-vectors.json` verifies the oscillator waveform source used by
the canonical Forge analysis preview. The audio/DSP owner remains upstream
RizzDAW: recipe frames are generated by `rizz-dsp::forge::recipes` and the
comparison oracle is `rizz_vm::forge::analysis::Frames::samples`. This crate
owns only strict presentation geometry and does not generate or reimplement
wavetable DSP.

Verified contract:

- `osc1.pos` and `osc2.pos` are ratio-unit `r`, `0..1`, default 0, Linear taper,
  5 ms smoothing;
- canonical recipes currently expose 48 catalog entries, each revision 1 and
  catalog version 1;
- baked recipe morphs have 9 frames of 2048 samples;
- `effectivePosition = clamp(position, 0, 1)`;
- `framePosition = effectivePosition * 8` for the canonical 9-frame morph;
- the preview linearly interpolates adjacent frames as
  `a + fract(framePosition) * (b - a)`;
- positions below 0 render exactly as position 0 and positions above 1 render
  exactly as position 1;
- non-finite positions are unavailable in this strict visual model rather than
  silently producing a plot.

The fixture contains the full recipe identity catalog plus full 2048-sample
truth vectors for Basic, Quiet Nave and Steam Tunnel at exact frame positions
0/0.5/1 and fractional morph position 0.6875 (frame coordinate 5.5). Generation
asserts every visual-model sample bit-matches canonical `Frames::samples`
before writing the receipt. Path dependencies on `rizz-dsp`/`rizz-vm` are
dev-dependencies used only by tests and fixture generation, not runtime library
dependencies.

Regenerate and compare with:

```bash
cargo run --locked --release --example fw2_oscillator_vectors > /tmp/fw2-oscillator-vectors.json
cmp /tmp/fw2-oscillator-vectors.json fixtures/fw2-oscillator-vectors.json
```

## Validation

From this directory:

```bash
cargo test --locked --lib -- --test-threads=1
cargo clippy --locked --all-targets -- -D warnings
cargo fmt -- --check
cargo run --locked --release --example fw4a_meter_vectors > /tmp/fw4a-meter-vectors.json
cmp /tmp/fw4a-meter-vectors.json fixtures/fw4a-meter-vectors.json
cargo run --locked --release --example fw4b_wavefolder_transfer > /tmp/fw4b-wavefolder-transfer.json
cmp /tmp/fw4b-wavefolder-transfer.json fixtures/fw4b-wavefolder-transfer.json
cargo run --locked --release --example fw2_oscillator_vectors > /tmp/fw2-oscillator-vectors.json
cmp /tmp/fw2-oscillator-vectors.json fixtures/fw2-oscillator-vectors.json
```

## License

`MIT OR Apache-2.0`.

## FW3 modulation range/route overlay vectors

`fixtures/fw3-modulation-overlays.json` is generated by
`cargo run --locked --release --example fw3_modulation_overlays` and records
canonical `rizz-vm` `Draft::modulation_travel` plus route-feedback vectors.
The isolated visual crate owns only normalized rotary presentation geometry:
canonical normalized rotary angles start at `3π/4` and sweep positively by
`3π/2` in y-down logical points, with deterministic arc interpolation using
the same 0.08-radian segment law as the shared rotary geometry.

Important verified semantics:

- route feedback is sorted by matrix slot even when patch route objects are
  written in another order;
- `matrix.N.depth` is a normalized wire override denormalized through the
  linear `-1..1` descriptor, so normalized `0.9` means physical depth `0.8`;
- LFO polarity, via multiplication, route summation and final normalized
  clamping follow the canonical host-neutral `Draft` implementation;
- `base` is the independent unmodulated position and may lie outside the
  static travel interval when fixed positive/negative sources such as
  Constant shift both endpoints;
- discrete destinations and continuous destinations without routes expose no
  modulation-travel overlay;
- non-finite, out-of-range or `low > high` overlay inputs are unavailable
  rather than approximated.

Like FW2, the `rizz-core`, `rizz-dsp`, `rizz-vm` and `serde_json` path or
registry entries are dev-dependencies used solely for canonical test/generator
oracles. They are not runtime dependencies of the visual model.

## FW5 MIDI activity/voice indicator vectors

`fixtures/fw5-midi-voice-indicator.json` is generated by
`cargo run --locked --release --example fw5_midi_voice_indicator` and records
strict input-side MIDI activity plus lane/voice indicator semantics. The model
references the canonical Forge live/Studio ownership boundary: channel/pitch
key identity is `channel*128+pitch` for channels `0..15` and pitches `0..127`;
note IDs are nonnegative; overlapping presses require distinct IDs; zero-
velocity note-on is key-up; 32 input lanes allocate first-free and otherwise
steal the oldest lane.

Important verified semantics:

- MIDI activity is an event-edge indicator only for a nonempty accepted input
  batch. No visual decay, pulse width or wall-clock hold law is invented;
  hosts own that presentation timing.
- The voice count is input-lane occupancy: actively held plus sustained or
  deferred lanes. It is not an audible DSP voice count and does not include
  envelope tails after input ownership ends.
- Reusing a still-held channel/pitch/note-ID triple emits exact off then on on
  the same lane. Distinct channels or note IDs own independent lanes.
- Sustain defers key-up without emitting a gate, unmaps the physical key, and
  lets a retrigger allocate an independent lane while the old lane remains
  sustained. Pedal-up releases sustained lanes in lane order while actively
  held notes remain.
- All-notes-off respects the pedal; panic clears all input lanes and pedal
  state.
- Malformed, nonmonotonic or oversized input batches are rejected as a whole
  and panic visual input state without retaining a valid prefix.
- A direct dev-only oracle test compares first-free and oldest-lane stealing
  against `rizz_engine::forge_live::Lanes` for the 33-note overflow vector.

The `rizz-engine` path entry is a dev-dependency used solely for canonical
oracle tests. It is not a runtime dependency of the visual model.

## FW6 invalidate-on-change geometry benchmarks

`fixtures/fw6-invalidation-benchmarks.json` is generated by
`cargo run --locked --release --example fw6_invalidation_benchmarks` and is a
byte-stable semantic/count receipt. The isolated cache law is a single-current-
entry exact-key presentation cache: equal keys hit, different keys or explicit
invalidation rebuild exactly once, and floating-point keys use input bits rather
than numeric equality. This is conservative: `+0.0`/`-0.0` and distinct NaN
payloads never share entries.

Deterministic benchmark coverage:

- oscillator frame banks are reused by selected table, matching the canonical
  guidance that hosts should cache `Frames` rather than rebuilding wavetable
  data every repaint;
- changing oscillator position rebuilds interpolated samples without
  rebuilding the frame bank; changing table rebuilds both;
- rotary modulation overlays rebuild when any center, radius, low, base or
  high input key changes;
- envelope geometry rebuilds when any timed control, curve, sample-rate or
  release-start input key changes;
- unchanged inputs have deterministic zero rebuild counts after the first
  build.

Wall-clock medians are emitted by the generator on stderr only and are excluded
from the byte-stable fixture because timing is machine/load dependent. They are
supplemental evidence, not semantic truth. The expensive case is substantial:
canonical frame-bank construction is orders of magnitude costlier than an exact
cache hit, while small overlay/envelope rebuilds are comparatively cheap.

## FW fallback A macro/default/unit golden vectors

`fixtures/fwa-macro-default-unit-vectors.json` is generated by
`cargo run --locked --release --example fwa_macro_default_unit_vectors` and is a
byte-stable fallback truth source for hosts that need canonical control facts
before richer visualization work exists.

The fixture combines two existing canonical surfaces without reimplementing
them:

- the complete `rizz-dsp` Forge V1 descriptor catalog in canonical order,
  including key, physical unit, minimum, maximum, default, taper, smoothing,
  help text, canonical normalized default and default round-trip where the
  taper supports continuous normalization;
- the canonical `rizz-vm` macro-strip validation report for patch-owned
  `macro1..macro8`, including exact focus order, compact/expanded geometry,
  unmapped lanes, isolated route endpoints, via-scaled endpoints, exact entry,
  keyboard stepping, malformed-input rejection, cancellation, reset and draft
  cancellation invariants.

Array positions are discovery ordering only, never persistent automation
identity. Host/preset performance shortcuts are explicitly outside the
patch-owned macro-strip lane, and static route endpoints are not live modulation
playback. Exact fixture floats are preserved rather than rounded; for example
the second macro endpoint is `0.04999999999999999`, matching the canonical
floating-point result rather than a prettified display value.

## FW7 canonical filter response curves

`fixtures/fw7-filter-response-curves.json` is generated by
`cargo run --locked --release --example fw7_filter_response_curves` and pins
small-signal Forge filter display truth across actual modes, cutoff and
resonance at 44.1/48/96 kHz.

The generator does not implement or fork filter DSP. It measures the canonical
`rizz-dsp` zero-delay-feedback filter with the same 4096-sample impulse and
Goertzel response law used by `rizz-vm` `Response::curve_analysis`. The default
empty-patch Filter 1 low/1000 Hz/resonance-0 case at 48 kHz is bit-exact
against that canonical oracle (zero sample-bit mismatches; peak metadata bits
equal). Because the shipped host preview is fixed at 48 kHz, the 44.1/96 kHz
rows are explicitly extended analysis vectors through the same law, not claims
that the canonical preview dynamically follows host rate.

Coverage includes:

- all eight active modes plus flat `off` bypass vectors;
- resonance `0`, `0.5`, `0.9` at 1 kHz/48 kHz;
- cutoff boundary/mid vectors at 20 Hz, 1 kHz and 20 kHz;
- rate matrix at 44.1, 48 and 96 kHz;
- SVF cascade false/true comparison;
- comb positive/negative feedback comparison;
- formant vowel `0`, `0.5`, `1` comparison.

Static curves are not live modulation playback. Cascade is not applicable to
ladder/comb/formant in canonical DSP, and negative feedback only affects comb.
Comb frequency is clamped at 5 kHz in canonical DSP even though the shared cutoff descriptor reaches 20 kHz. Nonzero drive is nonlinear saturation: the fixture's +36 dB amplitude witness
shows a 1.0447939531438877 dB maximum normalized-response difference between
0.001 and 0.01 impulses, so no single memoryless linear response is truthful
for that case.

## FW8 LFO display vectors

`fixtures/fw8-lfo-display-vectors.json` is generated by
`cargo run --locked --release --example fw8_lfo_display_vectors` and pins
canonical Forge LFO display truth without implementing LFO DSP in the visual
crate.

The default empty-patch `lfo1` sine/1-4/transport/bipolar two-bar preview at
120 BPM is bit-exact against `rizz-vm` `LfoShape::waveform` (zero sample-bit
mismatches). Curves use canonical `rizz-dsp` `Lfo::value` at exact 960-PPQ
musical ticks.

Coverage includes:

- deterministic shape cycles for sine, triangle, saw-up, saw-down, square,
  pulse and a nonzero four-step custom table;
- pulse widths `0.25/0.5/0.75` and unipolar sine mapping;
- exact discontinuity probes at saw cycle edges, square half/cycle edges, pulse
  width edge and custom step edge;
- phase-degree clamp/mapping vectors, transport/note/free anchors and resolved
  `PatternPhase` overriding tick/rate phase;
- all 22 canonical sync wire rows plus free-Hz period behavior at 60/120/240
  BPM;
- rounded absolute-frame edge snapping for triplet square waves;
- delay/fade depth vectors;
- separate seeded stochastic truth for hold and smooth-random.

`hold` and `smooth-random` are not deterministic waveform laws. They are
seeded cycle streams: reproducible only for exact seed/cycle identity and
therefore excluded from deterministic shape curves. Structural rate patterns
are not approximated; canonical preview hides pattern-active waveform. Free Hz
preserves seconds rather than musical tick period, so its tick period changes
with BPM.

## FW9 ENV2 and matrix destination curves

`fixtures/fw9-env2-matrix-destination-curves.json` is generated by
`cargo run --locked --release --example fw9_env2_matrix_destination_curves` and
pins canonical ENV2/modulation-matrix truth without implementing either DSP or
matrix evaluation in the visual crate.

The canonical ENV2 default preview is bit-exact between
`rizz-vm EnvelopeShape::samples` and an independent canonical-`Env` raw render
passed through the documented max-bin reduction law. The preview processor is
fixed at 1200 Hz analysis rate with a fixed 0.25 s visual hold; attack/decay
and release times are otherwise descriptor times. A crucial boundary is that
this canonical preview starts one initial gate with `Retrigger::Restart`
regardless of the patch retrigger choice. Restart/legato/reset-to-zero affect
later gates and are pinned separately at 48 kHz.

Coverage includes:

- exact default and curved ENV2 previews, frame counts at 44.1/48/96 kHz,
  attack curve −100/0/+100 vectors, early non-sustain release continuity and a
  FW1 inverse-progress witness;
- all seven live V1 matrix destinations in canonical order:
  `filter1.cutoff`, `filter2.cutoff`, `osc1.pos`, `osc2.pos`, `osc1.level`,
  `osc2.level`, `glide.time`;
- exact normalized-input to physical-output rows plus 65-point dense curves
  over sum `[-1,1]` and clamp witnesses outside that domain;
- exact source domains, including conservative display hulls versus narrower
  host/input truth for key and seeded random;
- bipolar positive/negative depth endpoint reversal, ENV2-via-bend corner
  multiplication and exact matrix smoothing/interruption vectors;
- zero-sum exact base preservation. The logarithmic cutoff descriptor
  normalize/denormalize roundtrip at the default differs by one decimal ulp
  (`999.9999999999999` versus exact matrix target `1000.0`), so display code
  must not replace canonical matrix zero-sum behavior with an independent
  roundtrip.

Continuous controls outside the first seven destination IDs are not matrix
destinations even if they have linear/log tapers. Discrete destinations,
route-less overlays, live time-varying outputs as static curves and inverse
depth recovery after clipping are explicitly unavailable.

## FW10 oscillator source/post-warp comparison

`fixtures/fw10-oscillator-warp-comparison.json` is generated by
`cargo run --locked --release --example fw10_oscillator_warp_comparison` and
pins canonical source-versus-post-warp behavior without implementing
oscillator DSP in the visual crate.

Comparisons use two independent canonical `rizz-dsp Osc` instances reset with
the same seed, `random=0`, `pos=0`, unison 1 and identical step streams. The
`Warp::None` lane is the source. Repeated source rendering is bit-exact, and
zero warp amount is exactly bit-identical for all six warp modes in the
256-sample canonical cycle witness; that identity is not waveform flattening.

Coverage includes:

- full source/post cycles at step `1/256` for bend, sync, mirror,
  pulse-width, sync-aa and mirror-aa at amount 0.5;
- amount sweeps `0/0.25/0.5/1`, Basic morph positions `0/0.5/1`, exact
  finite/flat/constant-bit metrics and first-difference indexes;
- canonical pre-AA read-phase metadata for supported warp modes, including
  sync restarts, mirror rising/falling slopes and pulse-width junctions;
- seeded/random phase witnesses for keys 60 and 61 at random `0/0.5/1`;
- AA rate truth: at step 0.25 and amount 1 both AA modes are bit-identical to
  dry because canonical AA bypasses at fastest warped rate `>=0.5`; this is a
  bypass, not a flat warp curve. Step 0.06 vectors distinguish sync-aa's
  0.4..0.5 dry crossfade from mirror-aa outside that crossfade;
- forward/reverse AA witnesses with zero bit mismatches.

Forge exposes no deterministic oscillator phase-offset control. `pos` is table
morph position, not phase; `random` scales seeded initial lane phases once at
voice start. AA modes do not have a single memoryless post-warp output curve
because they combine a primary read, a second junction read and
rate-dependent dry crossfade/bypass. Unison greater than one likewise has no
single post-warp mono waveform because lanes have independent phases/rates
plus stereo normalization and coherence history. Private warp internals remain
non-ABI display evidence only.

## FW11 patch compare and slot targeting invariants

`fixtures/fw11-patch-compare-slot-invariants.json` is generated by
`cargo run --locked --release --example fw11_patch_compare_slot_invariants`
and pins canonical patch-compare, cancellation, preset-switching and exact
slot-targeting behavior through the real `Draft`, `DraftCompare` and
`SlotEditor` contracts.

Compare is read-only loaded-patch inspection, not dry audio or DSP truth. A
clean draft rejects compare; after editing cutoff from canonical loaded
`112.47 Hz` to draft `8.800 kHz`, compare enters phase `LoadedPatch`, repeated
entry is idempotent, bounded loaded-preview serialization is 133 bytes, and
neither patch nor edit revision changes. Restore only exits inspection and
preserves the edit. A newer edit during compare exits compare and remains
authoritative.

The fixture embeds canonical oracle reports for draft compare, the factory
session workflow and the shared stale-Apply fixture. It also directly proves
slot identity invariants: Apply validates only for the exact opening
track/slot/revision/patch state; wrong track, stale revision, wrong slot and
foreign patch errors are exact; failed validation preserves the dirty draft.
Cancellation restores the opening patch, produces no Apply request and is an
ordinary local revision carrying opening state. Preset switching to Deep
Diction, cancellation back to Wobble 1/8T, Apply, reopening at revision42 and
stale-editor rejection are pinned.

`DraftPreview` is bounded immutable patch state for host-owned mirroring; it
is not an audio parameter stream or permission to publish. Local edit
revisions wrap and are not host document revisions.

## FW12 geometry reduction experiments

`fixtures/fw12-geometry-reduction-experiments.json` is generated by
`cargo run --locked --release --example fw12_geometry_reduction_experiments`
and compares exact extrema-preserving dense-waveform reduction against uniform
endpoint-inclusive decimation for narrow display widths 16, 32, 64 and 128.

The reduction law is explicit and bounded: extrema column `i` covers contiguous
source range `i*len/columns..(i+1)*len/columns`, so every source sample is
covered exactly once and the union of output min/max pairs preserves global
source extrema bit-for-bit. Uniform decimation uses endpoint-inclusive floor
indexes `floor(i*(len-1)/(columns-1))` and is only a comparison baseline, never
exact peak geometry.

Canonical 2048-sample waveform rows cover Basic at position0.5, Quiet Nave at
0.6875 and Steam Tunnel at0.6875. Exact source extrema, bin ranges, extrema
pairs, uniform indexes/samples, positive/negative/absolute peak shortfalls and
per-bin missed-extrema counts are pinned. Boundary witnesses mark zero columns,
columns above source length and non-finite input unavailable; one-column
uniform reduction is exactly the first source sample.

Cache scenarios reuse the FW6 exact-key single-current cache law. Width16
repetition hits, switching to32 rebuilds, and returning to16 rebuilds because
only one current entry is retained. Explicit invalidation rebuilds once, eight
bit-distinct morph positions rebuild eight times, and extrema/uniform outputs
never share an entry. Wall-clock reduction CPU medians are emitted on stderr
only and intentionally excluded from the byte-stable fixture; no GPU,
rasterizer, painter or host rendering performance is claimed.

## FW13 envelope fit tiers

`fixtures/fw13-envelope-fit-tiers.json` is generated by
`cargo run --locked --release --example fw13_envelope_fit_tiers` and measures
canonical ENV1/ENV2 geometry using only published `rizz-vm` APIs. It does not
implement or inspect the Studio layout fix owned by Astra.

Published geometry is exact: minimum width280, compact below560, expanded at
exactly560 and above, compact required height390, expanded required height454.
Compact rotary lanes are60×94 and expanded lanes76×110; the published rotary
minimum is56×90, leaving compact margins4×4 and expanded margins20×20.
At width280 the ADSR row ends at x264 with16 points spare, the bend row ends
x212 with68 spare, and retrigger+reset end x278 with only2 spare. At width560
the corresponding right edges are328,260 and278.

Vertical clipping evidence is explicit: compact bend-row bottom is350 inside
required bottom390 (40-point gap occupied by lower rows); expanded bend-row
bottom is414 inside required bottom454. Width280/height389 and width560/height453
are rejected rather than shrinking hit targets. Width279 has no canonical frame.

For a 1920×1080 physical two-column split host (960×1080 physical), canonical
logical outcomes are expanded-full at scale factors1,1.25 and1.5, and
compact-full at scale2. Proposed host fit tiers are expanded-full,
expanded-scroll, compact-full, compact-scroll, unsupported-narrow and
unsupported-invalid-extent. Scrolling/pagination is required instead of
shrinking when height or width is insufficient.

## FW14 dense route-label width/overflow fixtures

`fixtures/fw14-route-label-overflow.json` is generated by
`cargo run --locked --release --example fw14_route_label_overflow` and pins a
dense 16-of-16 canonical modulation matrix against exact source/via/destination
lane geometry at widths280,360,619,620,768 and960.

The matrix breakpoint is620: compact rows are166 high and required dense height
is2794; expanded rows are110 high and required dense height1898. At width280,
source/via/destination lane widths are244/118/118. At exactly620 expanded,
they are114/98/168. Focus is row-major through slot16 remove at order80, and a
full matrix has no Add-route lane.

Canonical longest value labels are disclosed with ties: source/via `velocity`,
`pressure`, `constant` (8 chars); destination `filter1.cutoff` and
`filter2.cutoff` (14 chars). Lane overflow is evaluated only with explicit
noncanonical reference probes of6/7/8/9 logical points per character because
Forge publishes no font, padding, ellipsis or raster metrics. Under those
probes, a 14-char destination fits width280's118-point lane at8 but overflows
by8 at9. `Remove route` exactly equals the96-point button lane at8 and
overflows by12 at9. Caption-space-value stress strings are separately measured
but are not canonical single-line rendering; for example `Destination
filter1.cutoff` overflows the width280 destination lane at all probes.

Real overflow remains unavailable without host font metrics and padding. Dense
matrix geometry never shrinks hit targets to accommodate labels.

## FW15 retrigger and bipolar bend reset/keyboard invariants

`fixtures/fw15-retrigger-bend-invariants.json` is generated by
`cargo run --locked --release --example fw15_retrigger_bend_invariants` and pins
canonical ENV1/ENV2 retrigger choice behavior plus ENV1/ENV2/ENV3 bipolar bend
input semantics.

Retrigger choices are exactly `restart`, `legato`, `reset-to-zero`. Discrete
keyboard stepping uses normalized step0.5: implicit `restart` steps to `legato`,
then `reset-to-zero`; outward movement at the top is a nonmutating clamp, fine
mode does not subdivide a choice, reset returns `restart`, invalid exact text is
nonmutating, and cancellation restores even an originally absent wire bit-for-bit.
ENV2 steps independently without writing ENV1. Feedback text is pinned for all
three modes. The 192-point preview remains one initial gate-on/hold/gate-off
cycle; it labels the selected mode but is not multi-note retrigger playback or
audio proof.

Attack/decay/release bend controls range -100..100 percent linearly. Bipolar
center/default0 percent is normalized0.5, not zero. Coarse keyboard movement is
normalized0.01 (2 percent from center), fine movement normalized0.001 (0.2
percent from center). Endpoints are normalized0/1 for -100/+100 percent;
outward steps are nonmutating and reverse steps move inward to -98/+98 percent.
A scalar reset writes explicit normalized0.5, while cancellation removes an
originally absent wire exactly. Scoped `reset_envelope` removes implicit-default
ENV1 wires in one revision, preserves routes and ENV2 edits, and a second reset
is disabled/nonmutating.

## FW16 descriptor precision text roundtrip fixtures

`fixtures/fw16-precision-text-roundtrip.json` is generated by
`cargo run --locked --release --example fw16_precision_text_roundtrip` and pins
all394 canonical V1 descriptors through the shared readout/parser laws.

Default-readout parsing succeeds for394/394 descriptors. Exact wire roundtrip is
382/394: linear326/332, log12/18, integer7/7 and choice37/37. The twelve inexact continuous rows are tiny representation-path epsilons,
led by ENV sustain at normalized1.1920928910669204e-8, not display-precision
loss. Separate stress rows show real display rounding: ratio input0.123456
reads `0.123` and reparses with normalized error0.000456; cutoff1234.56 Hz reads
`1.235 kHz` and reparses0.44 Hz high; glide1.23456 s reads `1.23 s` and reparses
4.56 ms low. Display text is therefore not a preservation guarantee for
arbitrary automation streams.

Only the first seven descriptor indices (`filter1.cutoff`, `filter2.cutoff`,
`osc1.pos`, `osc2.pos`, `osc1.level`, `osc2.level`, `glide.time`) are live V1
matrix destinations/host-backed automation keys. The other387 descriptors are
editing/discovery vocabulary hidden from that live automation surface by absence
of a destination.

Locale/unit probes pin explicit parser behavior: decimal commas `0,5` and
`112,47 Hz` are accepted; grouped `8,800 Hz` is accepted; `20,000 Hz` is rejected
as ambiguous; malformed mixed locale text is rejected. Unicode minus is accepted,
`kHz`/`k` scale by1000, `ms` scales seconds, endpoints snap within one f32
epsilon of the endpoint, farther out-of-range and nonfinite input fail closed.
Integer input rejects decimal text, choices are case-sensitive, and boolean
choices accept on/off spellings.

## FW17 dual oscillator phase/sync preview fidelity limits

`fixtures/fw17-dual-oscillator-phase-sync.json` is generated by
`cargo run --locked --release --example fw17_dual_oscillator_phase_sync` and
measures the canonical Basic-table preview against the real oscillator oracle.

At the exact normalized timebase of one table step per sample, the unwarped
2048-sample output matches the canonical frame closely but not bit-for-bit:
2026/2048 bits equal, max abs error5.960464477539063e-8. Resampling a 440 Hz /
48 kHz cycle back to2048 points has max abs error0.0004145503044128418 and
correlation0.9999999927820198. Direct index comparison at musical rate is a
negative control, not a valid preview comparison.

Both table oscillators reset from the same voice seed and share pitch rate.
With random0 they remain phase-aligned even across different seeds. Random0.5
decorrelates same-seed output (correlation0.6369801038241811), random changes
after voice start are latched/non-effective, and there is no deterministic
`oscN.phase` control: `oscN.pos` is table morph position, not phase. A coherent
weighted dual mix can match summed frame previews only in the controlled
random0/unison1/no-warp case (2028/2048 bits equal, max error5.96e-8); the
independent normalized thumbnails do not carry enough phase/level/stereo state
for a general truthful dual preview.

`sync` warp amount0.5 is self phase multiplication by4.5, not oscillator-to-
oscillator slave sync. Sync amount0 is bit-identical to no warp; active sync is
uncorrelated with the unwarped source in this measurement, while sync-aa differs
slightly from pre-AA sync (2043/2048 bits equal, max0.003579174168407917).
Detune at unison1 is completely inert/bit-identical; unison4 detune50 diverges
from the single-frame preview because lane scatter/coherence normalization is
outside that thumbnail.

## FW18 pan/spread/unison presentation bounds

`fixtures/fw18-pan-spread-unison-bounds.json` is generated by
`cargo run --locked --release --example fw18_pan_spread_unison_bounds` and
measures the canonical oscillator stack presentation for osc1 and osc2.

Canonical geometry has minimum width280, compact width below520, expanded width
exactly520 and above. Compact required height is564 with a280-wide minimum plot
of260×27 at x10,y533; expanded required height is416 and places the lane plot
beside controls. Undersized width/height inputs are rejected.

The lane display law is static presentation geometry: unison is integer1..16,
detune is fixed to the ±100-cent vertical axis, spread maps semantic pan to a
horizontal ±1 axis, positive tuning moves upward despite y-down coordinates,
and marker radius is3.5+gain*1.5. At full spread/detune in compact width280,
endpoint centers reach x15/x265 and y538/y555 while complete circular markers
remain inside the plot. Osc1 and osc2 use the same law with independent patch
state; identical settings produce identical lane geometry.

Measured limits: one lane is always centered and gain1; two lanes treat lane0
as the center lane under the canonical center-blend rule; curve0.25 pushes
inner unison lanes toward the outer ±100-cent endpoints while curve4 compresses
inner lanes toward center. Blend0 gives center lanes radius5 and side lanes
radius3.5; blend1 reverses that presentation weight.

The display is not audio truth: semantic pan precedes equal-power square-root
coefficients, gain/radius is not post-normalization loudness, adaptive unison
coherence normalization is outside the static lane display, and no phase,
beating or time-varying state is animated.

## FW19 live-patch vs draft macro assignment ranges

`fixtures/fw19-macro-assignment-ranges.json` is generated by
`cargo run --locked --release --example fw19_macro_assignment_ranges` and
measures opening/live patch state against local edited-draft macro assignment
ranges without publishing that draft.

Per-macro ranges are isolated hypothetical full-source sweeps in destination-
normalized coordinates. The current macro knob value does not define the sweep
endpoints: changing macro1 to0.2 and macro2 to0.9 leaves all measured endpoint
intervals unchanged. In the opening patch, macro1 cutoff depth+0.4 spans
0.50→0.90 while macro2 depth−0.45 is reversed and spans0.05→0.50; their same-
destination intersection is only the point0.50, while aggregate conservative
travel spans0.05→0.90.

Local draft edits diverge from the opening patch until a host publishes the
generated request. Moving cutoff base to normalized0.8 and overriding
`matrix.2.depth` to normalized0.75 changes macro2's effective depth from−0.45
to+0.5 without changing the stored route depth. Both macro endpoint intervals
then clamp to0.80→1.00, producing a wide intersection of width
0.19999999999999996. `matrix.N.depth` normalized0.5 is exactly zero depth and
produces a zero-width, non-reversed assignment interval.

The measured intersection is presentation analysis only. It is overlap of
isolated endpoint intervals, not joint modulation truth; aggregate modulation
travel remains the conservative independent-source hull, and macro-as-via
routes are not flattened because they depend on live primary-source signals.

## FW20 preset-bank search/selection identity

`fixtures/fw20-preset-bank-identity.json` is generated by
`cargo run --locked --release --example fw20_preset_bank_identity` and measures
canonical browser identity through host-supplied partial library snapshots and
failed imported-patch validation. No filesystem import or persistence is
implemented.

The full factory library has128 presets; partial snapshots measure Wobble24,
Wobble+Bass48, Lead16 and progressive Wobble+Bass+Lead64. Durable selection
identity is exact preset name plus exact expanded patch bytes and mappings,
not a row/match/library index. Copper Kite is full-library index48 but Lead-
partial index0 with byte-identical patch/mappings; Wobble 1/8T also preserves
patch bytes and all four performance mappings across the Wobble partial.

Scoped and loose queries are measured: `bank:"Wobble"` and `bank:wobble` each
match24, `genre:dubstep` matches8, exact `character:"wide sweep"` and loose
`dubstep wide sweep` each match one. Before Lead import, query `copper` has0
matches; after adding the Lead bank it has one match.

Stale row protection is exact: after partial removal or library reordering,
`choose_match_named` returns `Stale Forge preset browser row` before mutation
and preserves query/cursor. A corrupt imported Copper Kite patch with
`osc1.pos=2.0` fails validation as `Unsupported Forge value: osc1.pos`, leaves
the opening draft unchanged and preserves query/cursor. Successful explicit
selection replaces the draft with the exact library patch/mappings and clears
query and cursor. Clear-to-selection restores the current identity when present
in the supplied library and returns no index when the partial library does not
contain it.

## FW21 dynamic visual cache invalidation measurements

`fixtures/fw21-dynamic-cache-invalidation.json` is generated by
`cargo run --locked --release --example fw21_dynamic_cache_invalidation` and
records one observed wall-clock measurement run on this session VM. Timing
values are deliberately marked volatile/not bit-reproducible; the stable oracle
is exact cache hit/build behavior.

Using the single-current-entry exact-key visual geometry cache, continuous
oscillator morphing through2048 distinct f32 position bit keys caused2048
builds and0 hits. Observed per-request timing: median2769 ns, p95 2986 ns,
p99 3041 ns,max12486 ns. Repeating one exact morph key caused1 build/2047 hits
with median31 ns,p95 32,p99 32,max3070 ns.

Alternating narrow-tab widths16/32 evicts the single current entry even though
both widths are recent:2048 builds/0 hits,median2412 ns,p95 2947,p99 2981,
max21375 ns. A static width16 workload hit after first build:1 build/2047 hits,
median31 ns,p95 32,p99 33,max2723 ns.

Alternating Basic/Quiet Nave table identity rebuilds canonical frame banks on
every switch:2048 builds/0 hits,median128478 ns,p95 134441,p99 144867,
max382821 ns. Static table identity hits after first build:1 build/2047 hits,
median27 ns,p95 28,p99 29,max163907 ns (the max includes the initial build).

These are control/UI-thread presentation measurements only. They make no GPU,
audio-thread or product-performance claim; target hardware must re-measure
before any release-performance statement.

## FW22 mixed-polyphony canonical reference trace extraction

`fixtures/fw22-mixed-polyphony-trace.json` is generated by
`cargo run --locked --release --example fw22_mixed_polyphony_trace`. Existing
public engine tooling supports the measurement: `ForgeNode` plus its public
`Hooks::gate` callback supplies bounded reference traces, and
`rizz_engine::alloc_guard` counts allocator calls. No heavyweight proposal or
shared-file change was needed.

The canonical score-note mixture uses four overlapping lanes at48 kHz/120 BPM:
key60 lane0 frames0–100,key64 lane1 frames20–120,key67 lane2 frames40–140 and
key72 lane3 frames60–160, with velocities100/90/80/70. Render-only guarding
measures zero alloc/realloc/dealloc calls in all three cases. Patch binding,
table construction,node preparation, positions and output buffers are worker-side
preparation outside the guarded render closure.

At polyphony2 the trace has4 starts/2 releases/2 steals. Because held-voice
stealing chooses the quietest held voice rather than FIFO, the lower-velocity
second lane in slot1 is stolen at frame40; the newly started quieter third lane
is then stolen in the same slot at frame60. Original lane0 remains in slot0 and
is released at frame100, while lane3 releases at frame160.

At polyphony3 the trace has4 starts/3 releases/1 steal: lanes0–2 occupy slots
0–2, then lane4 key72 steals the young quieter lane2 voice in slot2 at frame60.
At polyphony4 there are4 starts/4 releases/0 steals; lanes occupy slots0–3 and
all four note-offs release their exact generations.

Gate traces expose voice-manager causality and exact generations. They are not
MIDI adapter ownership proof (FW5), loudness/envelope-completion measurement,
or a cross-platform bitstream promise. Audio fingerprints are machine-local
oracle evidence for this exact revision.

## FW23 native-slot/rendered-recipe/missing-patch eligibility

`fixtures/fw23-slot-recipe-patch-eligibility.json` is generated by
`cargo run --locked --release --example fw23_slot_recipe_patch_eligibility`.
It combines static inspection of the exact conversion predicate ordering in
`apps/rizzdaw-cli/src/forge.rs` with direct execution of the public
`rizz_engine::forge_print::BoundSource::for_project` patch/input validator on
synthetic open fixtures. It writes no media and mutates no document.

A single editable nonfrozen clip whose passthrough has
`org.rizzdaw.pattern.instrument == "synth"` and no freeze/flow-freeze/Forge-score
key is only a structural conversion candidate. Positive status is not permission
to convert; print preflight/render, verification, rollback ownership and one
same-revision atomic host edit still gate conversion.

Existing real typed native slots and opaque passthrough `org.rizzdaw.forge`
slots both refuse at conversion-track stage with exactly `Cannot replace an
existing instrument`. Rendered compatibility prints carrying the canonical Forge
score key, mixed/audio/missing pattern metadata and empty clip metadata refuse
with exactly `Convert only editable synth clips on a dedicated track`. A frozen
editable synth refuses first through `ensure_editable` with `Frozen track ·
Unfreeze track in Studio before editing clips or instruments.`

Patch binding distinguishes missing empty JSON (`UnexpectedEof`, EOF at line1
column0), malformed JSON, noncanonical serialized patch bytes (`Use canonical
saved patch JSON`), unknown controls (`set.not-a-control: unsupported parameter
or value`) and unresolved Forge input extensions. Canonical empty-set patch
bytes are key-ordered as `{"set":{},"version":1}` and bind successfully.

## FW24 safe conversion refusal matrix

`fixtures/fw24-conversion-refusal-matrix.json` is generated by
`cargo run --locked --release --example fw24_conversion_refusal_matrix` using
synthetic open fixtures. It directly executes public
`BoundSource::for_project/live_midi` where available and labels CLI-only policy
rows as static source inspection.

Mixed audio plus synth refuses before any move/render with `Convert only
editable synth clips on a dedicated track`. Unrelated unknown vendor fields on
clips/tracks do not themselves refuse structural conversion or patch binding and
must be preserved. Unknown fields inside a pattern can pass only this narrow
structural mirror; real compilation/preflight may still reject them. Unknown
`org.rizzdaw.forge-*` fields refuse as `Unresolved Forge inputs`.

A same-ID but nonidentical track snapshot refuses exact public live-MIDI binding
with `Stale Forge MIDI track or clock`. Disabled valid patches still bind because
`BoundSource::for_project` does not inspect `enabled`; static CLI policy rows
show no live Patch for disabled MIDI, `Disabled Forge slot` through the processor
factory, and `Select an enabled Forge instrument` for patch edits.

Multiple editable synth clips are valid structural candidates from1 through256;
0 or257+ refuse with `Expected 1–256 instrument clips`. A structural candidate
is never permission to write media or mutate the document.

## FW25 patch identity and MIDI-only draft rebase evidence

`fixtures/fw25-patch-identity-rebase.json` is generated by
`cargo run --locked --release --example fw25_patch_identity_rebase` using a
synthetic MIDI-pattern document, real `rizz-core` edit/undo commands and real
`rizz-vm::forge::editor::SlotEditor` validation.

Moving the MIDI clip by960 ticks changes the document but preserves the native
slot device ID and exact patch bytes. The old editor correctly fails at host
revision11 with `Forge editor target revision is stale`. If a host incorrectly
reuses revision10, validation succeeds because `SlotEditor` deliberately scopes
itself to exact track/slot/patch identity and does not inspect MIDI clips. There
is currently no draft rebase API; exact patch preservation is only a host rebase
precondition, not permission to ignore revision advancement.

Undo of the move restores a bit-identical document and patch in this synthetic
case, but revision generation remains host-owned. A same-device-ID patch
replacement is a real instrument edit: even at the original revision it fails
exactly `Forge instrument patch changed outside the editor`, and reopening sees
a different opening patch. Attempting replacement with a different device ID is
refused atomically with `native instrument edit must retain device id ...`.

## FW26 Studio ENV1 compact bend/retrigger oracle comparison

`fixtures/fw26-studio-env1-compact-comparison.json` is generated by
`cargo run --locked --release --example fw26_studio_env1_compact_comparison`.
It directly executes canonical `ScalarControl` behavior and compares it with
the exact numeric transform chain used by existing Studio `Knob` code:
canonical normalized f64 → f32 knob position → f32 step arithmetic → clamp →
`Gesture::SetPosition(f64::from(f32))`.

For all three ENV1 bend keys, the first coarse step already differs in wire
bits: canonical0.51 versus Studio0.5099999904632568, maximum absolute difference
9.536743172944284e-9. Ten coarse steps end at canonical0.6000000000000001 versus
Studio0.5999999046325684. Typed input also differs (for example attack/release
typed20: canonical0.6 versus Studio0.6000000238418579). Reset after three steps
returns exactly0.5 in both paths. This is input/presentation precision drift,
not evidence of audible DSP error.

ENV1 retrigger final direct choice values match (`legato`), but the actual
Studio ComboBox branch lacks canonical keyboard stepping, reset input and local
cancellation transactions. Layout drift is explicit: canonical ENV tiers use an
env-specific560 breakpoint, while Studio's Mod page uses page-wide1080 column
selection plus horizontal wrapping with no env-specific tier measurement.

## FW27 Studio oscillator phase/sync oracle comparison

`fixtures/fw27-studio-osc-phase-sync-comparison.json` is generated by
`cargo run --locked --release --example fw27_studio_osc_phase_sync_comparison`.
It combines direct canonical DSP oracle measurements with the exact Studio
oscillator transform: `d.plain(oscN.pos)` cast to f32, `frames.samples(x)`,
and an 84-point-high static plot.

At canonical normalized-cycle timebase, unwarped `pos0` actual output matches
the preview closely but not bitwise (2026/2048 equal, max error5.960464477539063e-8).
`sync amount0.5` is completely uncorrelated with the static preview (0 bit-equal,
max error1.9855128526687622), while `sync amount0` is bit-identical to unwarped
output (2048/2048). `random0.5` has 0 bit-equal samples and max error0.8520787954330444
versus unwarped output; unison4/detune50 has max error0.004853427410125732
versus the static preview.

Continuous `osc1.pos`, `osc1.warp.amount`, `osc1.random` and `osc1.detune`
show the same Studio f32 wire quantization class as ENV bend keys. Typed
0.625/0.5/50-cent inputs happen to be exactly representable in the measured
cases and therefore remain bit-equal. Actual Studio `warp.mode`/`table`
ComboBoxes and the integer unison slider write valid direct values but do not
provide canonical scalar keyboard-step/reset/local-cancel transactions. The
preview is morph-position-only and ignores warp, random phase, seed, unison,
detune, curve, spread, blend, level, pitch/timebase and oscillator phase
relations. Sync is self-warp read-phase multiplication, not oscillator-to-
oscillator slave sync.

## FW28 keyboard paging and matrix descriptor bounds

`fixtures/fw28-keyboard-paging-descriptor-bounds.json` is generated by
`cargo run --locked --release --example fw28_keyboard_paging_descriptor_bounds`.
It directly exercises canonical matrix section construction and descriptor/control
availability for empty, sparse and full modulation routes1–16.

All `matrix.1.depth` through `matrix.16.depth` descriptors exist with physical
range-1..1, default0 and unit `r`, but no `ScalarControl` binds while the route
is absent; `set_plain` is rejected with `Choose a populated matrix slot for depth`.
Canonical empty state therefore has zero dead keyboard/focus stops and only
Add route at focus order1. Sparse slots1/16 are compacted: slot16 immediately
follows slot1 as focus orders6–10 rather than orders76–80. A full matrix emits
rows1–16 with contiguous row-major focus orders1–80 and no Add route.

Actual Studio matrix code likewise iterates only `d.routes()` and never
instantiates empty slots, but leaves exact focus traversal to egui instead of
publishing canonical focus indices. Neither canonical nor Studio implements
PageUp/PageDown paging across empty route slots. Occupied depth rows report
physical0, normalized0.5, coarse keyboard step0.01 and fine step0.001; source
choices22, via choices23 including None, destination choices7 in this fixture.

## FW29 Gold Finch automation-like serialization roundtrip

`fixtures/fw29-gold-finch-automation-serialization.json` is generated by
`cargo run --locked --release --example fw29_gold_finch_automation_serialization`.
It directly exercises factory expansion, canonical chooser selection, scalar
automation-like edits, deterministic serialization and reconstruction.

Gold Finch is a Lead/folk/flute factory preset and intentionally has no
Wobble/Bass performance mappings. Browser selection by query `gold finch`
chooses it, clears query/cursor, and produces a patch byte-for-byte equal to
the canonical serialized factory patch. Choosing it into an empty opening
draft is correctly `Gold Finch · Factory · Local changes` because replacement
has not yet been published.

Automation-like repeated scalar state edits collapse to final patch state:
`osc1.pos`0.625 then0.75 serializes only0.75; `filter1.cutoff`800Hz serializes
normalized wire0.5340199971093208 and remains `filter1.cutoff` as last touched.
`serde_json::to_string` is stable across repeated serialization, reparsing
round-trips exactly, and reconstructing a draft accepts the request body with
patch equality. The edited unsaved draft is `Gold Finch · Modified · Local
changes`; reconstructed saved state is `Gold Finch · Modified · Saved patch`.
No host automation lane/document/audio publication was executed.

## FW30 Gold Finch stock display-label roundtrip

`fixtures/fw30-gold-finch-display-label-roundtrip.json` is generated by
`cargo run --locked --release --example fw30_gold_finch_display_label_roundtrip`.
It directly exercises stock-label preservation through factory expansion,
chooser selection, JSON serialization, browser cursor restoration and edited
request round-trips.

Unmodified stock Gold Finch round-trips exactly: serialized output is stable,
reparsing equals the patch, and reconstructed status remains `Gold Finch ·
Factory · Saved patch`. Scoped browser query `bank:"Lead" flute` matches it,
cursor restoration finds index0, and clear-query restores selection cursor0.
Chooser selection does not rewrite the `Gold Finch` label.

A real label drift is isolated: a draft constructed directly from the saved
stock patch and then edited shows `Gold Finch · Modified · Local changes`
locally, but its `Draft::request` omits `preset` because no preset object was
selected in that session. Reconstructing that request yields `Custom patch ·
Custom · Saved patch`; the stock display label is lost even though the sound
started as Gold Finch. This does not affect chooser-selected presets, whose
request retains the label as shown in FW29.

Boundary probes: missing label falls back to `Custom patch`; unknown non-empty
string labels are preserved as custom display names; empty string is accepted
and displays empty; numeric/null labels reject as `Expected Forge v1`.

## FW31 cache churn display bounds

`fixtures/fw31-cache-churn-display-bounds.json` is generated by
`cargo run --locked --release --example fw31_cache_churn_display_bounds`. It
uses canonical `EnvelopeShape`, `Response` and `Frames` builders in a structural
mirror of Studio cache predicates at a 1280×720 Studio-size fixture. Counts are
exact cache oracle data, not timing claims.

Currently displayed ENV1 edited once per displayed frame for120 frames plus60
static frames:181 accesses,121 builds (initial + every edit),60 hits; inactive
ENV2/ENV3 have zero accesses/builds/hits. When ENV1 is edited120 times while
ENV2 is displayed, ENV1 does zero cache work; redisplay collapses all120 edits
into one catchup build, followed by60 static hits. ENV2 has one build and120
hits.

With both filters displayed, filter1 cutoff edits produce181 accesses/121
builds/60 hits while unedited filter2 has181 accesses/1 build/180 hits. For
oscillator frames, morph-position edits do not rebuild `Frames`: osc1 has181
accesses/1 build/180 hits, and osc2 one initial build only. Inactive pages have
zero frame-cache accesses or builds. Actual Studio worker-frame startup may
show “Preparing table”; the measurement models completed steady-state cache.

## FW32 real drift repro consolidation

`fixtures/fw32-real-drift-repro-consolidation.json` is generated by
`cargo run --locked --release --example fw32_real_drift_repro_consolidation`.
It freshly regenerates the smallest executable repros and integration-ready
assertions for Astra rather than copying prior fixture claims.

Executable repros:
1. `DRIFT-METADATA-STOCK-LABEL-LOSS` — direct saved-stock Gold Finch patch,
edit `osc1.pos` to0.75, read `Draft::request`: local name is Gold Finch but
request omits `preset`; reconstruction becomes Custom patch. Expected
integration data says both should remain Gold Finch. This is the smallest
concrete metadata/state integration defect.
2. `DRIFT-F32-STEP-ENV1-ATTACK-CURVE` — one canonical coarse step writes0.51;
the Studio f32 knob chain writes0.5099999904632568.
3. `DRIFT-F32-STEP-OSC1-POS` — one canonical coarse step writes0.01; Studio
writes0.009999999776482582.
4. `DRIFT-VISUAL-SYNC-STATIC-PREVIEW` — Basic pos0 sync amount0.5 actual DSP
has0/2048 bit-equal samples versus the morph-only static preview and differs
at sample0. This is a visualization fidelity boundary, not a DSP defect.

Structural capability repros cover missing retrigger/unison canonical keyboard,
reset, type or cancellation transaction semantics while noting direct legal
values still validate. The fixture explicitly does not classify matrix implicit
focus ordering, ENV layout-tier mismatch, bounded lazy cache catchup or tiny
unwarped preview interpolation error as proven product drift.

## FW33–34 stock-label preservation

`fixtures/fw33-stock-label-preservation.json` and
`fixtures/fw34-stock-label-save-reopen.json` are generated by the matching
examples. They use actual canonical `SlotEditor`/`Draft` native-slot behavior
at Studio consumer pin `6e060c47522d7256beadd22bcf2902cd1a1f2d08` while Studio
remains read-only.

The reusable isolated consumer-side reference helper is
`decide_request_preset_token` in `src/lib.rs`: keep an explicit request token
created by preset selection, otherwise restore the exact opening patch token,
and never infer identity from user-controlled track titles. It is integration
reference code only; it is not joined to Studio.

FW33 separates displayed behavior from the real drift: a direct saved-stock
Gold Finch edit still displays Gold Finch locally, but the actual Apply request
omits `preset` and reopens as Custom patch. Correcting the request preserves
Gold Finch. Selecting a factory preset already emits the token and needs no
correction. A user-renamed track, even one renamed exactly `Gold Finch`, does
not mint factory identity for a custom patch.

FW34 serializes exact native-slot `patch_json` bodies and reopens them through
`SlotEditor` across two generations. The correction preserves Gold Finch across
save/reopen and track renames, intentional selection of Wobble 1/8T replaces
identity, custom patches without tokens remain custom, and valid custom labels
are preserved exactly without becoming factory metadata.

## FW35–36 canonical continuous step conversion

`fixtures/fw35-canonical-step-conversion.json` and
`fixtures/fw36-step-conversion-edges.json` are generated by the matching
examples. They compare canonical scalar execution with an exact structural
mirror of the current Studio continuous Knob path at read-only consumer pin
`6e060c47522d7256beadd22bcf2902cd1a1f2d08`.

The reusable isolated consumer-side reference helper is
`continuous_step_conversion` in `src/lib.rs`. It computes
`start + delta * normalized_step` once in f64, clamps once, and returns the
exact f64 `canonical_position` that a consumer must write. The f32 copy is
presentation-only for legacy knob geometry; writing it back is the FW32 drift
source. Direct typed, drag and automation input is outside the helper and is
not quantized to the step grid.

FW35 shows exact first-step equivalence for ENV1 attack curve and oscillator
position: helper, canonical `Gesture::Step` and same-position normalized
automation write all produce the same wire (0.51 and0.01 respectively), while
the current Studio f32 mirror writes nearby but different wire values. FW36
covers upper/lower end stops, repeated input at end stops, coarse/fine reverse
steps, automation equivalence on every row and arbitrary-precision non-grid
input. Reverse canonical steps restore exact grid-aligned starting wires.

## FW37–38 sync preview disclosure and invalidation keys

`fixtures/fw37-sync-preview-disclosure.json` and
`fixtures/fw38-sync-preview-invalidation-keys.json` are generated by the
matching examples. Studio remains read-only at consumer pin
`6e060c47522d7256beadd22bcf2902cd1a1f2d08`.

FW37 shows that the actual Studio `Frames` preview is a static table-cycle /
morph-position preview. Its recipe description does not disclose that
limitation. Sync amount0.5 canonical oscillator output has0/2048 bit-equal
samples against that static preview, while sync amount0 is bit-identical to
unwarped output. The isolated helper `oscillator_preview_disclosure` supplies
exact consumer-facing labels for static table cycles versus true seeded
time-varying oscillator history.

FW38 models deterministic invalidation keys. The current static preview key is
recipe identity only: morph position is live interpolation, while visibility
and retrigger are not represented. A future time-varying history key includes
recipe, warp mode and exact bit keys for shape/seed/timebase inputs. Visibility,
focus, pointer state, time cursor and retrigger count are excluded. Same-seed
retrigger and reveal hit cache; new seed or shape input rebuilds once. Seed
fields are zeroed when random phase is0 because canonical oscillator output is
then seed-independent.

## FW39–40 Rune capability comparison

`fixtures/fw39-rune-retrigger-capability.json` and
`fixtures/fw40-rune-unison-capability.json` are generated by the matching
examples. They execute canonical scalar behavior and inspect the real Rune
source through compile-time inclusion. Rune itself is read-only and its test
binary was not compiled in this lane; render evidence is the checked-in Rune
runtime-test geometry and assertions, not new screenshots.

FW39 retires part of the FW32 Studio ComboBox retrigger capability claim for
Rune: Rune uses canonical choice stepping for keyboard arrows, pointer
chevrons, wheel and host step paths, and its checked-in draft/session cancel
coverage restores retrigger edits. Concrete Rune gaps remain for per-choice
reset, exact choice-label type entry and per-control transaction cancellation;
the fixture gives minimal inputs for those gaps. The FW32 Studio egui defect is
unchanged.

FW40 retires the FW32 unison transaction claim as inapplicable to real Rune.
The generic Rune rotary lane includes `osc1.unison` in canonical focus order
and routes keyboard stepping, Delete reset, exact entry parsing, wheel,
host/accessibility step/set-value and drag commit/cancel through canonical
scalar conversion/`ScalarTransaction`. The checked-in Rune render assertions
use1100×900 expanded and520×900 compact probes: both expose the same caption
`5 lanes · vertical ±100 ct · horizontal stereo spread`; compact is full-width,
flush within1px and exactly52px high. The Studio egui gap remains scoped to
Studio only.

## FW41–42 high-DPI readout fit and keyboard reachability

`fixtures/fw41-high-dpi-narrow-readout-fit.json` and
`fixtures/fw42-keyboard-reset-compare-cancel.json` are generated by the
matching examples. They execute canonical descriptor/readout, scalar reset,
draft cancel and draft-compare behavior while inspecting Studio/Rune source
through compile-time inclusion. Neither Studio nor Rune was recompiled in this
lane.

FW41 is explicitly **UNMEASURED** for physical text fit. Canonical endpoint
readouts are exact: across394 descriptors the longest endpoint text is14
Unicode scalar values/UTF-8 bytes (`360.00 degrees`), and12 endpoint readouts
contain non-ASCII text. Existing Studio evidence proves logical-point widget
bounds at240/440px and high-DPI interaction at scales1/2; existing Rune
evidence proves chrome rectangles at scales1/1.25/1.5. Neither proves rendered
font width, clipping, ellipsis or physical-pixel fit of deep scalar readouts.
The fixture gives direct minimal measurement inputs rather than claiming a
product defect.

FW42 is partially measured. Canonical reset and draft cancel execute exactly,
and the canonical `DraftCompare` vector report passes: clean compare is
rejected, dirty compare enters, loaded-patch preview is exact, patch/edit
revision survive entry and restore, newer edits exit compare, cross-target use
rejects, and route/rate-pattern topology is counted. Studio has checked-in
Home/Delete scalar-reset evidence and calls `draft.cancel()` from Cancel, but
keyboard activation of Studio Cancel is unmeasured and no compare surface
exists in the inspected implementation. Rune maps dock Enter/Delete directly
to press/reset and has checked-in keyboard reset/cancel/apply evidence;
compare/restore are dock buttons, but explicit runtime navigation to compare
plus Enter is unmeasured. These gaps are measurement/consumer-work boundaries,
not newly proven runtime failures.

## FW43–44 compact physical formatting helpers

`compact_time_format` and `compact_frequency_format` in `src/lib.rs` are small
control/UI-thread reference helpers returning `CompactPhysicalText`:
compact visual text, exact shortest-round-trip accessible text, units,
fallback state and an explicit precision budget. They allocate strings and are not audio-thread
utilities. `bipolar_ratio_format` returns signed compact percent plus exact
ratio/percent accessibility forms. Out-of-domain finite values are preserved
with their unit and marked fallback rather than clamped or exposed as bare
normalized positions.

`fixtures/fw43-compact-physical-time.json` and
`fixtures/fw44-compact-frequency-bipolar-ratio.json` are descriptor-driven
examples generated by the matching examples at read-only Studio pin
`875754ee96447c7c7c05dc4c56e8f983c33d70ea`.

FW43 time budget: below1s rounds to0.1ms,1..10s to0.01s,10..=120s to0.1s,
with compact text at most8 Unicode scalar values. Finite values outside the
compact time domain remain exact in seconds. Direct Rune call site:
`experimental/rune/src/studio/forge/controls.rs` function `tile`, the
`forge-readout-{key}` construction at the canonical `readout(d, &value)` line.

FW44 frequency budget:0.01Hz below1kHz,0.001kHz below10kHz and0.01kHz at or
above10kHz, with compact text at most9 Unicode scalar values. Bipolar ratio
uses signed0.1% compact text and signed0.001 ratio text inside ±1, with exact
unrounded ratio/percent accessibility. Direct Rune call sites:
`controls.rs` function `tile` for frequency descriptors and
`matrix.rs` `DepthLane::view` for the inline `{:+.1}%` depth readout.

Canonical `readout` and Rune matrix depth already have partial compact
formatting, but neither exposes this shared budget/exact-accessibility/fallback
contract. The helpers do not change parsing, DSP, Studio or Rune.

## FW45–46 modulation depth and clamped-span units

`modulation_depth_endpoints`, `modulation_route_depth_state` and
`clamped_modulation_span` are control/UI-thread conversion helpers for matrix
presentation. They convert static normalized route coefficients and the
canonical clamped modulation-travel hull into destination physical units. They
are not live modulation playback, automation output or audio-thread streams.
Log destinations intentionally expose asymmetric upward/downward physical spans;
zero-depth routes remain routed and are distinct from absent/disabled routes.

`fixtures/fw45-modulation-depth-descriptor-units.json` uses canonical route
feedback for filter cutoff (log Hz) and oscillator position (linear ratio),
including an overridden depth and a zero-depth constant route. Direct Rune call
site: `experimental/rune/src/studio/forge/matrix.rs` `Row::depth`, the signed
percent depth lane at `forge-matrix-{slot}-depth`.

`fixtures/fw46-clamped-modulation-span-units.json` uses canonical
`Draft::modulation_travel` for the same patch, demonstrating a cutoff span
clamped at20kHz, a zero-width but routed oscillator-position span and a
no-route disabled state. Direct Rune call site:
`experimental/rune/src/studio/forge/controls.rs` `knob`, the existing
`Modulated by …` accessibility/help copy. Canonical normalized travel remains
owned by rizz-vm; these helpers do not change parsing, DSP, Studio or Rune.

## FW47–48 envelope time and retrigger cues

`tempo_time_label` is a control/UI-thread tempo-reference conversion helper.
It always preserves exact free-running seconds in accessibility copy and uses
a musical division as compact text only when the time matches that division
within the caller's explicit tolerance. Otherwise compact text remains free
time and accessible text names the nearest division plus signed error. The
caller supplies canonical division durations, so the helper does not duplicate
or redefine the sync table. Forge ENV times remain free-running patch seconds;
this label does not imply a tempo-sync mode or quantize writes.

`fixtures/fw47-env-tempo-free-time-labels.json` uses canonical ENV1 attack,
decay and release values at120 and140 BPM. Direct Rune call site:
`experimental/rune/src/studio/forge/adsr.rs` `view` lane closure, which mounts
`forge-tile-{key}` scalar tiles for the ADSR controls.

FW48 is a documented existing implementation rather than a new helper:
canonical `rizz-vm` `envelope_adsr_view` already derives `retrigger_text` and
`accessibility_status` from the actual `envN.retrigger` patch mode for restart,
legato and reset-to-zero. `fixtures/fw48-retrigger-mode-cue.json` verifies the
actual mode-driven copy. Direct Rune call site:
`experimental/rune/src/studio/forge/adsr.rs` `view`, which already exposes
`view.retrigger_text`; consumers should preserve that canonical copy rather
than inventing parallel wording. No parsing, DSP, Studio or Rune mutation.

## FW49–50 unison and phase/sync explanatory readouts

`unison_spread_summary` consumes canonical per-lane detune/pan values and
returns compact plus accessible aggregate summaries. It keeps pitch detune in
cents distinct from stereo spread, handles single-lane and zero-detune states
explicitly, and does not duplicate oscillator curve/blend/DSP laws. Text rounds
cents to0.01ct and stereo to whole percent while exact numeric fields remain
available. `fixtures/fw49-unison-spread-cents-summary.json` uses canonical
rizz-vm oscillator stack lanes. Direct Rune call site:
`experimental/rune/src/studio/forge/osection.rs` `stack_display`,
`forge-osc{n}-stack`.

`warp_phase_explanation` returns textual phase-warp/sync copy without creating
or claiming an animated waveform. Sync and sync-aa expose the exact self-warp
phase-read multiplier `1 + 7 × amount`; amount zero remains identity. The copy
explicitly preserves static table-cycle disclosure and omissions (warp phase,
seeded random phase, unison/detune, voice history).
`fixtures/fw50-phase-sync-explanatory-readout.json` uses canonical warp mode
and amount patch values. Direct Rune call site:
`experimental/rune/src/studio/forge/osection.rs` `waveform_strip`,
`forge-osc{n}-waveform`. No parsing, DSP, Studio or Rune mutation.

## FW51–52 preset-name provenance and patch comparison summaries

`preset_display_name_provenance` classifies whether a displayed sound name is an
exact factory alias, user display-name metadata, a case-only factory lookalike,
or generated `Custom patch` fallback. It separately exposes whether the name
came from the selected library object, durable patch preset token or host
label. Exact factory aliases remain display metadata only: they do not prove
that the sound is unmodified; canonical `FactoryModification` remains the
sound-identity comparison. Direct Rune call site:
`experimental/rune/src/studio/forge/playable.rs` title expression
`text(identity.clone())`, key `forge-play-title`.
`fixtures/fw51-preset-display-name-provenance.json` uses the canonical factory
catalog and real `Draft` name behavior.

`patch_comparison_summary` is a reusable presentation adapter for canonical
descriptor-aware patch-difference results across loaded-draft, preset-selection
and undo/redo snapshots. It does not reparse patches or duplicate canonical
`DraftCompare` calculation; hosts supply exact counts and bounded detail rows in
descriptor units, while omitted scalar rows remain explicit.
`fixtures/fw52-patch-comparison-summary.json` uses real canonical
`DraftCompareView` output for a factory preset switch and undo-style snapshots.
Direct Rune call site: `experimental/rune/src/studio/forge/editor.rs`
`compare_surface`, key `forge-compare-surface`. No persistence, undo execution,
audio rendering, Studio or Rune mutation.

## FW43–52 fallback enum and automation-lock copy

`enum_choice_label_fallback` labels exact canonical enum values verbatim while
unknown stored values remain explicit unknown data; it never substitutes a
nearest canonical label. `automation_lock_explanation` turns host-supplied
automation edit-lock state into compact/accessibility copy and supplies an
explicit fallback reason when the host cannot explain a lock. Neither helper
changes enum acceptance, host automation policy or edit locking behavior.
`fixtures/fw-fallback-enum-automation-lock.json` gives descriptor-adjacent
examples. Direct Rune integration point:
`experimental/rune/src/studio/forge/controls.rs` `knob`, key pattern
`forge-deep-{key}`. No Studio/Rune mutation.

## FW53–54 comparison section grouping and changed-control navigation

`group_changed_parameters_by_section` projects descriptor-keyed comparison
changes into exact host-visible editor sections using caller-supplied section
identity and ordered canonical descriptor keys. Unknown or duplicate keys are
errors rather than silently dropped differences. `navigate_changed_control`
provides deterministic wrapped next/previous navigation over the flattened
changed-control order; empty/missing selections resolve predictably to first or
last. The example `fw53_54_changed_control_sections` uses real canonical
`ControlSection` titles/captions, descriptor keys and `DraftCompareView` output
from a Gold Finch → Wobble preset comparison, plus the visible Matrix depth
slots in slot order. It is stdout evidence only, not a new fixture bundle.
Direct Rune join site: `experimental/rune/src/studio/forge/editor.rs`
`compare_surface`, key pattern `forge-compare-row-{key}`. No browser UI, patch
parsing duplication or Rune mutation.

## FW55–56 before/after comparison readout fitting

`continuous_comparison_readout` fits compact before→after rows with one shared,
truthfully scaled unit within a physical family (seconds, hertz or a plain
custom descriptor unit). It chooses the shortest candidate under a 32-scalar
presentation budget, increasing decimal precision only enough that distinct
continuous values remain distinct. Exact accessible text preserves shortest-
round-trip scaled values plus the exact base-unit delta, so tiny deltas are not
hidden even when compact text is rounded. `enumerated_comparison_readout` keeps
exact choice labels without inventing numeric units or interpolation.
Nonfinite values and empty/multiline enum labels are rejected for preflight.
The stdout example `fw55_56_comparison_readout_fit` uses real descriptor values
for filter cutoff, envelope decay, a tiny oscillator-position delta and a table
choice change. Direct Rune join site:
`experimental/rune/src/studio/forge/editor.rs` `compare_surface`, key pattern
`forge-compare-row-{key}`. No stored-value rounding, fixture bundle or Rune
mutation.

## FW57–58 selection persistence and modulation-route comparison

`comparison_selection_state` resolves a stored parameter/descriptor ID against
the current comparison grouping without moving it. When undo reduces the diff
to zero, the selected ID remains latent and explicitly retained; if the same
difference reappears, the same ID becomes active again. It never jumps to
another parameter as a side effect of the diff disappearing.

`compare_modulation_route` compares optional before/after route topology in one
matrix slot while keeping connection, effective mute, depth, polarity and depth
override dimensions independent. Zero depth is called effective mute honestly:
canonical Forge route topology has no separate mute wire in this input. Added
or removed connections remain connection changes rather than being mislabeled
as polarity changes. The stdout example
`fw57_58_selection_route_comparison` uses real factory routes and canonical
`Draft` route mutation APIs for depth, polarity, zero-depth, destination and
removal cases. Direct Rune join site:
`experimental/rune/src/studio/forge/editor.rs` `compare_surface`, key pattern
`forge-compare-row-{key}`. No host undo execution, live modulation/audio claim,
fixture bundle or Rune mutation.

## FW59–60 inactive-path distinction and comparison presentation

`oscillator_control_activity` and `filter_control_activity` classify changed
controls using only real static enable rules. Oscillator non-level controls are
active when static effective level is nonzero, inactive when it is zero and
external level modulation is known absent, and unknown when a route or unknown
host automation can reactivate the silent oscillator. `oscN.level` itself is
always active-path relevant because it is the enable/mix control. Filter
non-mode controls are inactive only for canonical `mode=off`; `mode` itself is
active-path relevant because it is the enable control. Invalid levels or
unrecognized modes yield `unknown activity` rather than false certainty.

`annotate_comparison_change_activity` preserves the exact before/after values
and adds bounded compact plus precise accessible badges. The stdout example
`fw59_60_active_path_activity` uses real Gold Finch defaults and a real
canonical matrix route to `osc2.level` to demonstrate active, inactive,
enable-control and unknown rows. Direct Rune join site remains
`experimental/rune/src/studio/forge/editor.rs` `compare_surface`, key pattern
`forge-compare-row-{key}`. No live-audio/audition claim, fixture bundle or
Rune mutation.

## FW61 user-preset missing-metadata provenance

`user_preset_load_provenance` maps a user-library load to explicit provenance
without factory promotion. Priority is selected user-library name, embedded
patch token, host display-only identity, then an explicit `Unnamed user preset`
missing-metadata fallback. Exact factory-looking embedded tokens are reported
as user-patch metadata only (`factoryProvenance` remains false); case-only
similarity is disclosed as such and never exact factory identity. The stdout
example `fw61_user_preset_provenance` uses real Gold Finch patch metadata and
all 128 canonical factory names. Direct Rune join site remains
`experimental/rune/src/studio/forge/editor.rs` `compare_surface`, key pattern
`forge-compare-row-{key}`. No preset selection execution, audio/audition
claim, fixture bundle or Rune mutation.

## FW62 end-to-end consumable comparison projection

`build_comparison_projection` combines FW53–FW61 projections into one bounded
Studio-consumable model. It accepts control-thread inputs already derived from
real Draft and ParamBlock-compatible state: canonical changed rows, visible
section order, optional activity classifications, route rows, user-preset
provenance, selection and a row cap. Output rows carry exact section identity,
stable flattened ordering, readout keys, activity badges and before/after text;
routes are sorted by slot. `STUDIO_COMPARE_SURFACE_JOIN_SITE` names the exact
join site: `experimental/rune/src/studio/forge/editor.rs::compare_surface`,
key pattern `forge-compare-row-{key}`.

The projection hard-bounds input/output rows at 512 and rejects overlong text
(512 Unicode scalar values) rather than emitting unbounded UI state. Rows over
the caller cap are omitted only after deterministic ordering and counted in
`omitted_row_count`; activity rows for non-changed keys reject instead of
silently drifting. The stdout example
`fw62_end_to_end_comparison_projection` uses a real Gold Finch Draft, canonical
`DraftCompare` rows, atomic `ParamBlock` values, FW55/56 cutoff readout
fitting, real route mutation, active/inactive classification and missing
user-preset provenance. It does not mutate drafts after projection, inspect
live audio, create fixtures, edit Rune/Studio or claim audition.

## FW53–62 fallback cancellation/preflight evidence

The fallback example `fw53_62_fallbacks` deliberately reuses canonical
implementations instead of duplicating them. `Draft::cancel` restores the
current draft from the applied reference; after cancellation, canonical
`DraftCompare` reports zero scalar/route/rate-pattern/preset differences and
cannot re-enter compare, while FW57 selection remains latent by parameter ID.
Canonical `Draft::set_plain` validates nonfinite/out-of-range input before
mutation: patch bytes and edit revision remain unchanged. FW55 readout rejects
nonfinite presentation input and FW59 exposes out-of-range activity as unknown
rather than false certainty. One canonical wording limitation is preserved for
Astra: after cancellation the detailed status can say
`representation-only local change` even though accessibility correctly says
`No local Forge patch changes to compare`; the visual lane does not edit Studio
or canonical compare text. Direct Rune join remains
`experimental/rune/src/studio/forge/editor.rs` `compare_surface`. No host undo,
audio/audition claim, fixture bundle or Rune mutation.

## FW63–64 factory/live-draft comparison adapter

`compare_factory_patch_to_draft(factory_name, draft, max_rows)` is the callable
Studio adapter for FW63/64. It expands the named factory preset canonically,
requires that expansion to be the draft's exact loaded reference, and returns a
bounded ordered set of true differences. Scalar rows use canonical
`DESCRIPTORS` and `ScalarControl` readouts (including original values); route
rows use exact slot/source/via/destination/depth summaries; rate-pattern and
preset identity changes are represented after scalar and route rows. Ordering
is stable descriptor order → matrix slot order → canonical rate-pattern order →
preset identity, with a hard maximum of 64 rows and counted caller-cap
omissions. A missing factory, wrong loaded reference or invalid cap returns a
typed error and never mutates the live draft.

The crate's existing local `rizz-dsp`/`rizz-vm` path dependencies moved from
dev-only to normal dependencies so the adapter is actually callable by Rust
consumers; there is no workspace-root dependency edit and no duplicated
descriptor table. Stdout example `fw63_64_factory_draft_comparison` uses real
Gold Finch selection, three scalar edits and one canonical route mutation.
Direct Studio join remains read-only pin `debfe99ba9591aed14dbd84bd218b80e4f99baa6`:
`experimental/rune/src/studio/forge/editor.rs::compare_surface` line544, key
pattern `forge-compare-row-{key}`. No apply/cancel/audition execution, DSP
change, fixture bundle or Rune mutation.

## FW65–66 changed-control navigator reveal

`project_changed_control_reveal(grouping, current_key, delta)` reuses the FW54
navigator and projects the selected changed control into authoritative Studio
identities. Ordinary canonical descriptors target the Sound page with exact
`forge-deep-{key}` focus/scroll keys. Matrix structural rows (`matrix.N`)
target `forge-tab-Matrix`, scroll `forge-matrix-row-N` and focus the row's
authoritative destination control `forge-matrix-N-dest`; depth overrides
(`matrix.N.depth`) focus `forge-matrix-N-depth`. Unknown matrix slots or
noncanonical descriptors reject instead of guessing.

Every reveal also resolves the same parameter ID as a baseline selection, so
compare restore leaves it usable; FW57's zero-diff latent state remains
available when restoration removes all differences. Stdout example
`fw65_66_changed_control_reveal` uses the real FW63/64 Gold Finch comparison
and reaches `matrix.1` deterministically. Studio `debfe99ba9591aed14dbd84bd218b80e4f99baa6` read-only evidence: `choose_page` line31,
`compare_surface` line544, matrix row/depth/destination key patterns. Studio
still owns focus, scrolling, input routing and mutation; no fixture bundle or
Rune edit.

## FW67–68 keyboard reversible A/B audition state

`ForgeAbAudition` is a control-state-only model for held-key temporary A/B
audition. `press(ForgeAuditionBaseline,key_id)` temporarily inspects either the
`AppliedReference` or `SavedPreset`; `CurrentDraft` is always the default and
return subject. It never renders audio, mutates the draft, applies a patch or
claims output quality. Key release and blur cancel the held generation exactly
once. Starting another held audition cancels the old generation first, while
draft/reference/preset replacement expose distinct deterministic cancellation
methods. Monotone generations make repeated release/blur calls no-ops.

Stdout example `fw67_68_keyboard_ab_audition` uses a real Gold Finch Draft and
shows edited current-draft bytes differing from the applied/preset reference
while preserving the three identities even when applied and saved bytes are
equal. Studio `debfe99ba9591aed14dbd84bd218b80e4f99baa6` read-only evidence:
existing `forge-audition` control at editor line763 is the settled current-draft
speculative loop. The helper only models keyboard state; Studio retains key
routing, blur detection, render lifecycle, output stream and mutations.

## FW69–70 descriptor-valid per-control restore and lock explanations

`restore_original_control(draft,key)` restores one canonical descriptor control
from the draft's original patch through canonical `Draft::value` plus validating
`Draft::set`; unknown keys fail closed. A semantic change bumps revision once,
leaves other edits untouched, and a repeated restore is a revision-stable no-op.
Because public `Draft` has no per-key omission-removal operation, restoring a
control whose original wire key was omitted can leave disclosed
`representation_residue` even though the descriptor value matches exactly.
That is a capability limitation for Astra/Interface, not hidden by the helper.

`explain_control_restore_lock(draft,key,editor_writable,automation_track_locked)`
coordinates Rune-visible lock copy without mutating. Cohesive voice lanes that
canonical `voice_section_view` marks inactive refuse restore before mutation,
matching pinned Rune's inspectable-but-inert contract (`vsection.rs` line45 at
Studio `debfe99ba9591aed14dbd84bd218b80e4f99baa6`). Mixer automation track lock
copy is explanatory only (`automation/mix.rs` line172): pinned Studio has no
canonical per-control Forge automation lock, so the helper does not invent one.
Editor busy/source-change wording uses pinned `editor.rs` line191 semantics.

Stdout example `fw69_70_per_control_restore` uses a real Gold Finch Draft:
`filter1.cutoff` restores exactly, omitted-key `osc2.pos` restores semantically
with residue disclosed, `osc1.pos` remains edited, inactive `glide.trigger`
refuses without mutation, and unknown controls reject. No fixture bundle,
Studio mutation, undo/document publication or audio claim.

## FW71–72 shared scalar identity and integration example

`HOSTED_SCALAR_IDENTITIES` is a verification mirror for the seven stable
append-only VST3 scalar IDs documented by plugin PR #6 at `58928671`; it is not
a descriptor or conversion table. `hosted_scalar_identity(key)` checks the
matching canonical `ROTARY_HOST_BACKED_KEYS` index and descriptor presence, so
shared-key drift fails visibly. `hosted_scalar_value_identity(draft,key)` then
reads normalized/physical values and readout through canonical
`ScalarControl`/`Draft`. Studio identity is exact `forge-deep-{key}`; shared
engine/ParamBlock-compatible identity is `forge.{key}`.

Stdout example `fw71_72_parameter_identity_integration` performs the required
integration sequence with real canonical APIs: actual Gold Finch
`Draft::select`, three audible active-path edits (`filter1.cutoff`, `osc1.pos`,
`osc1.level`), ordered comparison, reveal into `forge-deep-osc1.pos`,
per-control draft restore, then full canonical cancel. After cancel all three
physical values match original, the draft is clean and compare does not
re-enter. Plugin numeric IDs verified are `0x46470001`, `0x46470003` and
`0x46470005`; matrix depth correctly has no hosted scalar identity. Evidence is
control-thread identity/conversion only: no live host automation, audio-render,
fixture bundle, Studio mutation or DSP claim.

## FW63–72 fallbacks

`forge_stable_source_identity(target)` uses canonical stable save/load
`TrackId`/`DeviceId` and deliberately excludes `Target.revision`, which is a
document-generation guard rather than source identity.
`compare_ambiguous_user_names_by_source` therefore distinguishes two identical
user-visible names by stable source identity and explicitly reports when both
rows resolve to the same source. Display names remain presentation metadata and
never decide comparison identity by themselves.

The unavailable-factory fallback is already fail-closed in the FW63/64 adapter:
`compare_factory_patch_to_draft("Missing Factory",…)` returns typed
`UnknownFactory` before comparison. Stdout example `fw63_72_fallbacks` verifies
the edited live Draft patch bytes and edit revision are unchanged and the
`filter1.cutoff`/`osc1.pos` edits remain available. No fixture bundle, Studio
mutation or audio claim.

## FW73–74 original expressive patch data

`expressive-patches/` contains three original, self-contained Forge v1 user
patch JSON files built through canonical Draft choice/scalar/route APIs and
validated with `custom_preset_from_draft`; the immutable factory bank is not
modified. `Velvet Anchor Bass` is a legato playable bass using velocity and a
note-synced triangle into filter cutoff plus velocity into oscillator level.
`Glass Velocity Keys` uses velocity into cutoff/chime level, key tracking and
an env2 transient. `Slow Horizon Pad` uses wide unison tables with transport
LFOs and a slow envelope evolving cutoff/table position.

Run `cargo run --locked --release --example fw73_74_expressive_patch_designs`
to validate deterministic data and Draft acceptance. Setting
`WRITE_EXPRESSIVE_PATCHES=1` regenerates the same text files from the canonical
construction example. These are text preset data only: no assets, DSP changes,
factory mutation, publication or listening claims.

## FW75–76 importable user patch identity and editor round-trip

The three `expressive-patches/*.patch.json` files are native self-contained
Forge v1 patch JSON data. The minimal supported consumer path proven here is:
parse patch JSON, validate/capture it with canonical
`custom_preset_from_draft`, have the host insert the resulting patch into an
enabled `NativeInstrumentSlot.patch_json`, then open the existing
`rizz_vm::forge::editor::SlotEditor` binding used by the independent Forge
editor harness. No new import contract or factory-bank mutation is added.

`cargo run --locked --release --example fw75_76_importable_editor_round_trip`
shows all three names round-trip with exact semantic and compact-byte patch
identity, clean Apply state, duplicate-library conflict detection, no factory
conflict, and stable track/slot/revision editor identity. Host insertion,
persistence and undo remain consumer-owned.

## FW77–78 real-render gesture evidence and hosted defaults comparison

`cargo run --locked --release --example fw77_78_render_gesture_evidence` renders
all three expressive patches through canonical `RecipeBanks::bind`,
`ForgeNode::prepare` and `CompiledNote` input at 48 kHz/120 BPM. For each patch
it compares the same held note at velocities 32/80/127, then measures release
tail energy after a one-second held reference note. The committed evidence
shows finite bounded output (peak ≤ unity in these reference gestures), clear
velocity-dependent RMS/brightness differences, and patch-appropriate release
tails: short bass, medium keys and long evolving pad. These are offline numeric
measurements only, not listening or acoustic-quality claims.

The same example compares the seven documented hosted scalar defaults
(`filter1.cutoff`, `filter2.cutoff`, `osc1.pos`, `osc2.pos`, `osc1.level`,
`osc2.level`, `glide.time`) between the standalone Studio canonical Draft
fallback path and the VST3 hosted scalar identity path. Hosted normalized and
physical values match canonical descriptor conversion exactly; this is an
adapter identity comparison, not a commercial-host load.

## FW79–80 four-bar musical use and contrasting variations

`cargo run --locked --release --example fw79_80_four_bar_arrangement` arranges
an original four-bar, 16-beat minor-key loop titled `Northbound Circuit` at
120 BPM: a 31-note legato bass riff, 16 syncopated key answers and 18 slow pad
chord tones. It renders each supplied patch through the canonical Forge node,
mixes them with fixed numeric gains and reports finite bounded peaks/RMS/FNV
bit hashes. This is numeric offline evidence only, not an audio asset or
listening claim.

The example also derives two contrasting in-memory variations without modifying
factory or patch files. `Darker Close` lowers bass/keys/pad cutoff, shortens
bass/keys release and reduces selected modulation depths. `Brighter Open`
raises cutoffs, increases keys chime level/modulation and shortens pad attack
while increasing pad cutoff movement. Exact physical edits and stored wire
values are printed for every control.

## FW81–82 serialized state and project round-trip

`cargo run --locked --release --example fw81_82_serialized_project_round_trip`
uses only existing supported mechanisms. Session-state path: supplied compact
patch JSON plus `patch_parameters` → `rizz_engine::forge_live::
encode_session_state` → adapter-owned byte stream boundary →
`decode_session_state`. Project path: host insertion into enabled
`NativeInstrumentSlot.patch_json` → `rizz_persist::save_atomic(.rizz)` →
`open_project` → `SlotEditor::open`.

All three supplied patches restore exact patch JSON, exact 14-slot hosted
parameter arrays and exact recipe identity classification through session
state. The temporary three-track `.rizz` proof restores exact slot identity,
enabled state, patch bytes, editor patch and target identity for every patch,
then deletes the temporary file. No new public contract, fixture bundle or
asset is added; adapters/hosts still own byte-stream framing, insertion,
persistence and undo.

## FW73–82 fallback evidence

`cargo run --locked --release --example fw73_82_fallbacks` checks mono fold and
voice-burst behavior numerically through canonical Forge rendering. Mono fold
`(L+R)*0.5` remains finite and non-silent for all three patches, retaining
about 99.6%, 99.8% and 97.0% of the mean channel-magnitude reference RMS for
bass, keys and pad respectively. At the widest/highest voice setting (`Slow
Horizon Pad`, polyphony 8, osc1 unison 5, osc2 unison 3, velocity 127), an
eight-note simultaneous burst starts 8 voices with zero steals; a nine-note
burst starts 9 with exactly one deterministic stolen start. Outputs remain
finite with peaks below 0.1 in these bounded reference bursts. No DSP/host or
listening claim.

## FW83–84 native recipe arrangement playback and editable MIDI inputs

`expressive-patches/northbound-circuit.midi.json` is the exact editable input
for `Northbound Circuit`: three canonical `org.rizzdaw.pattern` objects with
tick-based start/duration/key/velocity (31 bass, 16 keys and 18 pad notes).
`cargo run --locked --release --example fw83_84_native_recipe_arrangement`
builds temporary in-memory document/track/clip metadata from that file, compiles
it through the existing native live-MIDI path (`BoundSource::live_midi` →
editable pattern compilation/placement/lane allocation + canonical recipe patch
binding) and renders through `ForgeNode`. The committed numeric evidence reports
exact compiled notes, finite bounded stems and mix. No Studio/main/package edit,
helper framework, audio asset or listening claim.

## FW85–86 exposed-control performance moves and recall

`cargo run --locked --release --example fw85_86_performance_recall` defines two
contrasting moves on `Glass Velocity Keys`: `Low Bend Sustain` and
`High Bend Dry`. They use only the currently exposed shared control bank
(indices0–10: seven hosted scalars plus wheel/pressure/bend/sustain) and leave
program/all-notes-off/panic untouched. Final non-default states are encoded
through the existing `encode_session_state`/`decode_session_state` mechanism;
exact patch bytes, exact parameter arrays, exact recipe-state class and
non-default changed indices are verified. This is control-state/recall evidence
only: no hidden patch-key edit, host framework, audio/listening or commercial
host claim.

## FW87–88 frozen VST3 automation identity

`fixtures/fw87-forge-vst3-inventory.json` is a read-only extracted inventory of
actual plugin PR #6 pin `58928671b545c8c96e45cdf6520fa29d80f4881e`.
`cargo run --locked --release --example fw87_88_vst3_automation_identity`
checks the exact 14 ParamIDs, same-label/changed-ID drift, frozen automation
flags, MIDI-mapping assignments, remap policy and unavailable canonical mappings.
The actual contract remains: continuous indices0–9 automatable; stepped
sustain/all-notes-off/panic and list/program-change rows not automatable. This
is source-inventory evidence only, with no adapter mutation, VST3 binary or
commercial-host execution in this lane.

## FW89–90 renamed-origin save/reopen and representation residue

`cargo run --locked --release --example fw89_90_renamed_origin_roundtrip` builds
`Glass Velocity Keys / Low Bend` from `Glass Velocity Keys` through canonical
`Draft` edits and `custom_preset_from_draft` name validation. It round-trips the
variation through both supported session state and a temporary `.rizz` project,
reopens the existing slot editor, and verifies exact patch/parameters/identity.
Playback-relevant `version`/`set`/`route` data and a two-note offline render are
bit-identical before and after reopen. The only identified residue is
representation metadata (`preset` display/origin label plus persistence/session
wrapper identity), not additional timbre state.

## FW91–92 continuous/stepped readouts and matrix depth edit

`cargo run --locked --release --example fw91_92_readout_matrix_depth` uses the
real factory preset `Twin Tunnels` to compare continuous pitch readouts
(`osc1.detune` in cents, `glide.time` in ms/s) with discrete stepped/choice
readouts (`osc1.unison`, `polyphony`, `mode`, glide trigger/type). It then edits
`matrix.1.depth` to physical −35% through canonical `Draft::set_plain` and
verifies exact normalized wire0.325, preserved base depth0.08 and effective route
depth−0.35. Finding: continuous-vs-stepped distinction is correct, but canonical
matrix depth text `-0.350` lacks signed-percent presentation (`-35.0%`), a
musician-visible scale mismatch. Minimal claimed fix is presentation-only signed
percent formatting for matrix depth, with no wire/DSP/automation-ID change.

## FW83–92 fallback evidence

`cargo run --locked --release --example fw83_92_fallbacks` folds one stereo
render of `Northbound Circuit` to mono with `(left+right)*0.5` duplicated to
both channels and verifies finite bounded output. It also renders a `Slow
Horizon Pad` key57/velocity104 note whose note-off interrupts the held sound at
0.5s; measured release peaks decay to exact zero from second4 through second20.
This is offline numeric fallback evidence only: the mono fold is a downmix
check, not a patch-mode rewrite, and the interrupted note-off is not a host
panic/all-notes-off lifecycle claim.

## FW93–102 real CLI song-sketch qualification

`song-sketch/` contains only text recipes and text evidence; no WAVs, rendered
audio, project binaries or other binaries are committed. The portable chain is
`fw93-blank-sketch-recipe.json` → `fw95-variation-silence-recipe.json` →
`fw97-automation-recipe.json`. Committed recipes intentionally omit the optional
revision guard so they apply to a regenerated blank project with the same track
names; the exact guarded run's revisions and output hashes are recorded in
`song-sketch/fw93-102-evidence.json`.

`cargo run --locked --release --example fw93_seed_blank_live_project -- <new-folder>`
is the isolated native fallback seeder used because the existing CLI recipe
schema can edit existing direct Forge MIDI but cannot create the initial
`org.rizzdaw.live-midi:1` marker/instrument slots from a blank document. It uses
`save_atomic`/`open_project`, enabled `NativeInstrumentSlot.patch_json` records,
editable `org.rizzdaw.pattern` clips and generated local silent backing WAVs.
Those backing WAVs stay local generated media and are not evidence artifacts.

The real release CLI chain then remained inside the existing recipe schema:
blank 8-bar project → three original editable Forge MIDI tracks (130 notes:
Bass62/Chords36/Lead32) using the three expressive patch bodies with no unknown
factory lookup; section variation + deliberate empty bar8 (106 notes:
Bass52/Chords26/Lead28); and one supported automation curve,
`forge:filter1.cutoff` in Hz at ticks0/15360/26880. Final CLI inspect reported
8 bars, end30720, note_count106, no warnings and exact persisted automation.

`cargo run --locked --release --example fw97_98_perform_exact_values` compares
the exact Studio Perform consumer pin `042a23e8f5a65ef9366a52cfec3a309083b0011c`
read-only and prints canonical physical→wire values for all three sounds and
three voicings. The real CLI round-trips three provenance cases: embedded
example labels are preserved as self-contained patch metadata when edits omit
`preset`; unlabeled patches remain unlabeled; an exact known factory selection
(`Wobble 1/8T`) is the only factory lookup case. Perform-style apply bodies do
not retain unknown example labels as factory references.

The final native export command rendered 9 bars at 48 kHz (864000 frames, 18s)
through the existing CLI renderer. Numeric inspection reported peak
0.07654594630002975, non-identical A/B section boundaries, deliberate bar8
release-tail activity, post-roll activity until 17.1488125s at threshold1e-6,
and exact zero through the final500ms. This is offline numeric evidence only,
not an acoustic/listening claim.

FW101–102 evidence records zero Studio source edits required for replay. The
minimum project-side edits are the initial direct live-MIDI track marker/slot
seed, self-contained patch bodies without unknown `preset` lookup, and exact
canonical physical→wire variation values. Two reproducible minimal rejected
recipes are included: unknown example preset lookup and unsupported
`forge:matrix.1.depth` automation. Both `plan` and `apply` exited64 before
writing output, and the good take SHA-256 remained unchanged.

## FW103–110 concise musician playthrough qualification

`cargo run --locked --release --example fw103_110_musician_playthrough` reads the
committed playthrough recipes/evidence and prints exact section timing, keyboard
register, playable excerpts, controls, relocation/identity results and short
user-facing replay commands. It is an evidence/instruction example only: no
extra model, package, Studio/Rune or production integration.

The existing 120 BPM/960 PPQ CLI sketch is mapped as bars1–4 (ticks0–15360,
0–8s) A statement, bars5–7 (15360–26880, 8–14s) variation or sparse chorus
answer, bar8 (26880–30720, 14–16s) deliberate release-tail silence, and bar9
(30720–34560, 16–18s) export post-roll. Keyboard register is Bass keys28–41
(E1–F2), Chords keys53–73 (F3–C#5) and Lead keys67–79 (G4–G5). The committed
low-end fallback `fw107-sparse-chorus-answer-low-end-plus12-recipe.json` is an
exact +12-semitone Bass transpose to keys40–53 (E2–F3) for keyboards that do
not reach the original low notes.

Measurable best-playable excerpts, using isolated real CLI stem renders, are:
Bass bar7 (keys33–40, mono, headroom0.9586363434791565), Chords bar7 (one
three-note chord, keys57/61/69, headroom0.9738799221813679), and Lead bars5–6
(keys69–78, mono, headroom0.9650679342448711). Headroom is numeric peak margin,
not a subjective-playability proof.

`fw105-touch-exercise-recipe.json` keeps the Lead patch fixed and uses the same
pitch sequence keys69/72/76/74 at bar offsets0/960/1920/2880 ticks. It compares
short/soft velocity64/duration192, short/loud velocity104/duration192,
long/soft velocity64/duration576 and long/loud velocity104/duration576. Numeric
render ratios were 1.7359084815978076 RMS and 1.784878475369466 peak for the
velocity contrast at fixed short length, and 1.208350790312591 RMS /
1.1022026974524408 peak for the length contrast at fixed soft velocity.

`fw107-sparse-chorus-answer-recipe.json` keeps bars1–4 exact and constructs the
bars5–7 chorus answer only by thinning/reusing notes already present in the
FW95 variation clips. The resulting arrangement has Bass37/Chords24/Lead20
notes (81 total versus106 in the variation), renders 18s at 48kHz with
peak0.08271889388561249, keeps bar8 tail activity and ends at exact zero for
the final500ms. A relocation check copied the project plus relative backing
WAVs, temporarily hid the original input folder, and validate/inspect/render
all exited0; the relocated render was bit-identical. Serialized absolute media
references still point at the original input folder as metadata, while
relative filenames resolve coherently.

The recovered variation replay uses no factory lookup: no `preset` key is
present in the three project patches; exact patch set/route counts and the
Chords cutoff automation lane survive relocation. No playback, patch,
automation or render identity loss was measured. Identified representation
loss is limited to absent expressive example names for the intentionally
unlabeled patches plus stale serialized absolute media input paths. The quick
fallback edit reuses existing `fw97-embedded-dark-recipe.json`;
`fw103-quick-edit-reversal-recipe.json` then restores exact bass wire values,
and the recovered project bytes are bit-identical to the pre-edit project.

Machine-readable command exits, hashes, measurements and limitations are in
`song-sketch/fw103-110-evidence.json`. Rendered WAVs and `.rizz` projects are
temporary local artifacts and intentionally uncommitted.

## FW111–120 musician input reduction and current-seed verification

`cargo run --locked --release --example fw111_120_musician_input` validates and
prints the single original recipe draft, exact clip/follow-up contract, section
and render evidence, FX/return/mix moves, reversal evidence and replay
instructions. No engine, CLI, Studio/Rune or production files are changed.

`song-sketch/fw111-single-original-live-forge-draft.json` is the future-oriented
single original recipe. Its first three actions are exact-factory bootstrap
equivalents of the owner example: `live_forge` Bass/`Deep Diction`,
Chords/`Pad High Window` and Lead/`Pluck/Keys Porcelain`. The following `forge`
actions omit `preset` and replace those bootstraps with the complete original
self-contained `set`/`route` bodies. Those full control bodies are therefore
portable inside the recipe; their canonical hashes and counts are recorded in
`fw111-120-evidence.json`. The current 26-action CLI catalog has neither `blank`
nor `live_forge`; planning this draft exits64 at index0 with `unknown op
"live_forge"`. That is a pending-command boundary, not a failure of the musician
input.

`song-sketch/fw111-current-equivalent-recipe.json` is exactly the draft without
its first three pending `live_forge` actions. On the known FW93 seed fallback it
plans/applies/validates/inspects/renders with exit0. The resulting project has
three direct editable Forge clips, one `Verb` reverb return, 81 notes, no
warnings and SHA-256
`101dac12f89e861dfca8c26f27d7099510594d7591f9907cc6573d8005b4c726`.

Follow-up clip edits should use exact track/clip name pairs `Bass`/`Bass`,
`Chords`/`Chords` and `Lead`/`Lead`; regenerated clip UUIDs are not portable.
The sparse answer uses Bass37/Chords24/Lead20 notes (81 total). The contrasting
chorus recipe `fw115-contrasting-chorus-recipe.json` uses Bass44/Chords46/Lead30
notes (120 total), with explicit clip selectors, higher measured chorus energy
and bar8 activity. Measured contrast: bars5–7 RMS ratio1.3062959469170317, bar8
RMS ratio2.8276892786541588 and low section correlations. These are two
independently verified 8-bar arrangements, not a continuous 16-bar multi-clip
arrangement.

`fw117-fx-return-mix-recipe.json` uses only currently supported actions:
`add_return Verb reverb`, post-fader Lead/Chords sends at −14/−18dB, track
level/pan moves and return level. It plans/applies/validates/renders with
exit0. FX raises contrasting-chorus bars5–7 RMS by1.0423818453582465 while
retaining0.9987034009643178 correlation with the dry structure. Twelve-bar
renders were used for post-roll because the denser chorus and reverb tails do
not end inside the earlier 9-bar window.

The chosen bass edit reversal was re-verified on the FW111 project: the existing
dark edit followed by `fw103-quick-edit-reversal-recipe.json` restored project
bytes bit-exactly (`cmp` exit0). Unsupported/pending inputs are explicitly
listed in evidence: `blank`, `live_forge`, initial direct live-MIDI creation from
a truly blank document, return deletion, pattern-bar-count changes and additional
live-MIDI clip creation. Rendered WAVs and `.rizz` files remain temporary local
artifacts and are not committed.

## FW121–130 Gold Finch musician-facing diagnostics

`cargo run --locked --release --example fw121_130_gold_finch_diagnostics` reads
the diagnostic recipes/evidence and prints a short recovery order for the
muted-track class of “no sound” reports. It uses the existing direct seed and
current recipe actions only; there are no renderer, engine, CLI or Studio edits.

The positive control `fw121-gold-finch-c4-note-recipe.json` selects exact
factory `Gold Finch` on Lead and writes one editable note: C4/key60, velocity96,
tick0, length480. Gold Finch documents key range48–88. The empty control uses
the same patch with zero notes. On the existing seed, both projects validate and
render with exit0: the empty control is exactly silent, while the C4 control
renders peak0.03697612136602402 with activity from 0.000020833s to
0.449416666s at threshold1e-6. The quieter exact lower-edge fallback is
key48/velocity48 and renders peak0.0183947142213583.

Mute and solo diagnostics isolate common saved-song states. A muted Lead render
is bit-identical to the empty control; `fw123-unmute-lead-recipe.json` restores
both project bytes and render bytes exactly. Reusing
`fw103-solo-lead-recipe.json` isolates Lead with unchanged sound in this sparse
setup; `fw125-exclude-lead-recipe.json` solos empty Bass instead, producing the
same exact silence as mute/empty even though Lead is not muted.
`fw125-restore-solo-recipe.json` clears solos and again restores project/render
bytes exactly.

`fw127-gold-finch-later-note-recipe.json` moves the same note to tick1920. The
onset shifts exactly one second at 120 BPM with unchanged peak/RMS. One-bar
renders are bit-exact prefixes of the corresponding full eight-bar renders,
so a missing later note is a window/range diagnostic rather than renderer
failure in this evidence.

`fw129-active-fx-send-recipe.json` adds `Verb`/`builtin.reverb` and a post-fader
Lead send at−12dB. Compared with dry, first-second RMS rises by1.1231077808850305
and the 1e-6 tail extends from0.449416666s to2.013145833s while the first two
seconds remain0.9840558821692548 correlated. `fw129-recover-dry-routing-recipe.json`
clears the send; recovered audio is bit-identical to dry. Project bytes do not
return because the empty Verb return remains as representation residue and the
current recipe schema cannot delete it. Exact hashes, exits and the full
musician recovery guide are in `song-sketch/fw121-130-evidence.json`.

## FW131–140 blank/live Forge executable verification

`cargo run --locked --release --example fw131_140_live_forge_blank_verification`
reads the direct verification evidence for combined commit
`85350a055f6bb21b67cb763c560c58f6fd3ee273`. The exact detached build command
was `cargo build --locked --release -p rizzdaw-cli` (exit0); the resulting
`rizzdaw-cli 0.9.2` binary has SHA-256
`7d9492d4bcec07f6f7981ecb407ac2d9c1cc344cc797a61f4a023f82468f4855`. This lane
only consumed the executable; it did not edit production implementation.

FW131–132: `rizzdaw-cli blank Blank.rizz` created a valid genuinely empty
project with zero tracks, clips, devices, media and notes. Inspect reopened the
same state without warnings. A one-bar render produced 96000 frames of exact
digital silence (`35ffb9885af89eb8aea65213ce9f14a42256dd7317e398c83907cff424169032`).

FW133–134: `song-sketch/fw133-live-forge-blank-patch-recipe.json` preserves the
19-action FW111 song but starts Bass/Chords/Lead with
`patch:{version:1,set:{},route:[]}` and exactly one embedded FW117 Verb return.
Plan/apply/validate/inspect/render all exited0. The reopened song has 81 notes,
three direct live Forge clips, three silent 768000-frame backing WAVs, one Verb
return and no warnings. Rendering nine bars produced exactly the owner-referenced
864000 frames and peak0.08157751709222794; file SHA-256 is
`97c63da2e957e389591f9624166cee6bc488c7fab62d9d11e0b1fb639323c57d`.

FW135–136: repeated inspect output is byte-identical. Track, device, clip and
media IDs plus patches remain stable across velocity edits and reopening. An
independent replay from the same blank allocates fresh IDs but preserves exact
patch/MIDI state and renders bit-identical audio.

FW137–138: the real FW123 mute/unmute recipes work unchanged on the blank-derived
song. Muting Lead measurably changes the render; unmuting restores project bytes
and rendered audio bit-exactly. `fw137-lead-velocity-half-recipe.json` and
`fw137-lead-velocity-hot-recipe.json` preserve Lead timing/keys/durations while
changing velocities to ranges38–53 and91–127. Overall peaks order as
half0.07225782424211502 < original0.08157751709222794 < hot0.08747539669275284,
with distinct render hashes.

FW139–140: rendering the same saved project in a fresh CLI invocation and
rendering an independently replayed recipe both reproduce the original WAV
bit-exactly (`cmp` exit0). The first18 seconds of the prior corrected FW111
fallback render are also bit-exact sample data (`1d22422c48bd9d1b9ad8e4512cfc35bc03806452a68731faf098f332554704b6`),
although the prior file is longer and therefore has a different whole-file hash.
Exact commands, exits, hashes, numeric ranges and limitations are in
`song-sketch/fw131-140-evidence.json`.

## FW141–156 original full production recipe chain

`cargo run --locked --release --example fw141_156_original_production` validates
the consumable recipe chain/evidence for the original 32-bar production
“Northbound Static”. The musician walkthrough and exact regeneration commands are
in `song-sketch/FW141-156-PRODUCTION.md`; row-level hashes, exits, measurements,
blocker text and limitations are in `song-sketch/fw141-156-evidence.json`.

The chain starts from a genuinely blank combined-CLI project and creates four
32-bar editable direct live Forge tracks: Bass, Drums, Pad and Lead. Foundation
creation is split into rhythm/harmony recipes because each 32-bar live track
also receives a large silent compatibility WAV and the recipe audio budget is
64 MiB. The strict arrangement then writes 945 editable notes across intro,
pickup, verse, chorus, breakdown, varied reprisal, percussion fills/transitions
and resolved outro. FW148 replaces complete patterns with deterministic
velocity/articulation/microtiming updates: 493 starts move, 618 velocities
change and 245 durations change while total notes remain945.

FW149 adds 11 expressive matrix routes using only supported destinations;
signed depth is represented through normalized `matrix.N.depth` as `(2*x)-1`.
The static fallback sets all matrix depths to0.5/signed0. FW150 writes 22
automation points across supported physical targets only. FW151 adds Verb/Echo
returns, sends, pan/levels and master level. FW152 packages four independently
executable reusable instrument recipes and a 92 BPM downtempo second-genre
variation.

On exact combined implementation `85350a055f6bb21b67cb763c560c58f6fd3ee273`,
all production/branch apply commands exited0 and all render commands exited0.
The master wet render has SHA-256
`7632c27a108be32b0024db840ace9a1b57b29e62f3fd352b4fe2c7a8d8d354e8`,
2,972,903 frames, peak0.10208085179328918 and RMS0.015552042932319746. Dry,
static, sparse and downtempo candidates are separately hashed in evidence. A
second independent rebuild of the seven-stage chain matched reopened notes,
clips, patches/routes, automation, levels/pan, sends/returns/effects and master
volume after canonicalizing random IDs/paths, and its render was bit-exact.

The executable blocker cases are intentionally small: pattern bars cannot be
extended after creation; direct Forge clips cannot be copied/section-edited and
no catalog action creates additional live-MIDI clips; matrix depth is not an
automation destination; tempo is constant rather than automatable. The working
fallback is one long 32-bar pattern per instrument, which this production uses.
No Studio/Rune ingestion, hosted VST3 playback, realtime CPU benchmark or
acoustic listening claim is made. WAV/project artifacts remain local and are
not committed.
## FW157–168 sectional original production edition

`cargo run --locked --release --example fw157_168_sectional_production` validates
the consumable sectional recipe chain/evidence for “Northbound Static — sectional
edition”. The musician/listening walkthrough and exact regeneration commands are
in `song-sketch/FW157-168-SECTIONAL-PRODUCTION.md`; row-level schema metadata,
hashes, exits, comparisons and limitations are in
`song-sketch/fw157-168-evidence.json`.

The exact implementation is published Astra CLI source
`a253de22f1eec1fdfa648440d84bdce49eac0694`, binary SHA-256
`cb344b63115aac168c061b5950fdff1e444a489a3387e8982cba8a19117f1bf2`. FW157 verified
28 actions plus `depth_target`/`requires_route` on all 16 Matrix depth controls.
The original 32-bar arrangement is now 24 independently editable clips across
Bass, Drums, Pad and Lead: intro, verse, chorus A, breakdown, chorus B reprisal
and resolved outro. The final project contains 945 notes; 940/945 convert back
to exact original timeline note objects, while five key-36 downbeat pickups move
exactly +2 ticks to fit hard section cuts without changing key, velocity or
duration.

`fw161-second-chorus-only-recipe.json` edits only `Lead Chorus B`; `Lead Chorus A`
remains exactly unchanged and no other clip changes. FW162–163 use signed matrix
depth automation for velocity phrasing, a shared transport-LFO pad transition
and a voice-local envelope contrast. Static versus automated renders differ by
maximum absolute sample delta0.08318021148443222, with the clearest chorus A
peak reduction of0.005732443183660507.

FW165 proves clear → route change → rebind and the atomic failure case. FW166
verifies reopened return routing, solo/unsolo and wet/dry comparison; unsolo is
bit-exact to the final automated master. FW167 independently rebuilds blank plus
11 positive apply stages with all exits0, matches reopened project semantics after
canonicalizing random IDs/paths, and renders byte-identically. Block sizes127
and512 are also byte-identical, with master SHA-256
`0235dcffa297151fdb61484796f31debf254bb49f5415fb835a93e7fe9a3c46b`.

The three smallest executable remaining transaction gaps are: initial direct
Forge clips cannot be renamed; `midi_clip` placement is integer-bar only; and
exact note tails cannot cross clip ends. No Studio/Rune ingestion, hosted VST3
playback, realtime CPU benchmark, acoustic listening or commercial-host behavior
is claimed. WAV/project artifacts remain local and are not committed.
## FW169–180 three-part bridge study

`cargo run --locked --release --example fw169_180_bridge_production` validates
the consumable bridge arrangement/evidence for “Northbound Static — three-part
bridge study”. The walkthrough and regeneration commands are in
`song-sketch/FW169-180-BRIDGE-PRODUCTION.md`; row-level hashes, exits, mappings,
comparisons and limitations are in `song-sketch/fw169-180-evidence.json`.

The arrangement is a 16-bar A-minor bridge at 124 BPM: sparse dry breakdown,
rhythmic lift, tension/gap, then a wet reprise return. It uses five editable
live-Forge voices (Bass, Drums, Pad, Pluck, Lead), 20 independently editable
four-bar clips and 362 final notes. Pad expression is pressure-free and uses
signed Matrix depth; Pluck uses only canonical factory tables `Wire Chime` and
`Basic`; Lead has both legato and detached alternatives. FW174 maps reusable
patch controls into physical units and exercises host-backed automation in Hz,
ratio and seconds.

The wet transition uses automated Verb/Echo return volume offsets, while the
pre-wet project remains the no-return alternate. FW177 supplies a lower-density
arrangement whose retained notes are exact timing subsets; FW178 changes only
`Pluck Bridge C`; FW179 verifies both staged replay and a single 75-action
complete recipe. The complete recipe applies from blank with exit0/no warnings,
reopen/validate pass, rebuild is semantically equal after canonicalizing random
IDs/paths, and block127/block512/rebuild/complete renders are bit-identical.
Final render SHA-256 is
`694f41c0e75868bff331ad5c61a44ddbfd5024a20c647a6c53aab13e1be111d4`.

FW180 preserves four executable expressive blockers: direct-Forge clip rename,
integer-bar-only `midi_clip`, no exact cross-boundary tails, and no copy/duplicate
section transaction (`unknown op "copy_clip"`). No DSP/product/CLI/Studio/Rune
or hosted implementation changed; no media/project/binary artifacts are committed.
## FW181–192 reversible modal phrase study

`cargo run --locked --release --example fw181_192_reversible_phrase` validates
the consumable phrase-development arrangement/evidence for “Lantern Answer —
reversible modal phrase study”. The walkthrough and regeneration commands are
in `song-sketch/FW181-192-REVERSIBLE-PHRASE.md`; row-level hashes, exits,
mappings, comparisons and limitations are in `song-sketch/fw181-192-evidence.json`.

The arrangement is a 12-bar D-Dorian phrase study at 112 BPM: sparse modal
statement, named Echo development and filtered varied Reprise. It uses four
editable live-Forge voices (Lead, Harmony, Bass, Drums), 12 independently
editable four-bar clips, 218 final notes and one shared reverb return. Lead is
a short bright original `Glass Pennant`/`Basic` patch; Harmony is an
intentionally contrasting slow `Quiet Nave`/`Slow Braid` patch.

FW182 uses the new `midi_clip.copy_from` operation for all eight named Echo
and Reprise duplicates. FW183–186 use `note_edit` to transpose a pitch band
while preserving pedal pitch/time/duration, ramp chord-attack velocities,
copy harmony at the fifth, and layer quantized +120-tick counter-rhythm.
FW190 proves an inverse +2/-2 transpose restores Lead Echo exactly with the
same source/output revision. Fresh rebuilds are semantically equal after
canonicalizing generated IDs/metadata, and final/rebuild/block127/block512
render bytes are bit-identical. Final render SHA-256 is
`a14bae411f11db6b5b4100ff8c0aa08fe21e364b9b4aea66090878ce5a079365`.

FW192 preserves four executable editing boundaries: empty selection, atomic
collision protection, single-onset velocity-ramp rejection and missing
inversion/retrograde support. No DSP/product/CLI/Studio/Rune or hosted
implementation changed; no media/project/binary artifacts are committed.
## FW193–204 tick-precision phrase study

`cargo run --locked --release --example fw193_204_tick_precision_phrase`
validates the consumable tick-precision arrangement/evidence for “Half-Light
Answer — tick-shifted modal call and response”. The walkthrough and regeneration
commands are in `song-sketch/FW193-204-TICK-PRECISION-PHRASE.md`; row-level
hashes, exits, mappings, comparisons and limitations are in
`song-sketch/fw193-204-evidence.json`.

The arrangement uses four live-Forge voices, one shared reverb return, 16
independently editable two-bar clips and 117 final notes at 112 BPM. FW193 uses
the newly supported direct-Forge clip rename to call every opening clip `Intro`.
FW194 moves all four Echo sections +22 ticks, shifting the first kick pickup
from project tick 12960 to 12982 without changing note data. FW195 verifies
tail preservation across deliberate gaps, FW196 places independent Answer
copies at off-grid tick 20160, FW197 transforms only clip-local late attacks,
and FW198 explicitly realigns project-tick automation after movement.

FW199 restores reordered Answer sections by UUID to the exact pre-reorder
revision. FW200 demonstrates a compact inverse transpose/velocity batch with
`changed:false`. FW201 preserves actual-arrangement overlap and tail-clipping
refusals. FW202 shows grouped multi-stage Northbound application and the
original blank+11 single-file-per-stage chain are semantically equal and
bit-identical in render. FW203 shows exact release CLI `44d70c05` reproduces
the FW167 Northbound master hash
`0235dcffa297151fdb61484796f31debf254bb49f5415fb835a93e7fe9a3c46b` with both
`--block 127` and `--block 512`; the owner-reported debug hash remains separate
debug-build evidence. Final new-arrangement render SHA-256 is
`a30876d53d3506cdd16338f0a37b703f46cf32107ae174daaa0c9e4afe7d850c`.

No DSP/product/CLI/Studio/Rune or hosted implementation changed; no
media/project/binary artifacts are committed.
## FW205–216 inversion and retrograde study

`cargo run --locked --release --example fw205_216_transformations` validates
the consumable transformation arrangement/evidence for “Mirror Lantern —
inversion and retrograde theme study”. The walkthrough and regeneration commands
are in `song-sketch/FW205-216-TRANSFORMATIONS.md`; row-level hashes, exits,
mappings, comparisons and limitations are in `song-sketch/fw205-216-evidence.json`.

The arrangement is a 16-bar four-section transformation study at 112 BPM with
four live-Forge voices, 16 independently editable clips, 207 final notes and
one new crescendo return. FW205 writes an original four-bar theme with delayed
pickup. FW206 verifies exact inversion around pivot key 64; FW207 verifies
full-span retrograde with the complete duration multiset preserved; FW208
combines both transformations on an independently copied Reprise clip. FW209
confines the bass countermelody to MIDI keys 40–47, while FW210 creates
deliberate silent spans in Bass/Harmony/Drums.

FW211 ramps Reprise velocities 48→96 with a new return balance; FW212
automates expression through occupied Matrix routes. FW213 proves pivot
inversion is self-inverse without velocity loss (`changed:false`, identical
source/output revision). FW214 preserves cut-crossing rejection and source
safety. Final/rebuild/block127/block512 renders are bit-identical; final
render SHA-256 is `aaf88932062a101bae9a22e5aee8469af7c04a4504328e264e25fad42cd09b2d`.
The three smallest usable one-action transformation recipes are published as
`fw216-min-*.json`.

No DSP/product/CLI/Studio/Rune or hosted implementation changed; no
media/project/binary artifacts are committed.
## FW217–228 original ensemble bank and short studies

`cargo run --locked --release --example fw217_228_ensemble_bank` validates the
original playable six-patch ensemble bank, short-study catalog, complementary
voicing recipe, return/depth/low-polyphony recipes and render evidence. The
walkthrough is `song-sketch/FW217-228-ENSEMBLE-BANK.md`; row-level hashes,
commands, replay measurements and limitations are in
`song-sketch/fw217-228-evidence.json`.

The bank contains six original self-contained Forge v1 patches: Hush Felt Keys,
Lantern Field Pad, Twine Octave Bass, Copper Rain Mallet, Glass Meridian Lead
and Static Bloom Percussion. The catalog documents editable matrix mappings,
canonical depth-wire representation, useful ranges, response assumptions,
pitch-range reduction and alternate response-curve fallbacks.

The executable eight-bar complementary study uses 260 notes at 100 BPM. Dry,
return-balanced and low-polyphony renders are deterministic and repeat
bit-identically; the three final render SHA-256 values are recorded in the
evidence JSON. Matrix depth phrasing uses only occupied routes. The
low-polyphony variant is 4/3/2/3/2/4 across Keys/Pad/Bass/Mallet/Lead/Percussion.
No factory preset, DSP/product/CLI/Studio/Rune or hosted implementation changed;
no audio/project/media/binary artifacts are committed.
## FW229–240 cohesive ensemble miniature

`cargo run --locked --release --example fw229_240_miniature` validates the
original 12-bar D natural-minor miniature, new-transform inverse evidence and
both fallback variants. The walkthrough is
`song-sketch/FW229-240-MINIATURE.md`; row-level hashes, section RMS, command
counts, render evidence and limitations are in `song-sketch/fw229-240-evidence.json`.

The miniature uses the six FW217–228 voices with intro, A, turnaround, B,
reprise and coda, deliberate voice rests and measured dynamic contrast. The
control render is preserved before transforming only the Lead reprise with
diatonic steps, rhythm/length ratios and seeded humanize. The inverse diatonic
edit restores the ordered reprise keys exactly while leaving expressive timing,
length and velocity transformation intact. Return-bus volume moves and occupied
Matrix depth lanes provide transition automation.

Both fallbacks are executable: alternate B-section reharmonization and a sparse
Lead/Bass duet clearing four voices. Final renders repeat bit-identically under
independent CLI process reopen. No F♯ minor Tidemarks material was copied; no
DSP/product/CLI/Studio/Rune mutation and no audio/project/media/binary artifacts
are committed.

### FW241–252 six-voice performance ingestion sheet

`FW241-252-PERFORMANCE-SHEET.md` maps each FW217–228 ensemble voice to two
contrasting gestures with stable original/modified/inverse recipes, practical
ranges, measured deltas and both fallbacks. It uses exact isolated CLI
`b69ce251d5c3d65bd0e4a32b2345f06934e41803` and original four-bar musical
material. Inverse application restores ordered MIDI rows and audio exactly;
reduced-polyphony and octave-copy fallback renders are distinct. Validator:
`cargo run --locked --release --example fw241_252_performance_sheet`. Media,
project files and binaries remain uncommitted.

### FW253–264 original complete production

`FW253-264-PRODUCTION.md` packages the six voice handoffs as one original
20-bar D-minor production at 108 BPM: intro, two 8-bar `Dm–Bb–F–C` phrases,
`A7` turnaround and release/ending. It includes staged editable recipes, dry
comparison, exact reversible velocity/gate variation, textural transitions,
orchestration contrast, fresh-process validate/export evidence, a phrase map
for Lucas, and four independent fallbacks: sparse duet, alternate 3+3+2
phrasing within 4/4, octave-down study and low-polyphony voicing. Stereo
left/right and derived mid metrics are reported separately with exact
definitions. Validator: `cargo run --locked --release --example
fw253_264_production`. Generated projects/media remain private and uncommitted.

### FW265–276 twelve purpose-built sounds

`FW265-276-TWELVE-SOUNDS.md` and `fw265-276-studio-role-index.json` package
twelve original Forge sounds as six register/response pairs: sub/electric
bass, pluck/poly keys, articulated synth/atmospheric pad, bright/dark leads,
gated texture/transition, and percussion/velocity-responsive performance.
Each sound has a reproducible parameter definition, intended role, practical
range, compact one-bar playable demo, rendered headroom margin, expressive
matrix mapping and identity-preserving variation. Named macros are not claimed;
the role index documents the CLI macro gap. Optional exact CLI `db0b9ff0`
bounded chord-inversion and swung-grid quantize checks pass. Validator:
`cargo run --locked --release --example fw265_276_twelve_sounds`. Generated
projects/media remain private and uncommitted.

### FW277–288 editable arrangement workflow

`FW277-288-ARRANGEMENT-WORKFLOW.md` proves an end-to-end small arrangement
workflow using six FW265–276 sounds: editable independent clip duplication,
reusable harmonic/rhythm cells, reprise variation, point automation, Matrix
modulation, sends, returns, gain staging, alternate arrangement, fresh-process
saved/reopened render comparison and three real CLI blocker cases with a
musician guide. Validator: `cargo run --locked --release --example
fw277_288_arrangement_workflow`. Generated projects/media remain private and
uncommitted.

### FW289–300 companion duets

`FW289-300-COMPANION-DUETS.md` packages six small editable duets, one for
each FW265–276 register/response pair, with a reusable ordered recipe index,
playable ranges, articulations, listening guidance, provisional Lucas gaps,
four fallbacks, fresh-process saved/reopened note checks and nonzero unclipped
pair renders with headroom. Validator: `cargo run --locked --release
--example fw289_300_companion_duets`. Generated projects/media remain private
and uncommitted.
