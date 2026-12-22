# RizzDSP and Forge: what can move into `manifold-pack-rizz`?

**Start with a native, opt-in Gain/Pan and Filter pack.** These wet processors
can already be instantiated without a document, device driver or render graph.
Keep one Rizz-owned implementation and reference renderer. A pack should bind
that implementation to host ports and events. **Forge needs a separate cut:**
its components live in DSP but its playable instrument is `ForgeNode` in the
engine. Pulling the whole engine into a pack would bring media and plugin hosting
with it. WASM is a later target, not a prerequisite for native evaluation.

## Reproduce the inventory

RizzDAW `ee600babe1a9a308b0abed93d3bb859ca22a909f`, from the checkout root,
Python 3.11+ (stdlib `tomllib`; measured with 3.13.5):

```sh
python3 -B tools/renderer_lab/dsp_boundary.py
python3 -B tools/renderer_lab/dsp_boundary.py --files
```

The [tool](../../tools/renderer_lab/dsp_boundary.py) emits JSON to stdout.
`--files` adds the first matching line per marker per file under `crates/`.
Here **C**, **D**, **E**, **P** mean `crates/rizz-{core,dsp,engine,persist}/src`
respectively. Counts are files containing a token, not occurrences.

| Rust sources | Files | Physical lines | `rizz_core` | `ParamBlock` | `Processor` |
|---|---:|---:|---:|---:|---:|
| C | 13 | 7,311 | 0 | 1 | 1 |
| D outside `forge/` | 49 | 17,010 | 32 | 31 | 29 |
| D `forge/` | 21 | 7,369 | 1 | 1 | 1 |
| E top-level `forge_*` files and subtrees | 18 | 8,826 | 12 | 0 | 0 |

The registry has **21 ungated + 3 feature-gated** descriptor arms, **2**
clocked and **4** key-capable (Pump overlaps). Forge declares **394** scalar
slots, **7** node destinations and **14** external session slots. These are
different interfaces, not three estimates of the same count.

Scope: working-tree `src/**/*.rs`, including tests, oracles and inactive
features. Token scans truncate at `//`; strings, block comments, aliases and
macros can mislead. The registry checks match the current source spelling;
they don't evaluate Rust constants or Cargo features. Dependencies below are
direct `[dependencies]` keys. No build, binary-size, audio, allocation,
deadline or target-support conclusions follow from these counts.

## Source boundaries and ownership

* [DSP manifest](../../crates/rizz-dsp/Cargo.toml): `rizz-core`, `rustfft`.
  Forge is unconditional (`D/lib.rs:32–70`); `forge-contracts` selects a test
  harness, not the synth. No direct engine, UI, plugin or audio-I/O dependency.
* [Core manifest](../../crates/rizz-core/Cargo.toml): `serde`, `thiserror`,
  `uuid`. `C/lib.rs:18–35` includes edit/undo, IDs, document, validation,
  engine/plugin APIs and time alongside the two needed contracts. Even
  `C/processor.rs:13,74–84,129–138` knows document `ParamValues`. Keep the
  document conversion on the DAW side. `BuiltinKind`, track identity and
  project time are additional dependencies beyond parameter metadata.
* [Engine manifest](../../crates/rizz-engine/Cargo.toml): 11 direct entries,
  including `rizz-media`, `rizz-plugin-clap` and `rizz-score-wire`. Separate
  prepared synthesis from document binding, score compilation, compatibility
  prints, graph/PDC, transport history and live input policy. See
  `E/forge_score.rs:1–20`, `E/forge_print.rs:60–150` and
  `E/forge_node/lanes.rs:1–7` (even lane parsing knows `Track` and JSON).
* **Proposed ownership:** Rizz maintains kernels, tables, descriptor semantics,
  preset compatibility, reference vectors and the portable renderer. The DAW
  owns file migrations, automation intent, scheduling, routing and fallback.
  The pack owns registration, capability checks and lossless translation.
  Manifold owns its general node/graph contracts. Keep upstream separately
  pinned and attributed per [Level 3.5](level-35.md); the workspace is
  `publish = false` and the three crate manifests specify MIT OR Apache-2.0.
  Distribution and dependency review are separate decisions.

### Effects: algorithm versus host requirements

`C/document.rs:537–564` gives the durable `builtin.*` strings. Compare
`D/lib.rs:88–175`: a nonempty table does **not** guarantee `create_builtin`
works. Only 19 of the 21 ungated kinds use that ordinary factory.

