# Afterglow · A minor · 120 BPM

A four-bar song you can take apart. **Everything here is original**: the
kick is a descending sine, the hats and snare use shaped noise, and the
keys use a short phase-modulated tone with two quieter repeats. There are
no external plugins or downloaded samples.

**Prefer to build from a recipe?** Start with [Radio Walk](../../docs/link.md)
to make a new song with an editable drum grid, or apply the
[Moonrise recipe](../../docs/agent-guide.md#five-minute-example-moonrise)
to a copy of Afterglow Mix. `side-street.rack.json` opens directly in
**MIDI Studio → Drums**; see the [beat walkthrough](../../docs/pulse.md).

### Try mixing by ear

```sh
cargo run --locked -p rizzdaw -- --mix-map examples/afterglow/Afterglow-Mix.rizz.json
```

Press **Space** to play in [Mix Map](../../docs/mix-map.md). Listen for one change at a time:

1. **Turn down the rhythm.** Follow Drums and Bass to Rhythm. Lower just
   Rhythm. Both parts get quieter, but you keep the balance between them.
2. **Hear the room.** Mute Small room. The chords keep playing. The track
   sends a copy into the room, so muting the room only removes its reflections.
3. **Make space for the drums.** Select Bass. Drums is its cue to dip in
   volume. Remove that cue and compare. The kick should feel less separated
   from the bass, even though the drum track itself hasn't changed.
4. **Listen to movement.** Chords fades up over the first bar. Lead travels
   a little to the right, then back. The two curves repeat when the song loops.

Use Undo after each experiment to return to the starting mix. If you like a
change, use **Save As** to keep your own version. The original mix below
uses the same source recordings, so don't replace the WAVs.

### Try an editable lead

Open `Afterglow-Live.rizz.json`. The fourth track
contains all 19 notes from `glass.mid` in a four-bar MIDI clip. It plays
the built-in Prism synth instead of the echoed recording. Solo the track
and change the project tempo to hear the melody follow the grid. The three
audio stems keep their original playback rate; reset to 120 BPM before
comparing them. Keep `glass.wav` alongside the song for compatibility with
older versions and media collection.

```sh
cargo run --locked -p rizzdaw -- examples/afterglow/Afterglow-Live.rizz.json
```

### Play the original mix

Run this from the repository root after [building the app](../../README.md#build-and-run):

```sh
cargo run --locked -p rizzdaw -- examples/afterglow/Afterglow.rizz.json
```

Press **Space** to hear the four-bar loop. Save As a new `.rizz` project
before editing. Keep the WAVs next to the example; their relative paths
and content hashes are part of the project. To move your remix, use
**Project → Collect and Save…**.

| File | Listen for | Try this |
|---|---|---|
| `break.wav` | Two bars of kick, snare and swung hats | Load into the sampler and compare equal cuts with transient cuts. |
| `sub.wav` | A, F, C and G, with octave jumps | Solo with the break, then move the bass behind the beat. |
| `chords.wav` | Four sustained voicings | Put a low-pass filter on the track, then open it slowly. |
| `glass.wav` | The lead with dotted-eighth echoes | Mute it before adding your own version. |
| `glass.mid` | The same 19 notes without echoes | Import in the piano roll. Try a different sound or change the final two notes. |

**Slice exercise.** The break lasts exactly 192,000 frames at 48 kHz.
Split it into eight equal pieces. Each is now a quarter note: 24,000
frames, 960 ticks, or half a second. Play the pieces in order, then swap
the second and last hits. Try the onset detector next: it follows the
actual attacks, including off-grid hats. Listen for clipped attacks before
moving a marker closer to the loudest part of a hit.

**Export check.** With the unmodified song, this produces an eight-second
stereo mix (384,000 frames at 48 kHz). Pick a new output path each time.

```sh
cargo run --locked -p rizzdaw-cli -- render examples/afterglow/Afterglow.rizz.json Afterglow-mix.wav --rate 48000
```

The project, stems and MIDI are distributed under the repository's
[MIT](../../LICENSE-MIT) or [Apache-2.0](../../LICENSE-APACHE) license.
