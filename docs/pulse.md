# From a beat to a finished mix

**Side Street** is an original one-bar pattern for the four-pad drum rack.
It has a kick, a snare, a closed hat and a quieter percussion part. Listen
for the second, softer snare right before beat three. That's a *ghost note*.

## Make the beat your own

![The Studio drum rack playing four sounds on a 16-step grid](screenshots/pulse-drums.png)

Open **MIDI Studio → Drums**. Each row plays one sound. Each group of four
steps is one beat. Two lit steps in the same column play together.

1. Start with **Pulse**. Turn on **Repeat** and press **Preview**.
2. Leave the kick as an anchor. Change a few hat steps, making every other
   hit quieter. An empty step is silent; a higher velocity gives more emphasis.
3. Move **Swing** up gradually. Only every other step moves later. Turn it
   down to zero for an even rhythm.
4. Select a cell with the arrow keys. Space toggles it, +/− changes velocity
   and 1–4 lets you hear the pads. **Undo beat** reverses your last change.
5. To give someone the editable beat, choose **Export JSON**. To keep it
   on your timeline, choose **Print to Arrange**. A rack containing slices needs the
   original sample as well as the JSON.

## Reproduce a beat from a terminal

The commands below run from the repository root with the debug binaries on
PATH. Substitute `./target/debug/rizzdaw-cli` and `./target/debug/rizzdaw`
if needed. Choose a new folder and output filenames.

```sh
rizzdaw-cli new-song Night --bars 4 --bpm 107 --root 57 --scale minor
rizzdaw-cli beat examples/afterglow/side-street.rack.json Night/Beat.wav --bpm 107
rizzdaw-cli analyze Night/Beat.wav
```

The [rack](../examples/afterglow/side-street.rack.json) uses 16 values per
pad. `0` is a rest and `1` through `127` are velocities. Try changing the
fourth sound to `slice:2` in a copy and supplying `--sample examples/afterglow/break.wav`.
The sample is divided into 16 equal sections, numbered from one. Sample
paths aren't embedded in the pattern.

## Fit it to the song

Use the same BPM for the song and beat. Save this as `night.recipe.json`:

```json
{
  "version": 1,
  "actions": [
    {"op":"audio", "file":"Beat.wav", "name":"Side Street", "repeat":4},
    {"op":"mix", "track":"Side Street", "volume_db":-7},
    {"op":"route", "track":"Bass", "duck_from":"Side Street", "duck_db":5}
  ]
}
```

```sh
rizzdaw-cli plan Night/Song.rizz night.recipe.json
rizzdaw-cli apply Night/Song.rizz night.recipe.json Night/Mix.rizz
rizzdaw --mix-map Night/Mix.rizz
```

You'll see a new drum track. The dotted connection to Bass gives the drums
room to come through on each hit. To hear the difference, select Bass and
disconnect **Make space for**. Undo restores the connection. Keep the WAV
beside the song; all four copies refer to the same recording.

## Listen before sharing

```sh
rizzdaw-cli render Night/Mix.rizz Night/Listen.wav --pcm24
rizzdaw-cli analyze Night/Listen.wav
```

- **Sample peak** tells you how close the loudest stored sample is to the
  digital ceiling. If the result reaches full scale, lower the mix and
  render again. A sample peak is different from an oversampled true peak.
- **RMS** describes average signal energy. A kick can have a high peak but
  low average level because there is quiet space between hits.
- **Stereo correlation** near +1 indicates similar channels. A negative
  reading is a reason to listen in mono: parts may cancel. Silence carries
  no useful stereo information.
- **Integrated LUFS** estimates perceived loudness across the programme.
  More negative numbers indicate quieter material. Very short files or
  silence can have no measured value. Compare similar songs at the same
  playback volume rather than targeting a number by itself.

See the [agent guide](agent-guide.md) for guarded file edits, and the
[design notes](pulse-design.md) for timing and measurement details.
