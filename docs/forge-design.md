# Forge V0 — native track instrument

Decision for T-216, pending Astra review. [Slot CR](changes/CR-draft-T-216.md)
and [patch schema](schema/forge-patch.schema.json). One instrument per track,
before inserts, identified by DeviceId. The patch is device state; overlapping
notes share voice allocation, macros and automation across clip boundaries.
No change to Inspire or to plans with no Forge slot.

## Compile and render (V8)

Decode the **single backing clip's** `org.rizzdaw.forge-score` v1 off-thread
(container below). Factor the pattern decoder so `instrument.rs` accepts each
embedded source clip's pattern payload with that clip's own placement and trim,
then reuses Score's sorted edges and indexed chase lanes.
Keep original note-on tick and key even for trimmed notes; carry lane ID and
velocity. Limit to 4096 notes per track, 32 simultaneous lanes; reject excess
at compile time with diagnostic and select whole-track backing. Split blocks
at absolute sample edges (off before on on lane reuse), loops and automation
steps. Never discard events at a host buffer boundary. Convert absolute ticks
with the project map; use fractional ticks for continuous phase.

Voice path: two 2048-sample, up-to-256-frame tables × 1–16 unison each,
sub and noise → two serial or parallel stereo filters → ENV1 amp. Three
envelopes, four LFOs and sixteen routes per voice. Sum up to 32 voices into
four optional serial insert slots (V7), then existing track chain and mix.
Report oversampling plus internal insert latency to PDC. Freeze and print
through the hosted instrument render path with the Forge source substituted.

Plan owns tables, fixed voice banks, filter and FX storage, scratch and
resolved IDs. Build FFT mips on workers. Process per sample; any future
control quantum ≤32 samples must align to absolute sample indices, including
mip selection. No callback allocation, freeing, locks, logging, IO, panic,
or lazy init. Flush denormals; replace nonfinite output with zero and count
per device. Transfer compatible state by prelinked DeviceId at block start
(including sustained notes, envelopes, glide, filter memories and smoothers);
swap storage, retire through existing queues. On incompatible sample rate or
topology use live chase. Continuous edits use atomic targets and smoothing.

## Chase contract

* **Exact offline range [A,B):** start the complete graph at project origin,
  including automation, smoothers, latency, effects and transport start fade.
  Run normal `process_block`, discard frames before A. Start voice work at the
  earliest sounding note-on, including notes already released by A: tails,
  steals and glide make searching only held notes incorrect. Never restart
  fades or smoothers at A. Maximum prefix per chase job = 600 seconds
  (`600 * rate` frames, inclusive). For longer prefixes reuse an exact complete
  graph checkpoint within that window (same plan, rate, tempo and settings)
  or request a sequential full export from origin and crop it, explicitly
  outside the bounded chase API. Without either, return `ChaseWindowExceeded`
  before rendering. Never silently truncate history. No checkpoint required
  for v1. Full export is a cancellable non-RT job, never callback catch-up.
* **Live seek and loop:** zero replay frames. At the seek boundary or exact
  loop split T, find notes with `on < T < off` by one binary search per lane
  (≤13 comparisons per lane), reconstruct in deterministic onset/lane order,
  then deliver normal edges at T once. Ignore offs for absent lanes. Reset
  filter and FX histories (logical invalidation of delay buffers), discard
  release tails, use target pitch without glide and sustain levels for held
  notes, restart oscillators at seeded phase. Read transport LFO at destination
  tick and note LFO relative to original onset. Ramp from last output over
  1 ms (retain normal 5 ms play/stop fades). Expect a softer transition,
  different oscillator phase and missing ringing; no history-sized loop or
  allocation, even when a loop wraps repeatedly in one block.
