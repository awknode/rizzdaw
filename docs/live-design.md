# Live instruments · engineering decisions

This is the design and test plan for the work following the [Studio preview](studio.md).
The first priority is a musical edit that survives playback, moving, looping,
saving and offline rendering. The tests must distinguish those paths from
playing an old recording of the same notes.

## Editable timeline notes

Use 960 PPQ and the existing `TimeMap`. Convert absolute event positions to
frames. At 93 BPM, for example, a quarter note at 44.1 kHz is about 28,451.61
frames. Adding a rounded beat 1,000 times would accumulate about 387 frames
of error. Use half-open intervals so an event at a block's end belongs only
to the next block. A seek into the middle of a held note needs the correct
phase and envelope, even if the player never traversed its attack.

The clip, rather than the open editor, owns an editable snapshot. Reuse
[CR-002](changes/CR-002.md) to carry `org.rizzdaw.pattern` on the clip:

```json
{
  "version": 1,
  "instrument": "synth",
  "midi": {
    "version": 1, "bars": 1, "step": 240, "tone": "Silk",
    "root": 0, "scale": "Chromatic",
    "notes": [{"start": 960, "duration": 960, "key": 69, "velocity": 100}]
  }
}
```

The backing WAV is a compatibility snapshot. An older reader can play it;
a current reader can schedule the notes at the project tempo. Do not sum
the two sources. Parse and validate before publication on the control side.
Resource ceilings must cover worst-case overlap, not just the number of
notes in a song. Leave room for other keys on the same clip and keep
unsupported versions intact. Do not load plugins from arbitrary paths in
project metadata.

`python3 scripts/check-live-midi.py` renders a deliberately mismatched
backing file and pattern. The first two cases exercise fallback. The others
check note onset, release, actual pitch and identical PCM across block sizes
at two tempos and sample rates. The unmodified Studio CLI fails the live
case as expected. Use `--cli` for a packaged binary.

## CLAP instruments

The normative references are the CLAP headers for [note ports](https://github.com/free-audio/clap/blob/main/include/clap/ext/note-ports.h),
[events](https://github.com/free-audio/clap/blob/main/include/clap/events.h),
[processing](https://github.com/free-audio/clap/blob/main/include/clap/process.h)
and [plugin lifecycle](https://github.com/free-audio/clap/blob/main/include/clap/plugin.h).

- Check note dialect and audio topology before activation. A synth may have
  no audio input. Report unsupported layouts instead of treating the synth
  as a broken insert effect.
- Deliver events in sample order with offsets local to the current block.
  Use note IDs to release one of two overlapping notes of the same pitch.
  On a shared frame, end the old gate before starting its replacement.
- MIDI 1.0 zero-velocity Note On releases a note; native CLAP Note On with
  zero velocity is legal. Normalize at the MIDI boundary rather than
  interpreting all incoming CLAP events with MIDI 1.0 rules.
- Keep instance ownership, audio processing and cleanup on their designated
  threads. Check latency, reset and variable final blocks. Compare a known
  instrument against expected sample boundaries, including a note exactly
  on a block boundary and overlapping unisons.

## Click and punch timing

[CPAL input](https://docs.rs/cpal/0.18.2/cpal/struct.InputStreamTimestamp.html)
distinguishes ADC capture from callback time. [CPAL output](https://docs.rs/cpal/0.18.2/cpal/struct.OutputStreamTimestamp.html)
distinguishes callback time from predicted DAC playback. GUI timers and
buffer arrival are therefore poor proxies for what the musician heard.
Count frames for the take and synthesize the click on a separate monitor
path. An accented first beat should be distinguishable at low volume.
Stopping during pre-roll must not start a take later. With digital silence
on input the recorded file must be silent even with the click on.

An exact frame count is not proof of sample-synchronous devices. Measure
the first transient with a wired loopback and repeat near the end of a long
take. Report the initial offset and drift separately. Keep manual correction
available when the driver cannot supply reliable timestamps.

## Next experiments

| Area | First measurable decision |
|---|---|
| BPM estimation | [Beat tracking](https://librosa.org/doc/0.11.0/generated/librosa.beat.beat_track.html): derive onset strength, estimate periodicity and test a beat sequence. Offer half/double corrections; do not silently write a tempo on silence, sparse input or an ambiguous pulse. |
| Independent pitch and duration | Compare [WSOLA and phase-vocoder approaches](https://www.audiolabs-erlangen.de/resources/MIR/TSMtoolbox/) on a drum loop, sustained chord and stereo pair. A [basic phase vocoder](https://librosa.org/doc/0.11.0/generated/librosa.phase_vocoder.html) can smear transients. Check exact output length, pitch error, onset shape and stereo image before choosing. |
| Automation | Define absolute point ordering and sample-domain [linear ramps](https://www.w3.org/TR/webaudio/#dom-audioparam-linearramptovalueattime). Compare the same ramp at 64 and 4,096 frames and after seeking midway. |
| Sends and groups | Follow SPEC R-P2-05. Reject cycles before publishing a graph. Use a two-path impulse to check latency compensation through parallel returns. |
| Sample browser | First measure background indexing, cancellation and repeat queries on a large folder. Evaluate [FTS5](https://www.sqlite.org/fts5.html) only if the existing index is insufficient. Group content-identical files without rewriting source paths. |

The papers and API documents guide original Rust implementations. The experiments
do not introduce runtime dependencies.
