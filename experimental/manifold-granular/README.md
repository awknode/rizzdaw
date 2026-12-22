# Rizz Manifold Granular adapter

`rizz-manifold-granular` is a standalone prepared adapter around the pinned
upstream Manifold spectral granulator. It is not a copy or reimplementation of
that DSP. All grain generation is performed by
`manifold_pack_spectral::granulator::Granulator`, linked natively with
`default-features = false`.

The original F13 receipt used exact cc42 (`cc42fb663b94811eea403b369a63cc8c53659d03`).
The current isolated F15 experiment consumes UP20–23 at exact revision
`8c14b6a11244e1106467c0eccd4d72ed6c41aa02` after an explicit ACK. This is not an
M1/Studio/product dependency repin.

## Prepared source mode and memory

This adapter is deliberately monophonic. It uses source-only mode: a short
deterministic stereo waveform is generated during `prepare`, validated as a
`SharedStereoSource`, installed with ownership-returning
`try_install_shared_source`, and the process input is preallocated silence.
There is no capture-ring or stamp-table allocation in the UP22 source-only
kernel. The shared PCM is an immutable `Arc`-backed upstream object; adapter
construction, source installation, error drops and `retire_on_worker` are
worker-thread operations by contract.

The generated source is one second by default, stereo f32, loop-oriented around
middle C, with no file I/O or private asset. Duration is bounded to four
seconds and the default explicit steady-state memory ceiling is 12 MiB. The
report exposes ring, stamp, source and silent-input bytes separately; ring and
stamp fields are now zero. At 48 kHz/8192 frames the current estimate is
449,536 bytes; at 48 kHz/512 it is 388,096 bytes.


## Independent shared-voice memory scaling

`prepare_independent_shared_voice` is a worker/off-audio constructor for
measuring and building future multi-voice infrastructure. It clones only the
immutable upstream source handle: the PCM allocation is shared, while each
voice has independent grain/gate state and its own two preallocated silent
input channels. The constructor copies current control values but not active
voice state. It is not yet a polyphonic note allocator, voice-stealing policy,
or host-facing multi-voice contract.

Per-voice `MemoryReport` remains a conservative logical report and counts the
source bytes on each voice. For a shared set, actual unique PCM/input residency
is source bytes once plus input bytes per voice, plus fixed Rust/upstream voice
struct storage. The allocator harness measures the real live-byte totals at
1/4/8 independent voices for maximum block sizes 512 and 8192 while asserting
zero allocation, deallocation and live-byte drift across 16 process blocks with
distinct concurrent occurrence IDs/pitches.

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
- Every `NoteOn` resets the upstream grain engine with a deterministic seed
  derived from the stable occurrence ID and opts into the upstream immediate
  first grain. The same occurrence/event sequence replays bit-exactly, while
  different occurrence identities receive distinct deterministic spray streams.
- `NoteOff { occurrence_id }` must name the current occurrence and starts the
  fixed nominal 80 ms adapter release, rounded to an exact integer frame count.
  The grain gate is separate from the upstream grain window; attack is fixed at
  a nominal 5 ms, also rounded to exact frames. `voice_snapshot` exposes the
  occurrence, pitch, velocity, linear gain, phase and integer phase progress.
- `ControlChange { control_id, value }` validates finite in-range values and
  rejects out-of-range input before upstream clamping can occur. Discrete
  controls are rounded by the adapter before reaching upstream.
- `Panic` disables the upstream grain engine immediately and produces exact
  silence from that sample onward.
- `Reset` clears the voice and upstream grain state while preserving control
  values. The adapter configures upstream seeded reset behavior; subsequent
  note attacks still receive their occurrence-derived seed.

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

## Controls and region semantics

IDs 0–10 mirror upstream `manifold/granulator`: grain size, density, position,
pitch, spray, wet mix, freeze, grain envelope, enabled, region start and region
end. ID 11 is adapter-owned `rootKey`. In source mode the process input is
silent, so lowering `wetMix` attenuates the wet cloud rather than blending a
meaningful dry input. The adapter uses control 8 as a master granulator enable
and also gates it with voice lifetime.

UP22 strict crop semantics are active. `regionStart`/`regionEnd` define a
half-open source crop. Already-sounding stale grains are wrapped inside a
shrunken crop, including at ±24 semitones. Empty or reversed crops are exactly
silent and produce no active grain snapshots. `snapshot_active_grains` copies
bounded upstream snapshots into caller storage without allocation. Positions
are normalized over the entire supplied buffer (`frame / N`), not the crop;
hosts must render only from this snapshot contract and handle UI exchange off
the audio thread.


## UIW07 generated cloud fixture