* **V8 acceptance fixture:** at 48 kHz, 120 BPM hold a resonant note across
  A=960 ticks with a second note released just before A. Compare exact range
  to full slice from frame 24000 at 64/256/480/512/4096 and repeat bitwise.
  Seek live twice from silence: equal after ramp, different from ringing
  slice, no released voice and zero pre-roll samples. Check 600 s and +1
  frame paths; wrap bar 8→1 inside a block (1/8T phase wraps an integer
  number of cycles), same-device mid-note swap and old-project goldens.
  Guard all callbacks including maximum polyphony and loop chase.

## Interfaces and wiring

Integrator: expose `pub mod forge; pub mod motion;` in DSP, `pub mod division;`
in motion and add `rustfft.workspace = true` (6.4.1, MIT OR Apache-2.0) to
DSP for V1. No root wiring in this card. Before wiring, run the standalone
`rustc --edition 2024 --test crates/rizz-dsp/src/forge/harness.rs` test root.
The concrete names below are intentionally silent placeholders; implement
against their tests. Retain the tests when relocating seams.

* V1: `forge::tables::{Tables,TableBank}` and `forge::osc::{Osc,Oscillator,OscParams,Warp}`.
  Phase in cycles, frame position normalized, sync ratio 1+7×amount.
* V2: move `forge::filter::{Zdf,Filter,FilterParams,Mode}` to `zdf`, re-export
  from the original path. One instance per channel. Zero resonance SVF Q=1/√2.
* V3: `forge::env::{Env,Envelope,Adsr,Retrigger}`. Curves in A,D,R order.
  Gate before the first affected sample. Legato continues from current level.
* V4: move `forge::lfo::{Lfo,Modulator,LfoParams,Clock,Shape,Rate,Origin}` to
  `motion::lfo` with re-export. `motion::division::{Division,Feel}` uses
  `Division::new(8, Feel::Triplet)` for 1/8T; `ticks()` = 320; `frames(bpm, rate)`
  rounds a single period. Compute synced phase directly from absolute tick
  difference × fine / period, plus start phase; square begins high. For global
  use transport clock and a common seed. Step pairs are (value, glide).
* V5: `forge::matrix::{Matrix,ModMatrix,Route,Source}` and
  `forge::voice::{Voices,VoiceManager,VoiceParams,Mode}`. Steal oldest released,
  else quietest, break ties by slot. Reserve one ≥1 ms fade per slot, merging
  residual into the new fade on repeat steals. Constant-rate glide time is per
  octave. `forge::Seed` contains original signed note tick and MIDI key. Mix
  their fixed-width bits with stream index and counter via wrapping SplitMix64
  for start phases, noise, random and hold; no wall clock, OS RNG or call order.

V13 Linux release target: four held notes, **Wobble 1/8T**, ≥40× offline and
≤5% of one core at 48 kHz / 480 frames (≤0.5 ms per callback). Measure both.

## Registry v1

`forge::params::{Registry,Descriptor,Taper,ParamId}`. Expand one-based `N`
for each instance, `S` for step 1–32 or matrix slot 1–16. Persist exact
case-sensitive keys forever; external targets add `forge.`. Dense IDs live
only in the plan. Each row gives physical bounds, default, and help. Continuous
controls are linear unless marked log, smoothed once in physical units over
5 ms after matrix evaluation and taper. Ratios (r) are unitless, displayed as percentages
for levels and fractions. Slashes in defaults follow the listed key order.

