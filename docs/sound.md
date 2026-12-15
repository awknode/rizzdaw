# Sound · mixing with native effects

For rhythmic filtering, parallel grit and bass dynamics see [Bass motion](sound-bass.md).

Development preview for 0.6. Open a [factory song](../examples/factory/README.md)
and select a track. In the bottom **Devices** dock, check the target name.
Choose **Master** to process the whole mix. Start at a comfortable level.

![Equalizer with a live master spectrum followed by Reverb](screenshots/inspire-eq.png)

The spectrum is measured at the master, not before and after each effect.
The overlaid EQ line shows the calculated response. Live stereo correlation
is available for rendered previews in Mastering; the mixer does not yet
receive per-processor gain-reduction telemetry from the native engine.

## A first chain

1. Select **Lead**. Open **FX chains → Keys → Mirror glass**. The delay
   repeats across the stereo field and the plate adds a tail. Press Space.
2. Try different divisions. With Sync enabled the delay follows project
   tempo. Switch Sync off for a fixed time in milliseconds.
3. Toggle either device to compare. Drag its handle to reorder it or
   use **Move left** or **Move right** in the device menu. Use **+** to
   insert another effect at that exact position.
4. Open a device menu and choose **Copy effect**. Select another channel
   and choose **FX chains → Paste effects**. Each copy has its own controls.
5. Use **Copy chain** for the entire path or **Save chain…** to write a new
   JSON file. **Load chain…** appends the saved devices. An append is a
   single Undo. Native chains exclude CLAP state; copy an individual native
   effect if your path also contains plugins.

For a single effect, **Presets…** applies settings from the named chain
to that device only. Unspecified controls return to defaults. Try bypass
and match levels when comparing a sound. The small shape diagrams follow
settings; they are illustrations rather than live measurements.

## Choose a processor

| Goal | Open |
|---|---|
| Balance, invert polarity or check mono | Gain/Pan |
| Clean up a rumble or bring out a melody | Filter or [eight-band EQ](sound-eq.md) |
| Set attack, sustain or dynamic range | Compressor or [Multiband](sound-dynamics.md) |
| Tame sibilance, noise or peaks | [De-Esser, Noise Gate or Limiter](sound-dynamics.md) |
| Give a sound depth and movement | [Reverb, Delay, Chorus, Flanger or Phaser](sound-space.md) |
| Add harmonics or change the stereo field | [Saturation, Distortion or Stereo Imager](sound-color.md) |

Read [the mixer guide](inspire-mixer.md) to share a return. On the master,
try **Gentle finish**, then **Export WAV → Mastering…** to [measure the
render or compare a reference](mastering.md). Set a render range that
leaves space for effects tails. Check peak readings after the final export.

## Reuse the same settings from an agent

```sh
rizzdaw-cli chains
rizzdaw-cli chains "Mirror glass" "Lead"
rizzdaw-cli chains "Gentle finish"
```

The first command lists the 30 factory chains. The others emit versioned
JSON recipes for a named track or, without a track, the master. Feed the
JSON to `plan` and then `apply` as described in the [agent guide](agent-guide.md).
`actions` publishes stable device IDs such as `builtin.equalizer`, parameter
ranges and choices. Use a `tempo` action to change the clock for synced delays.

Use a separate copy of a project before adding these effects if it must
also open in v0.1.0. Earlier builds cannot load the new processor types.
