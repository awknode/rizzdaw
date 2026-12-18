# K4 · Synth pattern v2: slides and note expression

## Status

Draft, 2026-12-15. Owner pre-approved the scope. Independent review and
contract-owner approval/numbering are pending. This proposes a clip extension;
it does not authorize changes to public `rizz-core` types or claim runtime support.

## Reason

[T-295 / K4](../next-level/k-compose.md#k4--slide-notes-and-per-note-expression-pattern-v2-astra)
needs an editable transition between two notes and two independent expression
curves. A global glide knob or track automation cannot distinguish simultaneous
notes. Keep the score authoritative across linked edits, print, freeze and
reopen (CR-002, CR-014, R-FILE-04, R-RT-01 through R-RT-04).

## Old behaviour

At `800e9fbf`, `apps/rizzdaw/src/studio/pattern.rs` wraps a synth recipe as
`{"version":1,"instrument":"synth","midi":…}` in `org.rizzdaw.pattern`.
The inner `midi` is independently versioned **1**. `apps/rizzdaw/src/midi.rs`
and `crates/rizz-engine/src/synth.rs` expect seven MIDI fields and four fields
per note. `SynthBudget::parse` returns an optional frame count, ordered notes
and Tone. It rejects Forge score wrappers as direct synth clips. The instrument
and Forge score compilers also consume this parser. The latter reconstructs
original clips from score entries. Adding fields to v1 would break readers.

## New behaviour

### Read and write contract

[Schema](../schema/pattern-v2.schema.json) and [slide example](../schema/pattern-v2-slide.json)
describe the **value** of the existing clip key, not an entire clip. All
requirements below supplement the schema. The only new version pair is
**outer 2, inner 2**, instrument `synth`. The original seven fields remain
required. Both versions move together, including in standalone MIDI editor
transfers. Do not infer a version from field presence. Only the explicit
`read_inner_midi(bytes)` editor entry accepts a bare MIDI object. Check its
raw token first, supply the matching virtual synth wrapper for validation,
and return just `midi` on standalone write. Project/clip readers never try
this as a fallback. No standalone opaque import into an editable destination.

| Note field | Meaning |
| --- | --- |
| `start`, `duration` | Source-local ticks at 960 PPQ. Gate `[start,start+duration)`. |
| `key`, `velocity` | MIDI 0–127, 1–127 respectively. |
| `slide` | Optional outgoing `{"time_ms":200}`; integer 1–2000 ms. |
| `pitch` | Optional 1–16 `{tick,cents}` points; −2400…2400 cents relative to the played key. |
| `pressure` | Optional 1–16 `{tick,value}` points; 0…127, normalized by 127. |

Missing slide means ordinary articulation. Absent curves contribute zero.
For each curve independently, ticks are integers relative to **this note**,
strictly increasing in `[0,duration]`. Linear interpolation, first/last value
held outside the knots, one point constant. A point at duration defines the
left-limit shape; never send an update to a released/reused note at its off.
An explicit flat zero curve is authored data. No nulls, empty arrays for
curves, booleans for numbers, extra fields, alternate tuple forms or implicit
sorting/repair. Empty `notes` is legal. Do not reorder the stored note array.

### Admission at the wire

1. Inspect received UTF-8 **before** conversion to `Value` or DTOs, including
   decompressed projects, external recipe/import paths and raw in-memory
   passthrough before save. Use `rizz-score-wire` style borrowed spans.
   Detect duplicate decoded keys (including `\u` spellings) along the owner
   path, identities, pattern key, and recursively inside the recipe. Inspect
   all candidate occurrences before choosing a version; a last v1 cannot
   mask an earlier v2. Include `org.rizzdaw.freeze` and each
   `org.rizzdaw.forge-score.clips[i].passthrough` source. Reject conflicting
   live/frozen/wrapper ownership. Unrelated vendor subtrees are not recipes.
2. Bound the v2 token to 1,048,576 bytes, counting internal whitespace and
   escapes. Keep the synth's 1 MiB complete clip metadata cap and Forge's
   tighter 131,072 bytes per encoded source, 1 MiB per score, 256 sources,
   4096 notes per score. Check raw and resulting compact bounds; restrict
   serializer-introduced pretty growth by compacting only admitted tokens,
   never compact an oversize input to make it admissible. For a direct live or
   frozen clip the complete limit is the encoded CR-002 **extra fields object**
   (including keys, braces and vendor fields, excluding modeled clip fields).
   On disk these fields are flattened: count `{` and `}`, raw extra key through
   value spans including colon whitespace, and one comma per additional field.
   In memory also check actual passthrough bytes. For Forge apply the same
   inner check inside the tighter **whole entry** and score bounds above.
   Count containers only, root object depth 1: max 16 in any candidate pattern
   token (including opaque), 32 in its extra fields object, 64 in the enclosing
   K4 project including nested scores. Standalone MIDI counts the virtual
   wrapper toward depth and the compact wrapped byte cap. Check before variable
   allocation. Do not impose these new caps on v1-only projects.
3. Require plain decimal JSON integer tokens `0` or `-?[1-9][0-9]*` within
   schema ranges (at most six characters including sign). Reject `-0`,
   exponents, fractions, overflow and nonfinite values before conversion.
   JSON Schema alone treats `2.0` as integral. Validate 1–64 bars, at most
   4096 notes, `start < bars*3840`, then `1 <= duration <= bars*3840-start`.
   Validate curve bounds before interpolation. Resolve `tone` with the real
   Inspire catalog and `Tone` decoder; a patch merges only known overrides
   into an editable preset. Classic string tones cannot take patches.
4. Apply this disposition in order. Refusal means fail import/open/save
   atomically with owner and path; a bad draft never replaces its source.

   | Received record | Disposition |
   | --- | --- |
   | Invalid UTF-8/JSON, duplicate path/owner/member, excessive bytes/depth, absent or malformed version | Refuse before collapse. |
   | Unique outer integer 3…4294967295 | Opaque; do not assume the future body has `midi` or apply v2 numeric rules to its payload. |
   | Known 1/2 wrapper and conflicting inner version | Refuse. Valid 1/1 stays on the original path. |
   | 2/2 with extra field (including a note or patch field), invalid ranges, unknown enum or invalid slide | Refuse; v2 is closed, never strip the field. |
   | Otherwise valid 2/2, well-formed preset name missing from this catalog | Opaque, including an unknown name with structurally valid partial overrides. A known noneditable Classic with overrides is invalid. |
   | Fully validated 2/2 including Tone | Editable. Apply the write rule below. |

   Opaque means preserve the exact token bytes alongside its owning path;
   no semantic edits, conversion, normalization or live interpretation.
   Use verified compatibility audio or warn and leave offline. Allow unrelated
   saves only if reinserted bytes and ownership verify on reopen; otherwise
   refuse before replacement. A `Value` alone cannot establish this. This is
   a project reader policy; the strict editable validator rejects opaque input.

### One slide rule

Stable-sort **indices** by `(start, original ordinal)` for inspection. For
each marked source A, B must be the immediately following onset in the same
pattern, with exactly one note at each of A's and B's starts and
`A.start < B.start < A.off`. Reject an ambiguous, dangling or touching slide.
No chord tie-break by pitch, cross-clip pairing or wrap. A→B→C is allowed.
The outgoing flag does not extend a gate. B need not remain overlapped for
the entire glide. At B's attack, retarget from the current base pitch to B's
key, linearly in semitones for `time_ms` of real time independent of interval
or tempo. B's curves take over at its attack; add pitch after base glide.
A's subsequent off does not terminate B's glide. Another retarget or release
interrupts it; use normal held-note priority on fallback, never invent a
reverse slide. If a new explicit slide interrupts one, start at the current
base pitch. Missing slide uses existing patch behaviour, including patch glide.

### Stable identity before the first destructive operation

1. At `3751c994`, `RackChain::layer` filters temporary JSON before synth
   parsing. For v2 validate the **whole** authored clip, assign original
   ordinals in wire order and bind A→B before this split. Pass validated
   tagged rows to layer selection; transpose and reject out-of-range rows
   as today. Keep the binding separately. Never reparse A→C from a filtered
   copy missing B. Scope identity to `(track, clip instance, layer, original
   ordinal)`; linked repeats have distinct clip IDs.
2. `Chain::transform` borrows untouched inputs for empty chains. Otherwise
   carry an internal `(Note, parent, emission)` through the existing stable
   onset sorts and `transform::stage` count/fill passes. For each actual output
   in the fill pass use its zero-based **pre-sort emission index within the
   stage** as the new emission tag, with the original parent. Never use these
   tags as sort keys, seeds or random draw indices. Keep K5 counters, pool
   order and skipped emissions unchanged. No tags in saved JSON.

- Scale, Velocity and Humanize keep the parent. Each Chord voice and Ratchet
  hit inherits its parent. Each Arp emission inherits the actual selected held
  note, including octave copies and each chord-mode member. Dropped emissions
  carry nothing. Curves restart per emitted gate: evaluate the original curve
  at `elapsed * original_duration / emitted_duration` in local tick units.
  Use checked wide rational arithmetic, no repeated point rounding through
  multiple stages. Share immutable curves by index; do not clone points per hit.
- Count survivors **after the last K5 stage, before sample conversion or
  placement**, per layer. Fan-out pruned back to one counts as one. Project
  a slide only if A and B each have one surviving emission and still
  form that unique adjacent overlapping pair in the transformed clip. If
  expansion, reordering, removal or a shortened gate invalidates the pair,
  leave the generated gates ordinary and report an inactive slide in preview.
  Do not transfer it to another parent. Preserve the authored pair on disk.
- Transform the entire untrimmed source once. Retain original tick anchors,
  independently round absolute endpoints per SPEC §3.1, subtract the same
  base and apply the exact sample trim. Resolve curves on the source clock;
  never restart on block, trim, seek or partial export. Chase elapsed glide
  and expression, including a source off before the visible window. Off before
  on at ties; initialize new expression on the new note identity. Keep existing
  per-stage, pre-trim aggregate and lane ceilings. Reject over-budget plans on
  the worker; charge new side tables explicitly (≤32 knots per source note,
  ≤131072 knots per pattern, proposed ≤524288 stored knots per plan).

Keep note and handle as one row through placement, filtering and lane assignment.
The editor instead issues stable draft IDs at load (fresh IDs for inserts and
copies). Recompute candidate pairs after each gesture and compare **IDs** to
the pre-edit bindings. A newly inserted C between A and B must not silently
become A's target. Require explicit retarget or clear for changed/lost pairs;
copying both ends remaps the pair together. Validate before committing the
single undo step; restore bindings on undo. Reorder alone is harmless.

### Bounded Forge transition plan

Before `Score::place` can discard A or clamp B, keep the uncut signed frame
interval `[u,v)` for every emission. Use `SynthBudget::parse`'s absolute
rounding and `u = frame(clip.start) + relative_on - src` (likewise off),
checked in wide integers. Reject nonpositive spans. At sample `s` the curve
coordinate is `clamp(s-u,0,v-u) * authored_duration / (v-u)`. Compare integer
cross-products for knot selection; interpolate once in f64. This defines
fractional knot times without rounding each knot or scaling the curve twice.

Compile a forward table on the worker, at most one segment per target row:
`(source ID, target ID, u, D, from, to, stop)`. At B's **uncut** attack `u`,
`D = (rate*time_ms + 500) div 1000` in u64. Use
`from + (to-from) * clamp(s-u,0,D)/D` in f64, exact endpoint at `u+D`.
The B sample has elapsed **zero**, even though V5 normally advances first.
Override the visited base and keep the voice manager's underlying base in
sync for the next retarget. The override holds the target after D until
interruption or off. A's off does not interrupt. For B→C, evaluate B at C's
attack once on the worker and store that base as C's `from`; do not recurse
at playback. No bend is baked into `from`.

Initial supported subset: isolated Legato chains. The first source starts
from rest at its key with no incoming glide (legato-only after silence or
provably zero ordinary glide). Require a unique foreground transition and
no outside gate, cross-clip priority change, retrigger or held-note return
before the next explicit attack or final target off. Sweep gates in playback
order, including the trimmed-away source prefix. If pitch history depends on
ordinary modulated glide, priority interference or stealing, **disable the
affected chain for the entire plan**, report `slide_history_unsupported` and
use ordinary patch articulation consistently, including seeks and prints.
Do not guess an earlier pitch at a discontinuity. A surviving B may resume
without A only as a planned trim/chase continuation. A delayed real retarget
must match the scheduled source, destination, lane generation and frame.

Index precomputed segments by target row. Chase via one binary lookup per
lane (≤32), reconstruct held order from uncut starts, then install current
base and curve phase after the existing zero-glide chase step. Evaluate at
most 16 knots per curve; no prefix DSP or replay of earlier slides. For a
real off freeze the last sounding base, bend and pressure through the tail;
clear on slot reuse. A held-note return uses ordinary articulation and resumes
the returning note's original curve clock. Initialize both matrix values on
every attack/retarget, explicitly zeroing absent fields (`Sources::note` is
insufficient). Swap only compatible transition tables; otherwise rechase.

### Instrument delivery (implementation required)

- **Inspire:** validate v2 then run the same note/Tone path as for those base
  notes in v1, including any K5 processing. Ignore expression for sound only.
  Freeze/thaw keeps the full recipe; linked copies must have compatible source
  recipes and complete native frame schedules before sharing a print.
- **Forge:** use V5 `Mode::Legato`, not a silent patch mode change. Apply a
  slide only when the current held voice is A and B actually retargets it;
  report incompatible modes. `forge/voice.rs` already retargets without an
  envelope restart in Legato, but constant-rate scales time by interval and
  `forge_node.rs` writes `glide(id, slot.values[6])` each sample. Add a
  generation- and transition-scoped constant-time override that wins over
  both until that transition ends, then resume patch control. An ID alone
  is insufficient because retarget can retain it. Apply cents / 100 to the
  voice pitch, expose cents / 2400 and pressure / 127 to the Bend and Pressure
  matrix sources. Preserve existing finite/frequency guards. Clear on steal,
  replacement and reset; reconstruct on chase (currently glide can
  be forced to zero). Include expression, provenance-relevant ordering and
  policy revision in active compatibility/print keys only. Keep live, offline,
  freeze, rack dispatch and verified reprint on one prepared schedule.
- **Hosted:** `rizz-plugin-clap/src/processor.rs` currently queues only On,
  Off and global Parameter events. The VST3 bridge uses zero note tuning.
  Dynamic pitch/pressure needs adapter work: negotiate per-note tuning and
  pressure, address the actual port/channel/key/note ID, send initial values
  with each on and interpolate via bounded sample-offset events. For channel
  pitch bend fallback require explicit mono operation, exclusive channel,
  known supported bend range and no overlapping independent voices (including
  audition). Reset to center on release, stop, seek and handoff. Never send
  global parameter steps as a substitute. Unsupported capabilities/ranges
  require a visible diagnostic and preservation of the data. Slide is a Forge
  legato instruction; hosts receive the ordinary notes plus supported curves.
  Budget against `instrument.rs`'s 4096 events/block including existing steps,
  on/off, reset and chase. Preflight worst-case density including block splits;
  reject unsupported loads rather than relying on silent queue saturation.
- Compile and bound tables off RT. Use fixed lane cursors in process, no JSON,
  allocation, locks, logging or I/O. Invalidate incompatible state on swap,
  preserve unchanged states and reserve space for note-offs before modulation.

### Hosted delivery profile (proposed, opt-in per destination)

Default capabilities at `3751c994` are **none** for these new dimensions.
`InstrumentEvents` addresses port/channel zero; VST3 `Notes::push` has its
own bounded list and zero tuning. Require an adapter report at prepare time:
port/channel, stable note-ID support, supported dimensions, range, conversion,
same-frame ordering, sample offsets, and capacities for each queue. Require
an actual expression receiver: CLAP tuning uses semitones (`cents/100`) and
pressure `value/127`; VST3 needs discovered note-expression type IDs and a
verified normalized mapping for that instrument. Static note-on tuning is
insufficient. Reject requested expressive playback with owner/dimension and
`expression_unsupported` if unavailable. Keep source editable; explicit user
bypass can audition plain gates. Never infer support from the format alone.

- For exclusive mono pitch only, map `x=cents/range_cents` in [−1,1] to
  `8192 + round(x * (8192 if x<0 else 8191))`, ties away from zero. Reject
  an unknown/nonpositive range or out-of-range knot. No pressure substitute.
  Block keyboard audition on the reserved channel (`mono_channel_busy`);
  require an idle channel before checkout. Do not switch modes mid-note.
- For each authored dimension send the current value at attack/chase, then
  at absolute song frames divisible by 16 strictly inside the gate. No
  re-phase on callback splits; a chase on a grid frame sends one value.
  Use sample-and-hold. Bound error by 15 frames of the maximum absolute
  segment slope plus adapter quantization: require ≤1 cent and ≤1 pressure
  unit, else `expression_too_steep`. This conservative profile deliberately
  refuses faster shapes. Measure **emitted** durations after K5. Exclude
  gate discontinuities, which have exact initial/reset events.
- At one offset: parameter steps, old offs, mono center, new mono bend,
  fresh-ID ons, then per-ID initial tuning and pressure and surviving updates
  in lane order. No update at off. Hold immutable reconciliation tokens in
  `Player.held` (owner, layer, clip, parent, emission, gate and worker-computed
  content digest covering curves, uncut phase and capability mapping). Never
  dereference an old plan index. Changed token, lane or jump means release
  and fresh attack with current values, even on expression-only edits.
- Preflight per instance with a sliding maximum over configured block length
  `L`: charge all gates, step events and mono resets, initial values plus
  ≤`64*ceil(L/16)` continuing events for 32 two-curve lanes. Reserve 256
  keyboard transitions once per block. Per discontinuous segment add up to
  32 offs, 32 ons, 64 initial values, one mono center, one extra 64-event
  grid rounding allowance and one chase step per parameter ID. Count the
  first segment as discontinuous. Bound segment count using configured loop
  length (at most `1+ceil(L/loop_frames)` with wrapping). Reserve **another**
  32 offs and one center for emergency drain. Use checked sums in both
  scheduler and adapter units; include queued UI parameters in their actual
  queues. Reject if any queue cannot fit (4096 is a ceiling, not guaranteed
  free space). No per-sample event materialization.
- A transport change can violate the bound. Check capacity before each
  segment and atomic same-offset group. On shortage use the reserved drain at
  the first failed offset, clear score holds and bend, suppress new attacks
  for the block, latch `expression_capacity` via a fixed status flag and
  require successful preflight before resuming with chase. Retain keyboard
  accounting separately. Export fails explicitly rather than writing a
  truncated success. Never rely on a silent adapter push failure.

## Compatibility impact

Keep project schema 1, extension names, CR-014 score version and public core
contracts. No global migration pass. Existing v1-only documents stay on their
original readers/writers: no defaults, reorder, regenerated IDs, timestamps,
render revision bump or new keys. Check byte equality against the previous
writer for identical snapshots and options, not arbitrary input formatting.

After full validation, a v2 record with **no** `slide`, `pitch` or `pressure`
on any note (including no notes) emits the exact v1 shape: set **both**
versions to 1 and keep all other fields and order. Promote both only on the
first expression edit. In particular retain the original **JSON value** for
`tone` independently of the validated runtime `Tone`. Do not call its serializer
to downgrade: an explicit `{"preset":"Nova","patch":{"cutoff":0}}` must stay
partial, and an empty patch object must not collapse into a preset string.
Retain raw spans as well where exact opaque preservation is required. Clearing
the last expression field reverses promotion. Apply the rule
to edits, import, standalone export, linked sources, frozen recipes and
project save. Normalize admitted empty v2 at the boundary before snapshot
verification. Never downgrade unknown or invalid records. Compare the same
canonical snapshot on write and reopen; do not mutate undo history on save.

`forge_print.rs` hashes the score including embedded source passthrough.
Canonicalize **before** binding that key and printing. Never rewrite a hashed
source underneath an existing render key. For an externally keyed empty-v2
source verify its original binding and reprint/rekey atomically before
canonical publication or refuse the operation. Preserve CR-014 rejected
bytes. A prior reader may use only compatibility audio or refuse editing v2;
do not promise expression playback there.

Implementation order for independent review:

1. Put token scanning, structural checks and the downgrade decision in a
   worker-only shared wire module below persistence and engine. Keep preset
   resolution authoritative: extract the pure Inspire catalog/codec to a
   shared leaf with engine re-exports, or supply a typed validation hook at
   the application boundary before normalization. Until catalog validation
   succeeds, keep data opaque. Do not add a persistence → engine dependency
   or use the offline Python catalog extraction at runtime.
2. Land the byte-reader and writer guards together, then the shared engine
   parser, provenance and destination support. Exercise saved and reopened
   projects before enabling expression authorship. A reader without the new
   writer must not erase fields on edit. Keep authoring gated until the
   destination can preview the requested behaviour or explain its limits.

## Affected crates and tasks

- T-295 engine lease: `rizz-engine` synth/instrument, Forge score/node/print,
  freeze, K5 transform metadata, `rizz-dsp` V5 and matrix. T-294 must coordinate
  provenance before enabling expression with transforms.
- Integrator: `rizz-score-wire`, `rizz-persist`, hosted adapters, CLI Studio,
  composition, validation, recipe edits, rack layers and print consumers.
  Reject any legacy whole-list replacement that would silently erase expression.
- Flash piano-roll handoff (`apps/rizzdaw/src/midi.rs`, roll and Studio pattern
  adapter): hold expression with each editable note, preserve ties by stable
  local identity. Show outgoing slide target and ms, pitch in cents and
  pressure lanes with local ticks. Enforce 16 knots independently. Move/copy
  curves with notes; preview invalid pairs and out-of-bounds knots before a
  resize/delete. Require explicit correction or clearing, one gesture/undo,
  stale-source checks, freeze and link-group guards. Expose inactive effect
  warnings. Keep unsupported recipes read-only. K6/K7 authors use the same
  encoder; never infer a slide just from overlapping v1 notes.

## Checks to rerun

1. `python3 -B -m unittest discover -s docs/schema -p 'check_pattern*.py' -v`
   checks isolated wire and numerical examples (Python `jsonschema`). Mirror
   these cases in the actual parser and scheduler. Add duplicate
   owner/key, escaped spellings, nesting, raw and compact limits, future opaque
   records, malformed patches and unrelated-save refusal in both file formats.
2. Lead: `./scripts/check.ps1`, persistence fault injection, v1 golden byte
   comparisons for both writers, empty-v2 downgrade, linked undo/redo, save,
   reopen, freeze/thaw, Forge verification and failed reprint atomicity.
3. At 120 BPM / 48 kHz the fixture's G1 attack is frame 24000. With an 808
   legato patch, neutral tuning and no pitch routes, MIDI 24→31 reaches 31
   at frame 33600 ±48 samples (200 ms ±1 ms), even though A ends at 30000.
   Check 27.5 at 28800 and 29.25 at 31200 including direct seek and left
   trim after A's off, constant-rate override and resumed patch glide.
   Compare Inspire PCM bit-for-bit against v1 with the three fields removed.
4. Test K5 duplicate keys, fan-out and pruning, chord/arp ordering, seeded
   timing, partial trims, chase mid-transition, loop, swap, steals, hosted
   event capture/reset and overload. Check RT allocation guard, callback
   load, live/print equality and [slide journey](../next-level/acceptance.md).