| Key | Range | Default | Help |
|---|---|---|---|
| oscN.pos | 0…1 r | 0 | Sweep between table frames. |
| oscN.warp.amount | 0…1 r | 0 | Set phase deformation or sync ratio. |
| oscN.detune | 0…100 cents | 10 | Set outer unison tuning. |
| oscN.curve | 0.25…4 r log | 1 | Redistribute inner pitches. |
| oscN.spread | 0…1 r | 0.5 | Widen unison in stereo. |
| oscN.blend | 0…1 r | 0.5 | Balance center against side voices. |
| oscN.random | 0…1 r | 0 | Scatter initial phase. |
| oscN.level | 0…1 r | 0.5 for 1, 0 for 2 | Mix this oscillator. |
| filterN.cutoff | 20…20000 Hz log | 1000 | Tune the filter; comb clamps at 5 kHz. |
| filterN.resonance | 0…1 r | 0 | Emphasize the cutoff. |
| filterN.drive | 0…36 dB | 0 | Boost before saturation. |
| filterN.vowel | 0…1 r | 0 | Morph A through U. |
| envN.attack | 0…10 s | 0.005 | Rise to peak. |
| envN.decay | 0.001…20 s log | 0.2 | Fall to sustain. |
| envN.sustain | 0…1 r | 0.8 | Hold this level. |
| envN.release | 0.001…20 s log | 0.2 | Set time to −60 dB after gate off. |
| envN.{attack,decay,release}_curve | −100…100 % | 0 | Bend this segment from logarithmic through linear to exponential. |
| lfoN.rate | 0.01…40 Hz log | 1 | Set free-running speed. |
| lfoN.fine | 0.5…2 × log | 1 | Multiply either clock rate. |
| lfoN.phase | 0…360 degrees | 0 | Offset the starting cycle. |
| lfoN.delay, lfoN.fade | 0…4 bars | 0 | Wait before modulation / fade to full depth. |
| lfoN.width | 0.01…0.99 r | 0.5 | Set pulse duty. |
| lfoN.step.S.value | −1…1 r | 0 | Set step height. |
| lfoN.step.S.glide | 0…1 r | 0 | Slide over this fraction of the step. |
| macroN | 0…1 r | 0 | Scale mapped controls together. |
| matrix.S.depth | −1…1 r | 0 | Set signed modulation amount. |
| glide.time | 0…2 s | 0 | Set slide duration. |
| fm.index | 0…10 r | 0 | Modulate oscillator one with two. |
| ring | 0…1 r | 0 | Blend oscillator product. |
| sub.level, noise.level | 0…1 r | 0 | Mix low tone / noise. |

Discrete controls: stepped, 0 ms, unitless unless noted. Ranges and ordered
choices are the schema enums, booleans or integer bounds (first choice, false
or minimum by default unless specified). Use ordinal descriptor values.

| Keys | Default override | Help |
|---|---|---|
| oscN.table | Basic | Choose a registered cycle recipe by durable ID. |
| oscN.warp.mode, oscN.unison | — | Select phase distortion / set copies per note. |
| filterN.mode, routing | filter1 low | Select response / connect the two filters. |
| filterN.cascade, filterN.negative | — | Double SVF slope / invert comb feedback. |
| envN.retrigger | — | Choose how a new gate affects the current level. |
| lfoN.shape, lfoN.count | — | Select waveform / set active step count. |
| lfoN.sync, lfoN.origin | 1/4, transport | Choose free or musical period / choose phase anchor. |
| lfoN.bipolar, lfoN.global | true, false | Allow negative values / share phase across voices. |
| mode, polyphony | poly, 32 | Choose note behavior / limit sounding voices. |
| glide.trigger, glide.type | — | Require overlap for slides / choose duration or speed. |
| fm.through_zero | — | Allow reverse phase movement. |
| sub.shape, sub.octave | — | Choose sub waveform / shift down in octaves. |
| noise.shape, noise.filtered | — | Choose noise color / send noise through filters. |

Sync choices: free then 1/1 through 1/64, each straight, D dotted, T triplet.
V7 must extend the schema with closed per-kind FX keys before enabling slots;
inherit all descriptor metadata under `fx.<1…4>.<key>`. V9 expands this table
once for automation, macros, CLI, MCP and accessible help, checking schema parity.

## Wire and compatibility rules

`{"version":1,"preset":"Wobble 1/8T","set":{"filter1.cutoff":0.35,"lfo1.sync":"1/8T"}}`
is a valid shape. Preset names are immutable IDs; expand factory data on edit,
save actual overrides from registry defaults, never require the bank to reload.
Continuous `set` values are normalized (log: min × (max/min)^x). Route depth
is signed physical; normalized `matrix.S.depth` overrides its initial value.
Key source is centered at C3, missing controllers are zero.