`examples/uiw07_fixture.rs` generates the reproducible JSON fixture
`fixtures/uiw07-granular-cloud.json` for the Rune cloud surface. It uses only
the deterministic generated stereo source—no WAV, file input or private asset.
The fixture contains:

- exact full-source peak bins (`frameStart..frameEnd`, half-open) with per-channel
  min/max values;
- source frame count, sample rate and BLAKE3 of the interleaved f32LE source;
- actual upstream `GrainSnapshot` triples (`normalizedPosition`,
  `normalizedAge`, `envelope`) with voice occurrence, pitch, crop region and
  zero-based last-rendered frame index;
- nonzero strict-crop cloud, release-in-progress, post-release exact silence,
  stale-crop shrink and reversed-crop empty/silent states.

`normalizedPosition` remains `frame / N` over the entire supplied source. UI
code must not renormalize it into the crop, infer trajectories, synthesize
hidden voices or fabricate activity when the snapshot slice is empty.

Regenerate and compare the fixture with:

```bash
cargo run --locked --release --example uiw07_fixture > /tmp/uiw07-granular-cloud.json
cmp /tmp/uiw07-granular-cloud.json fixtures/uiw07-granular-cloud.json
cargo run --locked --release --example control_crosswalk > /tmp/control-crosswalk.json
cmp /tmp/control-crosswalk.json fixtures/control-crosswalk.json
```


## Factory control crosswalk

`examples/control_crosswalk.rs` generates `fixtures/control-crosswalk.json`
directly from the exact upstream `granulator_factory()` descriptor and the
adapter `CONTROL_SPECS`. At the exact pin, factory IDs 0–10 match adapter keys,
ranges, defaults and discrete flags exactly. Factory labels are the machine
keys, factory units are empty strings, and `CustomParamSpec` has no choices
field. Adapter display names are human-readable only; they do not alter the
factory key contract. ID 11 `rootKey` is adapter-owned and absent upstream.

Important verified behavior at this pin:

- upstream `Granulator::set_parameter` clamps out-of-range continuous values;
  this adapter rejects them before rendering/upstream application;
- upstream rounds only envelope ID 7, while freeze/enabled fractional values
  are retained and interpreted by threshold; this adapter rounds all discrete
  controls, including rootKey;
- in source-only mode freeze is bit-identically inert because there is no live
  capture ring to freeze;
- enabled is additionally gated by adapter voice lifetime and produces exact
  silence/no snapshots when disabled before attack;
- because process input is silent, wetMix attenuates the wet cloud. Set before
  attack, zero is exactly silent and 0.5 is exactly half output because note-on
  reset snaps smoothing to target; mid-note moves are smoothed, not immediate.

Regenerate and compare with:

```bash
cargo run --locked --release --example control_crosswalk > /tmp/control-crosswalk.json
cmp /tmp/control-crosswalk.json fixtures/control-crosswalk.json
```

## Validation commands

```bash
cargo fmt -- --check
cargo test --locked --lib -- --test-threads=1
cargo test --locked --test rt_alloc -- --test-threads=1 --nocapture
cargo test --locked --test voice_memory -- --test-threads=1 --nocapture
cargo clippy --locked --all-targets -- -D warnings
cargo run --locked --release --example chromatic_probe -- 48000 8192
cargo run --locked --release --example lifecycle_probe
cargo run --locked --release --example region_replay_probe
cargo run --locked --release --example uiw07_fixture > /tmp/uiw07-granular-cloud.json
cmp /tmp/uiw07-granular-cloud.json fixtures/uiw07-granular-cloud.json
cargo run --locked --release --example control_crosswalk > /tmp/control-crosswalk.json
cmp /tmp/control-crosswalk.json fixtures/control-crosswalk.json
```

`chromatic_probe` renders MIDI 36–84 as separate fresh one-voice instances and
prints first-nonzero sample, peak/RMS and channel-major f32LE BLAKE3 hashes.
`lifecycle_probe` measures exact integer attack/replacement/release gate
boundaries through `voice_snapshot`. `region_replay_probe` reports seeded
replay equality/identity separation, strict crop positions, stale-grain shrink
containment and reversed-crop silence. They are bounded API/render probes, not
musical acceptance.

## Remaining limitations

- One voice only; no overlapping replacement tail or arbitrary polyphony.
- No user media source, project-media digest, state/preset recall or musical
  listening acceptance yet.
- UP23 snapshots contain normalized position, normalized age and envelope, not
  grain pitch/increment or a unique grain ID.
- The current one-voice adapter does not yet exploit shared immutable PCM
  across multiple voices, although the upstream source representation now
  supports that without per-voice copies.

Lucas owns upstream shared immutable PCM, deterministic behavior and crop
primitives. This crate consumes those primitives and must not copy or fork
kernel DSP.
