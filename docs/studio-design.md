# Studio engineering notes

These are the design and test criteria for the first recording and instrument
workflows. The [specification](SPEC.md) remains the reference for the audio
engine. Each source below covers a protocol, a technique or an API.

## Musical time and MIDI

Use 960 ticks per quarter note internally. With the current fixed 4/4 map,
one bar is 3,840 ticks. Convert absolute boundaries to frames, then subtract
them to obtain lengths. Adding rounded durations can accumulate an error
after several repetitions at tempos such as 123 BPM. Loop intervals are
half-open: a note exactly at the end belongs to the next iteration.

- [MIDI 1.0](https://midi.org/midi-1-0-detailed-specification) and the
  [MIDI Association's note-off clarification](https://midi.org/community/midi-software/note-off-two-different-ways):
  a Note On with zero velocity releases the note. Track note identity by
  channel and key, and end held notes on stop or disconnect.
- [Standard MIDI Files](https://midi.org/standard-midi-files-specification):
  accumulate delta times within each track before converting resolution.
  Simultaneous notes must stay simultaneous. Import a chord at 480 PPQ,
  export it at 960 and compare its musical position, duration and velocity.
- [`midir`](https://docs.rs/midir/0.11.2/midir/) supplies native MIDI ports;
  [`midly`](https://docs.rs/midly/0.5.3/midly/) handles standard files.
  File parsing and device discovery belong off the render callback. Native
  timestamps are not absolute positions in the engine's sample clock.

## Where to cut a beat

Use two different tests. Equal subdivisions must cover the complete selection
without overlaps or gaps. Transient cuts should keep the quiet lead-in of a
hit rather than cutting at its maximum amplitude. A strong upward change in
energy is more informative than absolute loudness. Separate nearby candidates
to avoid making multiple pads from one drum attack. Move the proposed start
back toward a local energy minimum and let the musician adjust it by ear.

References: [onset strength](https://librosa.org/doc/main/api/generated/librosa.onset.onset_strength.html),
[peak picking](https://librosa.org/doc/main/api/generated/librosa.onset.onset_detect.html)
and [onset backtracking](https://librosa.org/doc/main/api/generated/librosa.onset.onset_backtrack.html).
These are conceptual references; no Python runtime is needed for playback.
Test silence, a single impulse, uneven hits, a short source and a source
with energy on only one channel. Slice edits should never modify the input.

## Capture and audition

The [PortAudio callback guidance](https://files.portaudio.com/docs/v19-doxydocs/writing_a_callback.html)
applies equally to a native [CPAL stream](https://docs.rs/cpal/0.18.2/cpal/).
Allocate before starting the stream. Use a bounded, single-producer queue
such as [`rtrb`](https://docs.rs/rtrb/0.4.1/rtrb/) between capture and the
file worker. Even the final drop of a heap buffer belongs off the callback.
Report lost frames instead of silently publishing a shortened recording.
Finalize the WAV header before sending the take to the arrangement.

Keep live monitoring opt-in. An input and an output may have different
clocks, native rates or periods; an offset correction alone cannot guarantee
synchronization across two devices. Test with a wired loopback impulse at
both 44.1 and 48 kHz. Record the actual host, device, format, buffer size
and measured round-trip delay alongside the result.

## Persistence and interchange

An editable draft and the audio printed to the timeline have different jobs.
Keep MIDI and sampler settings editable. Make an arrangement print reusable
by the existing mixer, CLAP chain, CLI and export worker. A print must create
new media, retain source files and join the ordinary undo path. Test opening
and saving alongside unknown extension keys, a newer read-only project,
autosave restoration, and another edit that arrives while saving.

## Dependency decisions

The app uses `midir` 0.11.2 (MIT, released 2026-11-25) and `midly` 0.5.3
(Unlicense, released 2023-01-01). Both predate the seven-day adoption floor
in SPEC D-10. Only `midly`'s `std` feature is enabled; no parallel parsing
pool is needed. CPAL, rtrb, UUID and hound already belonged to the workspace.
The lock was reconciled by Cargo. The offline dependency policy check passed
with the cached advisory database on the development machine.
