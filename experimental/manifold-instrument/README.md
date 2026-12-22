# rizz-manifold-instrument

Standalone experimental native voice/event adapter for the public Manifold
`manifold/plucked-string` kernel. The crate does not copy, vendor, or fork the
waveguide DSP: each voice owns an upstream
`manifold_pack_synth::plucked_string::PluckedString` from exact commit
`cc42fb663b94811eea403b369a63cc8c53659d03`, referenced by Cargo git dependency
and pinned in `Cargo.lock`.

## Boundary

Owned here:

- off-thread preparation and fixed voice/scratch allocation;
- ordered sample-offset events with stable nonzero occurrence IDs;
- deterministic polyphonic voice allocation/stealing;
- plucked note-on plus bow-only note-on using the real upstream continuous
  bow-pressure input; note-off, sustain pedal, panic, reset, velocity and pitch bend;
- explicit refusal of pressure and modulation wheel;
- the seven plain portable controls (`decay`, `brightness`, `pickPosition`,
  `stiffness`, `bowPressure`, `stereoWidth`, `level`);
- schema-1 portable control state and five original presets;
- a small allocation/timing/render-hash harness.

Owned by hosts such as Astra/Rune Studio: host instance identity, saved track
envelope, lane binding, MIDI source translation, project scheduling, undo,
thread publication and composition. Hosts must allocate a fresh nonzero
occurrence ID for every attack, including attacks during pedal/release, and
must reject or split batches above `MAX_EVENTS_PER_BLOCK` before calling the
audio-side API.

## Real-time and validation policy

`PreparedInstrument::prepare` performs allocation. `process_planar` is then
bounded and heap-neutral: no heap allocation/deallocation, lock, filesystem or
network I/O. Output slices must have exactly equal lengths and fit the prepared
maximum block size. Events must be nondecreasing, in-range and at most 64 per
block. Invalid input is rejected before rendering or mutation.

Pitch is fractional MIDI converted by the voice driver to Hz. `freqHz` and
`trigger` are never saved controls. Note-on validation uses the effective pitch
after the currently pending ±2-semitone bend. A bend that would move any active
or incoming voice outside the upstream supported frequency domain is refused
instead of relying on upstream clamping. Query
`supported_freq_range_hz`, `supported_pitch_range_midi` and
`playable_pitch_range_midi` for exact sample-rate-dependent bounds.

Voice stealing is deterministic: released voices first, then sustained, then
held; oldest start order inside each class. A fixed 80 ms linear wrapper gain
implements note-off/pedal-up release because the kernel is a resonator rather
than a MIDI envelope voice.

`NoteOn` is the plucked attack. `BowNoteOn` is a bow-only attack: it performs
no pluck burst and uses the kernel's continuous stick-slip bow excitation. Its
validated velocity linearly scales that occurrence's `bowPressure` for the
life of the voice; later portable/automation control changes keep that
per-occurrence scale. `NoteOn` keeps scale 1 even when `bowPressure` is
nonzero, so a plucked note can intentionally be hybrid pluck-plus-bow.

## Portable state

The exact schema-1 core fixture is:

```json
{"schema":1,"typeId":"manifold/plucked-string","version":"0.1.0","values":{"decay":2.5,"brightness":0.72,"pickPosition":0.22,"stiffness":0.12,"bowPressure":0.0,"stereoWidth":0.35,"level":0.85}}
```

Wrong schema/type/version, malformed JSON and invalid control values are
refused before mutation. State stores controls only, not live ringing voices,
pedal position, bend position, occurrence IDs or host automation lanes.


## Factory binding and excitation/decay crosswalk

`examples/string_binding_crosswalk.rs` generates
`fixtures/string-binding-crosswalk.json` directly from the exact upstream
`plucked_string_factory()` descriptor, adapter descriptors and direct kernel
render probes. At this pin all seven downstream portable keys match factory IDs
1–7 exactly for key, range, default and blank factory unit. Factory parameter 0
`freqHz` and parameter 8 `trigger` remain voice-driver-owned and are not saved
controls.

