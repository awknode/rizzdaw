# Rizz Manifold Granular adapter

`rizz-manifold-granular` is a standalone prepared adapter around the pinned
upstream Manifold spectral granulator. It is not a copy or reimplementation of
that DSP. All grain generation is performed by
`manifold_pack_spectral::granulator::Granulator` at exact upstream revision
`cc42fb663b94811eea403b369a63cc8c53659d03`, linked natively with
`default-features = false`.

## F13 scope

This first adapter is deliberately monophonic. It uses source mode only: a
short deterministic stereo waveform is generated during `prepare`, moved into
the upstream kernel with `load_stereo`, and the process input is preallocated
silence. The live-capture ring is not used as a source, although the exact
upstream kernel still allocates it; the memory report includes that cost.

The generated source is one second by default, stereo f32, loop-oriented around
middle C, with no file I/O or private asset. Duration is bounded to four
seconds and the default explicit steady-state memory ceiling is 12 MiB. The
report exposes ring, stamp, source and silent-input bytes separately. At
48 kHz/8192 frames the current estimate is 4,643,840 bytes; at 48 kHz/512 it
is 4,582,400 bytes.

## Event contract v0

`process_planar` accepts at most 64 ordered `TimedEvent`s per block. Offsets
are zero-based, nondecreasing and strictly inside the block. The whole event
list is validated before rendering; invalid input fails closed without partial
application.

- `NoteOn { occurrence_id, pitch_midi, velocity }` starts or monophonically
  replaces the one voice. A different active occurrence is replaced
  deterministically; reusing the active occurrence ID is invalid. Velocity is
  finite `0..=1` and scales the adapter gate output because upstream has no
  velocity input.
- `NoteOff { occurrence_id }` must name the current occurrence and starts the
  fixed nominal 80 ms adapter release, rounded to an exact integer frame count.
  The grain gate is separate from the upstream grain window; attack is fixed at
  a nominal 5 ms, also rounded to exact frames. `voice_snapshot` exposes the
  occurrence, pitch, velocity, linear gain, phase and integer phase progress.
- `ControlChange { control_id, value }` validates finite in-range values.
  Discrete controls are rounded like upstream.
- `Panic` disables the upstream grain engine immediately and produces exact
  silence from that sample onward.
- `Reset` clears the voice and upstream grain state while preserving control
  values. Upstream intentionally does not reseed grain RNG on reset at this
  pin.

Pitch is MIDI-like finite `0..=127`. Root key is control 11 (`rootKey`,
default 60). Upstream control 3 (`pitch`) is the base offset. The effective
playback offset is:

```text
base pitch control + note pitch - root key
```

The combined value must remain within ±24 semitones. Out-of-range note attacks
and control moves that would make an active voice out of range are rejected
before rendering. This adapter starts with one voice only; it does not claim
polyphony, voice stealing beyond deterministic replacement, or media-file
support.

## Controls

IDs 0–10 mirror upstream `manifold/granulator`: grain size, density, position,
pitch, spray, wet mix, freeze, grain envelope, enabled, region start and region
end. ID 11 is adapter-owned `rootKey`. In source mode the process input is
silent, so lowering `wetMix` attenuates the wet cloud rather than blending a
meaningful dry input. The adapter uses control 8 as a master granulator enable
and also gates it with voice lifetime.

## Validation commands

```bash
cargo fmt -- --check
cargo test --locked --lib -- --test-threads=1
cargo test --locked --test rt_alloc -- --test-threads=1 --nocapture
cargo clippy --locked --all-targets -- -D warnings
cargo run --locked --release --example chromatic_probe -- 48000 8192
cargo run --locked --release --example lifecycle_probe
```

`chromatic_probe` renders MIDI 36–84 as separate fresh one-voice instances and
prints first-nonzero sample, peak/RMS and channel-major f32LE BLAKE3 hashes.
`lifecycle_probe` measures exact integer attack/replacement/release gate
boundaries through `voice_snapshot`. They are bounded API/render probes, not
musical acceptance.

## Known upstream limitations at the exact pin

- The kernel allocates a four-second capture ring plus stamps even in source
  mode: about 4 MiB at 48 kHz and 8 MiB at 96 kHz before PCM.
- Each kernel owns its source copy. F13 avoids multiplying that cost by
  supporting only one voice.
- The first grain at density 20 is not immediate: initial spawn waits about
  50 ms. Probe `first_nonzero_sample` is therefore nonzero-latency evidence,
  not an attack-time guarantee.
- Grain spray uses upstream kernel RNG. Fresh instances are deterministic;
  upstream reset currently continues the RNG sequence rather than reseeding.

Lucas owns upstream shared immutable PCM, deterministic first-grain/RNG and
memory improvements. This crate must consume those upstream improvements later
rather than copying or forking kernel DSP.