| Family (files under D) | What travels together / what the host must supply |
|---|---|
| `gain_pan.rs:12–62,142–202`, `filter.rs:360–562`, `equalizer.rs:1–10`, `imager.rs:1–6` | Constant-power stereo balance (centre ≈0.707 each), invert before mono, linear-amplitude gain ramp; seven-mode RBJ biquad with persistent 16-sample update phase; eight-band state-variable EQ; mid/side imaging. Keep `util` and `smoother` timing. |
| `compressor.rs`, `gate.rs`, `de_esser.rs`, `multiband.rs`, `squash.rs`, `limiter.rs:1–17` | Linked soft-knee compression, hysteresis/hold, band attenuation, LR4 splits, upward/downward compression, 4× detector with 128-frame lookahead. Shared `multiband::dynamics` helpers. Compressor, Gate, Squash and Pump accept aligned borrowed stereo keys (`key.rs:36–72`); never sum key into main. |
| `delay.rs:1,207–218`, `chorus.rs`, `flanger.rs`, `phaser.rs`, `reverb.rs` | Echo lines, dual-voice chorus, swept comb/all-pass and eight-path feedback network share line/LFO helpers. Delay's `bpm` is plan-supplied, excluded from automation (`E/plan.rs:1758–1768`, `E/automation.rs:251`). |
| `saturation.rs`, `distortion.rs`, `shaper.rs:1–21`, `crush.rs:183–222` | Shared drive/tone stage; oversampled shaping keeps 40+80 frames across modes. Pass Crush a deterministic `u64` seed; DAW derives it from track UUID bytes, zero for master (`E/adapters_impl.rs:34–55`). Move `create_observed`'s `TrackId` mapping out. |
| `clocked.rs:23–81`, `pump.rs:1–14`, `auto_filter.rs:1–26` | Tempo gain curves or key trigger; ZDF filter with LFO/follower. Use `Effect::new`, contiguous latency-aligned sample positions and tempo, split at jumps, skip negative padding. Keyed Pump takes the keyed path instead of the clock path; clockless Pump can return unity (`E/automation.rs:338–393`). |
| `freq_shift.rs:1–4`, `transient.rs:1–3`, `formant.rs:1–4` | `nl2-effects` only: Hilbert FIR (128 frames through 96 kHz, 256 above), peak/baseline transient shaping, vowel/comb processing. Reserved IDs must remain unavailable when disabled. |

### Two parameter and serialization contracts

**Effects.** Bind `(type string, key)` to a descriptor index off-thread. Keep
name, unit, min/max/default, linear/log/dB taper, smoothing ms and ordered
choice tokens (`C/params.rs:45–74,99–147`). `ParamValues` is a keyed plain
`f32` map (`C/document.rs:356`); `P/mapping.rs:315–354,593–648` writes known
integer choices as tokens with a codec, accepts numeric values and preserves
uninterpreted data separately. A block snapshot cannot replace a project
round trip. Leave `.rizz` and `.rizzpreset` to persistence (`P/preset.rs:48–55`).

`C/processor.rs:16–138` fixes the slot order and length at allocation.
`from_values` defaults missing keys, clamps and rounds choices. `new(len)`
zeros, **not** defaults. `set` ignores non-finite writes but does not clamp;
bad indices can debug-assert. Independent relaxed `AtomicU32` float bits do
not commit a multi-control gesture atomically. Validate batches before
publication; use prepared scratch for timed overrides, never write automation
back into the base block. Preserve per-sample targets and internal smoothing
without double interpolation (`D/util.rs:20–38`, `E/automation.rs:436–462`).

**Forge.** `D/forge/mod.rs:1–19` reuses `motion::lfo` and `zdf`; the LFO in
turn imports `forge::Seed` (`D/motion/lfo.rs:2`). Move the seed type with
shared modulation before isolating Forge. Only `D/forge/fx.rs:1–24,194–260`
directly imports core inside this subtree: a separate four-slot, seven-kind
post-voice chain. Its existence does not establish activation in `ForgeNode`.

* `E/forge_node.rs:105–165,591–635` assembles two wavetable oscillators, two
  filters, three envelopes, four LFOs, eight macros and up to 16 routes;
  1–32 voices, 44,100–192,000 Hz, at most 4,096 compiled notes. Pass prepared
  banks and notes, not a score document. `D/forge/params.rs:1–88` uses dotted
  keys and plan-local `ParamId`. Only `filter{1,2}.cutoff`, `osc{1,2}.pos`,
  `osc{1,2}.level`, `glide.time` form the render prefix (`forge.` on node
  addresses). Plain automation differs from normalized continuous patch values:
  cutoff `x` becomes `20 × 1000^x` Hz (`E/forge_patch.rs:405`).
* `C/document.rs:993–1011`, `P/mapping/native.rs:9–84`: `org.rizzdaw.forge`
  holds version, ID, enabled and a patch **object**. Validate [patch v1](../schema/forge-patch.schema.json)
  (128 KiB, `set`, optional `route`) with the worker binder, not just schema:
  e.g. the schema permits `macro1` as a destination but `control_id` rejects it.
  Never regenerate controls from a preset label or substitute a missing recipe
  (`E/forge_patch.rs:22–45,276–339`). Keep unsupported data opaque and use a
  verified backing where applicable; live MIDI may have none.