The fixture records exact source-level laws rather than inferred physical
claims: analytical T60 loop-gain construction, brightness lowpass coefficient
compensation, pick-position comb excitation, stiffness allpass/phase-delay
compensation, stick-slip bow injection, stereo secondary tap mixing and linear
level multiplication. It also records the adapter exceptions: bow pressure is
scaled by bow occurrence velocity, and portable level is applied in the adapter
mix with kernel level fixed at unity.

Probe evidence includes longer-decay late RMS, fifth-harmonic/fundamental power
at brightness extremes, distinct pick/stiffness render hashes, bow oscillation
without pluck, left-channel bit equality across stereo width with distinct
right output, and exact half scaling for both direct kernel level and adapter
portable level.

Regenerate and compare with:

```bash
cargo run --locked --release --example string_binding_crosswalk > /tmp/string-binding-crosswalk.json
cmp /tmp/string-binding-crosswalk.json fixtures/string-binding-crosswalk.json
```

## Validation commands

From this directory:

```bash
cargo test --locked --lib -- --test-threads=1
cargo test --locked --test rt_alloc -- --test-threads=1 --nocapture
cargo run --locked --release --example render_probe -- 16 2.0
cargo run --locked --release --example render_probe -- 16 2.0 tail 48000
cargo run --locked --release --example render_probe -- 4 2.0 bow 48000
cargo run --locked --release --example bow_headroom_probe -- 'Glass Bow' 8 2.0 48000
cargo run --locked --release --example bow_print_parity_probe
cargo run --locked --release --example string_binding_crosswalk > /tmp/string-binding-crosswalk.json
cmp /tmp/string-binding-crosswalk.json fixtures/string-binding-crosswalk.json
```

`render_probe` arguments are `[voices] [seconds] [stress|tail|bow] [sample_rate]`;
the default remains the original 48 kHz continuous stress mode. `tail` releases
all notes halfway through, and `bow` uses `BowNoteOn` with `bowPressure` 0.75
without generating a pluck.

`bow_headroom_probe` arguments are `[preset] [1|4|8] [hold_seconds] [sample_rate]`.
It simulates the Rune typing keybed velocity exactly (`96/127`) with bow-only
attacks. The one-note probe uses C4; four notes use C4/E4/G4/B4; eight notes
use C4/D4/E4/F4/G4/A4/B4/C5, all reachable typing-key pitches. It reports
sustained peak/RMS, counts of samples whose absolute value exceeds ±1 before
release, exact repeat equality and post-release silence. The probe applies the
preset directly and makes no hidden gain change.

`bow_print_parity_probe` compares the same absolute-sample bow attack, bend,
sustain-pedal and panic schedules through an irregular live-style partition
pattern (`1,7,31,128,333,512,17,250,89,641`) against fixed 256-frame print
blocks for both bow presets. It reports exact mismatch counts, maximum absolute
differences, peaks and print-output BLAKE3 values.

## Limitations

- Pressure and modulation wheel are explicit API refusals, not hidden no-ops.
- A zero effective `bowPressure` makes `BowNoteOn` silent by design; use
  `NoteOn` for plucked articulation or set/validate the bow control first.
- Pitch bend updates at event boundaries without smoothing.
- Release is a fixed 80 ms linear adapter gain, not a physically modeled damper
  or upstream kernel feature.
- Polyphonic summing is unattenuated and may exceed nominal ±1 output; hosts own
  gain staging.
- The adapter mitigates a confirmed direct-kernel level-zero idle-cleanup edge
  by keeping kernel level at unity and applying portable `level` in the voice
  mix. The linear mapping is equivalent for output, but direct kernel users can
  lose a ringing tail after long zero-level rendering; this should remain an
  upstream issue rather than a local DSP fork.
- No GUI, host session identity, MIDI device ownership, automation-lane
  storage, sample-accurate smoothing or plugin-format ABI is implemented here.

## Licenses

This adapter is `MIT OR Apache-2.0`; see `licenses/LICENSE-MIT` and
`licenses/LICENSE-APACHE`. The upstream Manifold kernel is MIT-licensed; its
exact license text is preserved in `licenses/MANIFOLD-MIT.txt`. The dependency
is consumed through Cargo at the pinned upstream revision and is not vendored
or modified here.