V9: cap raw patch before parsing at 128 KiB UTF-8. Detect duplicate keys in a
streaming decoder before constructing maps, including escaped equivalents.
Reject unknown fields, nonfinite numbers, duplicate slots, unknown table IDs,
free origin with sync and invalid scope crossings. Require exact registry
membership of every key, destination, choice and source (no trim or case fold),
even after schema validation. Return exact field paths before mutation. On project load
preserve unknown extensions and unsupported versions opaque and inactive.

## M0 → V5: one destination evaluation per absolute sample

1. Track resolves patch, macros and automation to the **exact plain base**.
   For each target and absolute sample send `matrix::TrackInput { sample,
   base_plain, offset }` with the **unclamped** normalized f64 offset sum
   starting at zero in ascending track-slot order. No mapping back to plain,
   smoothing or pre-application by the engine. Discrete steps bypass this path.
2. Each (scope, `Destination.id`) owns one `Matrix`. `evaluate` starts the
   accumulator at that offset and adds matching internal slots 1…16 in order,
   widening operands before `(source * depth) * via` in f64 (absent via=1).
   Never group by sign, reassociate or clamp partial sums. At exact zero total
   pass through the original base bits as the target. Otherwise inverse-map
   base, add total, clamp once to [0,1], apply forward taper once. Example:
   200 Hz log cutoff +1 external −0.75 voice gives 1124.68265038 Hz.
3. Forge owns one plain linear ramp per destination. Initialize to first target;
   on target change start at preceding output and take step 1/N this sample,
   N=round(rate × 0.005), ending at the exact target on step N. Zero duration
   snaps. Identical targets do not restart. No extra ramp in DSP or host.
   Preserve ramp and feedback state across host blocks and compatible swaps.
4. Snapshot previous smoothed controls for source generation and route depths
   before evaluating any destination; initialize from base at reset. Generate
   current source samples once, then evaluate all destinations and publish next
   controls together. No same-sample recursive reads. Each voice owns private
   source/control history; shared LFOs run once per sample on transport time.
   Reject voice-dependent source **or via** into any global LFO control, even
   transitively through macro/depth routes. Compiler propagates voice scope to
   fixed point through routes and dependencies (including feedback); reject
   before activation. Only constants, transport-global LFOs and track-global
   controls are shared. Wheel/bend/pressure are voice-local unless proven global.

## V5 gate and renderer ownership

The manager owns lane bindings, held order, pitch/glide and allocation. Renderer
owns DSP and fades. Consume one `Gate` synchronously per edge before processing
the next. `Start` binds a fresh `(slot,generation)` and carries the note to seed,
velocity and lane. `Release(id)` detaches that lane immediately and gates off
only that generation; release DSP stays live until ENV1 completion or steal.
Reusing a lane never identifies the old release by key. In mono use last-held
priority; `Retarget` preserves slot, updates note and pitch, retriggers envelopes
only if requested (mono yes, overlapping legato no). Releasing the top note may
retarget the previous held note. Unbound offs are `None`.

Set `glide(id,seconds)` before `advance` each sample. Apply live changes to
remaining travel using normalized progress (zero snaps). Visit each active ID
once in slot order; buffer ≤32 ENV1 `(id,level,finished)` reports and call
`feedback` after traversal. Ignore stale generations. Allocate free slots first;
on `Start` with `stolen`, detach victim, replace that slot's `Fade` with its
last mixed stereo output **including residual**, then reset DSP. Crossfade to
incoming over N=ceil(rate/1000) samples, incoming weight k/N for k=1…N. One
residual per slot survives even early envelope completion. A repeat steal uses
the last emitted sample again, never another bank.

## V4 grid and M7 handoff

Continuous shapes use fractional tick. Discrete transitions use half-open
intervals with the new value at the rounded absolute boundary frame (nearest,
half away from zero), via `Clock.frame`. For exact musical queries (`None`)
use the tick directly. At 140 BPM/48 kHz, advance a 1/8T square at frame
6857 even though its inverse tick is below 320. Never sum rounded periods.
V8 must compare these edges against the actual project time map at all blocks.

