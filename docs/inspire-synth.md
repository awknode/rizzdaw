# Inspire · Native MIDI synthesizer

Open **Studio → MIDI → Track tone…** (or **Track: …** for a linked track). Pick a bank and step through its presets with the arrows, or select a name from the dropdown. Listen with **Audition C4**. The scope shows the rendered voice at velocity 105 for 12 ms after its attack. A star means the patch differs from the factory original. **Reset patch** discards the changes in the browser.

* **Use in piano roll** changes the draft in one piano-roll Undo step, even in an empty project. Preview, play keys or print it. Use **Update MIDI clip** to commit a loaded clip, or **Add MIDI clip** for a new track.
* **Apply track tone** assigns the voice to all existing and future native MIDI clips on the destination track in one project Undo step. Linked tracks override the draft when committing. **Unlink clips** keeps their sounds and restores independent editing. **Add MIDI to this track** uses the indicated draft/linked voice, not an unapplied browser selection.
* The roll's Voice selector (inside **MIDI** in a compact editor) and the pattern generator also list all factory presets. Draft, track and clip storage include any edits. The browser scratchpad is temporary; closing without applying loses those edits.

## 104 new factory sounds

Each bank has 13 original scores, including a first preset named after the bank. Try these pairings:

|Bank|Try|
|---|---|
|Nova|Detuned leads. Hold Nova Horizon over a bass line.|
|Velvet|Soft keys. Use Velvet Felt for low-velocity chords.|
|Glass|Metallic plucks. Alternate Glass Drop and Glass Jar.|
|Bloom|Slow pads. Leave space for Bloom Cloud's long attack.|
|Subspace|Bass. Play Subspace Wobble two octaves below middle C.|
|Mosaic|Tempo patterns. Hold Mosaic Steps for a minor triad figure.|
|Ember|Driven reeds and strings. Play Ember Torch in octaves.|
|Impact|One-shots. Try Impact Floor low and Impact Sand high.|

Classic contains the original Silk, Prism and Hollow additive sounds. They retain their original recipes and audio paths. Choose any other bank for sound design.

## Design and CLI

The CLI `tone` action changes a single unlinked MIDI clip, preserving notes and timing. `compose.spec.tone` takes the same value. The action catalog enumerates all names. Use either an exact preset name or `{ "preset": name, "patch": overrides }`. For example:

```json
[
  {"op":"tone","track":"Lead","tone":{"preset":"Nova Flare","patch":{"blend":42,"interval":12,"drive":16,"motion":35}}},
  {"op":"compose","track":"Bass","spec":{"style":"bass","tone":"Subspace Rubber"}}
]
```

Supply `clip` for ambiguous tracks. Patch fields are case-sensitive, integral, and default to the named preset's values. Unknown names, extra fields and invalid ranges are rejected. Edited patches serialize all parameters. No external assets are required.

* **Macros** (`brightness`, `motion`, `body`, `space`, −100…100) offset cutoff, LFO depth, sub level, and chorus/release respectively. Motion needs a matrix route from Lfo.
* **Oscillators** `a`, `b`: Sine, Triangle, Saw, Pulse, Reed, Bell, Wire, Comb. `interval` (B, −24…24 semitones), `blend` (A→B), `unison` (1…5 A voices), `detune` (0…50 cents), `sub` (octave below) and `noise`. Unspecified level ranges here are 0…100.
* **Filter + amp** `filter` Low/Band/High, `cutoff`, `resonance`. Spectral filters interpolate key-tracking harmonic bands on A and B. Sub and noise bypass this stage. Envelope `attack` 1…2000 ms, `decay` 1…3000 ms, `sustain` percent, `release` 5…2000 ms.
* **Mod matrix** `rise` 0…2000 ms, `fall` 1…3000 ms for the second envelope. `lfo` 1…200 tenths of a Hz (UI shows Hz). `matrix` is exactly four routes like `{"source":"Lfo","target":"Phase","depth":12}`. Sources: Lfo, Envelope, Velocity, Key. Targets: Cutoff, Blend, Phase, Level, Ring. Signed depth −100…100; zero disables the route.
* **Arp + FX** `arp` Off, Octaves, Fifths, Minor, Major, Pendulum or Pulse. Each played note retriggers its own figure, `division` 1/2/3/4/6/8 steps per beat, `gate` 10…100 percent. The arp affects sound, not stored/exported MIDI notes. `drive` soft saturation, `ring` A×B mixing, `chorus` short modulated delay on A.

## Playback boundaries

The engine prepares wavetables and voices before the callback. Phase, envelopes, modulation and seeded noise use note age, including across seeks and loop wraps. The held-key monitor uses the output device rate and tempo at note-on. Each synth voice is mono before the track's pan and effects. Long tails end within the source, and the existing lane budget may shorten releases. Extreme filtering or a short gate against a slow attack can be quiet. Dense unison patches cost more CPU; freeze a completed track to audio when needed. Older readers may fall back to the stored backing WAV, which can predate clip or track edits.