* External session v1 instead carries a patch **string**, normalized parameters
  (up to 14, missing suffix filled from patch defaults) and optional recipe
  identities. Absence means legacy; malformed/mismatched identities fail
  (`E/forge_live.rs:40–57,703–770`, `D/forge/recipes.rs:19–34`). Neither format
  persists a voice, smoother, dense route index or heap image.

## Minimum pack contract and extraction order (proposed)

1. **Freeze a native reference.** Pin revision, feature set, stable type/port/key
   IDs, ordered descriptor snapshots and state versions. Register Gain/Pan and
   Filter first: stereo in → stereo out; advertise a separate optional stereo
   detector port only for keyed effects. Forge is a source with timed events
   and stereo output. Validate state, layout and budgets before activation;
   reject unsupported mappings with a reason. Require `set_sample_rate(rate,
   max_block)`, `reset`, `latency_samples`, explicit tail/drain policy,
   planar `f32` processing (effects in place, instrument overwrites) and
   off-thread destruction. `Processor: Send` provides no `Sync` or generic tail
   guarantee (`C/processor.rs:141–194`). Resolve the [node threading mismatch](transactions-and-sync.md)
   before admission; no blanket unsafe `Sync` or callback mutex.
2. **Isolate contracts before widening the registry.** Extract descriptor math,
   fixed parameter reads, smoothing and wet kernels behind the frozen core
   facade; keep atomic sharing, key-map conversion and identity on the host
   side. Preserve existing callers; integrator review per SPEC §3.7 for public
   changes. Add one key, latency, seeded and clocked case before advertising
   those capabilities. Require sample offsets with deterministic ties and
   split equivalence, not block-rate approximations.
3. **Prove single ownership.** Prepare processors, scratch, alignment and dry
   delays off RT. One audio lane mutates each instance. Host owns bypass once:
   dry history advances, wet stops while disabled, dry covers the first L
   frames on re-entry (`D/latency.rs:77–137`). Preserve history and processor
   state for compatible identity/kind/rate/block/owner swaps. Scrub and count
   non-finite outputs; defer replacement on retirement pressure. No allocation,
   last-reference drop, locks, I/O, logging or panic on RT, including rejection
   (`E/render.rs:196–266,530–560`, `E/plan.rs:1778–1786`, SPEC §4.1).
4. **Extract the canonical Forge render loop once.** Separate worker patch,
   recipe and rate-pattern binding from prepared lane evaluation and synthesis.
   Provide absolute positions, lossless timed note identity/velocity, expression,
   sustain, release and panic. Distinguish live gates from score chase and
   offline prefix replay. Preserve `(slot,generation)` feedback, fades and
   compatible state swaps (`D/forge/voice.rs:20–60`, `E/forge_node.rs:1390–1421,1469–1527`).
   Prefer the single-owner model (`E/forge_studio.rs:1–15`) over exporting
   raw generation pointers. Verify [voice cases](plugin-voices.md), preset
   recall, rejected swaps, guarded heap counts, tails, partitioned PCM and
   deadlines against the [lab baseline](README.md). Unsupported projects stay
   on the reference path; never silently substitute unity or silence.

### WASM feasibility checks still required

* `Cargo.toml:76–82`, `Cargo.lock:4519–4528`, `C/ids.rs:33`: UUID v4 brings
  randomness. Check the target-specific entropy backend for bare wasm32;
  lockfile JS entries don't prove it works. Prefer host-assigned IDs. Check
  32/64-bit atomics and shared-memory requirements (`C/engine_api.rs:26`,
  `D/pump.rs:184`, `D/auto_filter.rs:417`, `E/forge_live.rs:479–484`). A
  single-owner worklet can consume bounded messages instead of sharing Rust
  `Arc`s or assuming native threads.
* Budget linear memory and stack before activation. `D/forge/tables.rs:4–21,249–301`
  plans FFTs and builds immutable mips off RT. The 4 MiB threshold is for the
  polynomial representation only; the sample fallback can occupy
  `256 × 11 × 2048 × 4 = 22 MiB` per maximal bank before scratch or overlap
  (derived bound, not measured usage). Keep FFT preparation away from rendering.
* Rust slices, trait objects and atomics are not a WASM ABI. Specify versioned
  buffer offsets, lengths, quotas and error codes; preallocate, prohibit memory
  growth or host callbacks that allocate during render. Check math/FFT and SIMD
  differences, irregular quantum sizes, traps, memory high-water and deadlines
  separately on each target. No WASM build or Manifold interoperability test
  was performed for this inventory.
