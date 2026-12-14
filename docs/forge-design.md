# Forge V0 — native track instrument

Decision for T-216, pending Astra review. [Slot CR](changes/CR-draft-T-216.md)
and [patch schema](schema/forge-patch.schema.json). One instrument per track,
before inserts, identified by DeviceId. The patch is device state; overlapping
notes share voice allocation, macros and automation across clip boundaries.
No change to Inspire or to plans with no Forge slot.

## Compile and render (V8)

Decode `org.rizzdaw.forge-score` v1 (same note payload as pattern v1, max
128 KiB per clip) off-thread. Factor the pattern decoder so `instrument.rs`
accepts that payload and reuses Score's sorted edges and indexed chase lanes.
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
controls are linear unless marked log, smoothed over 5 ms in normalized space
before matrix evaluation. Ratios (r) are unitless, displayed as percentages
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
Add source × depth × optional via to normalized destinations then clamp once
and taper. Use previous-sample modulation for source and slot-depth feedback,
initialized to base values. Key source is centered at C3, missing controllers
are zero. Global sources use shared state, per-voice destinations private copies.

V9: cap raw patch before parsing at 128 KiB UTF-8, reject duplicate keys,
unknown fields, nonfinite numbers, duplicate slots, unknown table IDs and free
origin with sync. Return exact field paths before mutation. On project load
preserve unknown extensions and unsupported versions opaque and inactive.

Print backing WAVs off-thread on score, tempo or patch changes before verified
save. Keep normal media references and only the Forge score key, **not**
`org.rizzdaw.pattern`: old readers would otherwise synthesize over the print.
For shared tails or overlaps use a consolidated pre-insert track print including
tails, retaining original clip placement in the score. Live plans consume the
score and suppress its print; disabled, absent or unsupported slots play only
the print. Test old-reader playback and re-save, then reopen on a new reader
and verify unknown data survived and the signal is not doubled.