M7 owns the coordinated schema, registry, CLI and persistence extension before
enabling `lfoN.pattern`. Until then reject the key. Reserve a structural,
unsmoothed optional object `{mode: reset|continuous, steps: [{length,rate}]}`
of 1–32 steps per LFO (default absent, reset mode). Length and rate are sync
division tokens excluding free; rate also admits `hold`. Closed objects,
unchanged total patch cap. Help: “Change clock division by musical step.”
Waveform steps remain separate. M7 compiles prefix tick/cycle sums and loop
totals off-thread. At an absolute position select a step by bounded lookup.
For reset use cycles since the current running step began; for continuous add
full pattern repetitions and prior running steps. Hold freezes previous end
phase (initial phase if first), accumulating zero. M7 supplies resolved
`Clock.pattern = Some(PatternPhase {cycle, fraction})` with fraction [0,1),
including phase offset and fine once. This supersedes V4 rate and phase math;
cycle addresses random outputs. Require fixed fine during patterns until a
seekable integral exists. No retrospective iteration on the callback.

M7 gate: save/reopen four beat steps 1/4→1/8→1/8T→1/16 at 140 BPM; seek to
tick 2000 in step 3 and compare sequential output (fraction 0.25, continuous
cycle 3, reset cycle 0). Also test a fractional-cycle boundary and held step.
Keep A1 (150–2000 Hz, P90−P10) separate from J1 (200–2000 Hz, peak-to-trough);
J1 ±2% at 140/150 BPM is distinct from preset ±3%.

## One compatibility print per Forge track (V8/V9)

Use a dedicated track: reject unrelated audible audio or hosted instruments.
Its only ordinary clip is a stereo float backing WAV with its own stable ID,
normal media reference, start and source offset zero, unity gain and no fades.
It has **no** `org.rizzdaw.pattern`. Its `org.rizzdaw.forge-score` extension is
`{version:1, device:<DeviceId>, clips:[...], renderKey:<BLAKE3 hex>}`.
Each entry is an original editable clip record with stable ClipId, name, color,
absolute start and length in ticks, source offset in frames and native rate,
gain, both fades and shape, pattern v1 payload and original passthrough.
Keep array order on ties. They never enter the ordinary audible clip list.
Retain original media IDs and references in the document media map. Limit to
256 entries, 4096 notes total, 128 KiB per entry and 1 MiB for the entire
score (UTF-8 before parsing). Validate IDs including nested records.

Print from origin through latest note-off plus a fixed 30 s tail budget;
round clip end up to a whole project tick and pad the WAV to that boundary.
Include the shared instrument, all note overlaps, releases and internal FX,
before track inserts, fader and transport fades. Reject rather than truncate
if voices or audible FX tails remain, duration exceeds 3600 s or WAV payload
exceeds 2 GiB. RenderKey hashes canonical ordered score data excluding the key,
patch, tempo/map, sample rate, all instrument automation, macro mappings and
values, external modulator graphs and their upstream inputs, and renderer
revision. Recompute off-thread before each save. Any change, missing media or
content mismatch requires a fresh verified print; fail save on error, keeping
the previous document. Publish immutable media before atomic document replace.

Old readers, disabled slots and unsupported documents play only the WAV.
Supported enabled slots with a matching device and intact wrapper play only
the embedded score. Preserve unsupported versions opaque and inactive, never
rewrite their extensions. Warn and use audio if a legacy edit changed wrapper
placement or trim; do not silently reinterpret it as a score edit.

V8/V9 fixture: overlap two trimmed clips with distinct IDs and equal keys,
release both into a shared tail. Save, change only cutoff automation, save
again: key and audio must change. Old reader must play the new print exactly
once through the tail. Resave there, reopen in new reader and compare both
clip records, automation and live render to pre-resave; verify no doubled WAV.
Repeat with a future extension version and compare opaque JSON and WAV hash.
