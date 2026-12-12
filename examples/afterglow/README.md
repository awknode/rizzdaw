# Afterglow · A minor · 120 BPM

A four-bar song you can take apart. **Everything here is original**: the
kick is a descending sine, the hats and snare use shaped noise, and the
keys use a short phase-modulated tone with two quieter repeats. There are
no external plugins or downloaded samples.

### Pick a first project

In RizzDAW, press **Ctrl+O** and choose one of these files in
`examples/afterglow`. Keep the whole folder together. Each song loops
after eight seconds, so you can compare one change at a time.

| I want to… | Open | First move |
|---|---|---|
| [Change a note](#try-an-editable-lead) | `Afterglow-Live.rizz.json` | Click the fourth clip lane, **MIDI · Glass keys**. |
| [Balance the band](#try-mixing-by-ear) | `Afterglow-Mix.rizz.json` | Choose **Mix Map** below the transport. |
| [Chop a recording](#play-the-original-mix) | `Afterglow.rizz.json` | Click either **Carbon break** clip. |

Press **Space** to start or stop the song in Arrange. Use **Ctrl+Shift+S**
to save your own `.rizz` copy beside the originals before editing. To share
a project with its timeline audio, use **Project → Collect and Save…**.
For a file someone can just play, [export a stereo WAV](../../docs/studio.md#export-your-song).

**Prefer to build from a recipe?** Start with [Radio Walk](../../docs/link.md)
to make a new song with an editable drum grid, or apply the
[Moonrise recipe](../../docs/agent-guide.md#five-minute-example-moonrise)
to a copy of Afterglow Mix. For a beat on its own, open **Drums → Import
JSON…** and select `side-street.rack.json`; see the [beat walkthrough](../../docs/pulse.md).

### Try mixing by ear

Use the Mix project above, or launch it from the repository root:

```sh
cargo run --locked -p rizzdaw -- --mix-map examples/afterglow/Afterglow-Mix.rizz.json
```

![Afterglow Mix Map with Drums and Bass feeding Rhythm, and a separate copy of Chords going to Small room](../../docs/screenshots/mix-map.png)

*Follow the lines from left to right. Rhythm controls two tracks together; Small room adds reflections.*

Press **Space** to play in [Mix Map](../../docs/mix-map.md). Choose **Undo**
after each experiment. Use **Float** to see the tracks alongside the map.

1. **Turn down the rhythm.** Follow Drums and Bass to Rhythm. Lower just
   Rhythm. Both parts get quieter, but you keep the balance between them.
2. **Hear the room.** Mute Small room. The chords keep playing. The track
   sends a copy into the room, so muting the room only removes its reflections.
3. **Make space for the drums.** Select Bass. Drums is its cue to dip in
   volume. Choose **Disconnect** beside **Make space for**. The kick should feel less separated
   from the bass, even though the drum track itself hasn't changed.
4. **Listen to movement.** Chords fades up over the first bar. Lead travels
   a little to the right, then back. The two curves repeat when the song loops.

Choose **Back** to return to the song. The three projects share recordings,
so leave the original WAVs in place.

### Try an editable lead

Open `Afterglow-Live.rizz.json` or launch it from the repository root:

```sh
cargo run --locked -p rizzdaw -- examples/afterglow/Afterglow-Live.rizz.json
```

1. Click the body of **MIDI · Glass keys** once. The piano roll opens with
   all 19 notes from `glass.mid`. Choose **Preview** to hear the built-in
   Prism synth without the recorded echoes.
2. Drag one note up or down. Preview again. Choose **Update MIDI clip** to
   play the change in the song. See the [illustrated lesson](../../docs/workspace.md)
   for how to keep a second version instead.
3. Solo the track with **S** and change the tempo. The notes follow the
   grid, but the three recordings keep their original playback rate. Reset
   to 120 BPM before turning solo off. Keep `glass.wav` for compatibility
   and media collection.

**Seeing Sampler instead?** Glass keys in the original mix is recorded
audio. Open the **Live** project for the editable version.

### Play the original mix

Run this from the repository root after [building the app](../../README.md#build-and-run):

```sh
cargo run --locked -p rizzdaw -- examples/afterglow/Afterglow.rizz.json
```

All four parts here are recordings. Click a clip to open its source range
in Sampler. Use the **M** buttons to mute parts as you listen.

| File | Listen for | Try this |
|---|---|---|
| `break.wav` | Two bars of kick, snare and swung hats | Load into the sampler and compare equal cuts with transient cuts. |
| `sub.wav` | A, F, C and G, with octave jumps | Solo with the break, then move the bass behind the beat. |
| `chords.wav` | Four sustained voicings | Put a low-pass filter on the track, then open it slowly. |
| `glass.wav` | The lead with dotted-eighth echoes | Mute it before adding your own version. |
| `glass.mid` | The same 19 notes without echoes | Import in the piano roll. Try a different sound or change the final two notes. |

**Slice exercise.** Click **Carbon break**. Set **Divisions** to **8** and
choose **Even cuts**. The two-bar break lasts 192,000 frames at 48 kHz.
Each pad now plays one beat: 24,000 frames, 960 ticks or half a second.
Try the [one-bar variation](../../docs/studio.md#chop-the-drums), then
choose **Detect transients**. Listen for the off-grid hats: these cuts
follow attacks instead of dividing the recording into equal lengths.

**Export check.** With the unmodified song, this produces an eight-second
stereo mix (384,000 frames at 48 kHz). Pick a new output path each time.

```sh
cargo run --locked -p rizzdaw-cli -- render examples/afterglow/Afterglow.rizz.json Afterglow-mix.wav --rate 48000
```

The project, stems and MIDI are distributed under the repository's
[MIT](../../LICENSE-MIT) or [Apache-2.0](../../LICENSE-APACHE) license.
