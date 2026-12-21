# Track modulation and device automation

See [wobble and riser recipes](agent-sound-design.md) for bounded filter
motion, a Forge build and an optional snare roll. A transport LFO can also
take `depth_window` with integer `start_tick` (inclusive) and `end_tick`
(exclusive); step one starts at the window origin.

Use `plan` before `apply`. These actions accept a track UUID or unique name
and enabled local built-in inserts by UUID, palette name or stable type.
Use UUIDs for repeated inserts. Only continuous registry keys are eligible;
host tempo, discrete parameters and plug-ins are excluded. Rack macros
and the Forge controls below are available to `automate`.

```json
{"version":1,"actions":[
  {"op":"modulate","track":"Bass","source":{"type":"follower","from":"Kick"},"targets":[{"device":"Filter","param":"freq_hz","depth":-0.4}]},
  {"op":"automate","track":"Bass","target":"device:Filter/freq_hz","generator":{"shape":"triangle","from_tick":0,"to_tick":960,"period":"1/4","min":200,"max":800}}
]}
```

`modulate` appends the lowest free slot (0–7). Supply 1–8 distinct targets
with depth −1…1. `lfo` defaults to sine, quarter-note transport sync;
optional `phase_deg` and structural `pattern` follow the M2 decoder.
`steps` uses `steps` with 2–64 values in −1…1 or objects containing `value`,
optional `glide` and `probability` (defaults 0 and 1). Default sync is `1/4`
and swing is zero. Both default to bipolar. `follower` is unipolar, with
`from` required, 10 ms attack, 100 ms release, 0 dB gain and no focus.
Self-keys and feedback through outputs, sends, sidechains or other followers
are rejected. Existing assignments retain their IDs and order.

### Forge conversion and automation

Start with an editable synth track containing only MIDI clips. For example,
save this as `bass.json` beside a song containing a track named `Bass`:

```json
{"version":1,"actions":[
  {"op":"forge","track":"Bass","preset":"Wobble 1/8T"},
  {"op":"modulate","track":"Bass","source":{"type":"lfo","sync":"1/8T"},
   "targets":[{"param":"forge:osc1.pos","depth":0.15}]},
  {"op":"automate","track":"Bass","target":"forge:filter1.cutoff",
   "points":[{"tick":0,"value":400},{"tick":480,"value":1600}]}
]}
```

Run `rizzdaw-cli plan Song.rizz bass.json` to check the score and patch.
The plan shows the original clips and proposed instrument settings. Then
run `rizzdaw-cli apply Song.rizz bass.json Bass.rizz` to create a new song
and a `Forge-…` media folder. Keep that folder with the song when moving it.
The compatibility WAV carries the score on its clip. Ordinary readers play
the WAV. **Project → Open trusted Forge project…** checks the source and
backing before enabling live synthesis. `inspect` reports saved settings
without checking media.

For a first conversion, use `forge` before automation or modulation on that
track. On an enabled saved Forge track, you can change just the automation
or use `forge` to change settings. The CLI checks the embedded notes, timing
and render key, then prints fresh audio from those notes. It never reads the
old WAV for these edits. Moving or trimming the backing clip, an unsupported
patch or a stale score blocks the edit. Local LFO and
step sources can target Forge directly. Omit `device` and use a `forge:`
parameter. The compatibility print requires a self-contained graph, so
followers and insert targets are excluded on these tracks, including edits
that only add an insert modulator to a saved song. To move an insert
parameter after the instrument, use `automate` with `device:Filter/freq_hz`
or another supported insert target instead.
Repeated edits to the same track in a recipe share one print of the final
score, even across a rename.
Attached WAV inputs and prints share 64 MiB including tail and header reservations.
Changing `tempo` regenerates every supported enabled Forge print at the
final tempo. The same shared limit applies. Direct clip edits on a backing
are rejected, since moving or trimming it would invalidate the saved score.
To return a patterned LFO to free rate, set `"lfo1.pattern":null` and
`"lfo1.sync":"free"` together. Other controls retain their previous values.
Conversion rejects frozen sources, hosted plug-ins and unresolved inputs.

Continuous patch `set` values are normalized. In contrast, automation drives
the plain base before modulation: `forge:filter1.cutoff` and
`forge:filter2.cutoff` take 20–20,000 Hz; `forge:osc1.pos`, `forge:osc2.pos`,
`forge:osc1.level` and `forge:osc2.level` take 0–1; `forge:glide.time` takes
0–2 seconds. Supply `points` or a generator. An empty points array clears
the selected curve. Each change participates in the compatibility print key.

### Find and shape a factory sound

Run `actions` (MCP: `rizz_actions`). Filter `forge_presets` by `bank`,
`genre`, `character`, `tags` and inclusive MIDI `key_range`. `rates` gives
the initial division or the sequence of one-beat divisions. Use the exact
`name` to select a sound. For example, start from a Wobble preset and
change the speed, depth and table position:

```json
{"version":1,"actions":[
  {"op":"forge","track":"Bass","preset":"Wobble 1/8T",
   "macros":{"M1":0.75,"M2":0.6,"M4":0.45}}
]}
```

Presets marked `macros: true` take these optional performance controls in
the same action as `preset`. Values run from 0 to 1. Omit a key to keep
its factory setting. See `forge_macros` for the machine-readable ranges.

| Key | Effect |
|---|---|
| M1 · Wobble Rate | 1/4 at 0, 1/8 at 0.25, 1/8T at 0.5, 1/16 at 0.75 through 1. Replaces a rate pattern with a single division. |
| M2 · Wobble Depth | Sweep depth from 0 to 0.5. |
| M3 · Grit | Filter drive from 0 to 18 dB and the enabled local Shaper from 0 to 36 dB. Multiple enabled Shapers require individual device edits. |
| M4 · Vowel/Table | Scan oscillator one's table from start to end. |

The order is preset, performance controls, then explicit `set` and `route`.
The project saves the expanded patch. Later `set` edits keep all other
settings; supplying `preset` again starts over from the factory sound.

### Map a rack macro to Forge

Run `forge_rack` after `forge`, or on a supported saved Forge track. This
creates a dedicated synth-layer Rizz Rack. The compatibility WAV skips the
synth layer, so an older reader still plays the sound once. Existing Clip FX
and unrelated synth layers cannot be replaced by this action.

```json
{"version":1,"actions":[
  {"op":"forge","track":"Bass","preset":"Wobble 1/8T"},
  {"op":"forge_rack","track":"Bass","values":[0.5,0,0,0,0,0,0,0],"mappings":[
    {"macro":1,"target":"forge.filter1.cutoff","start":8000,"end":200},
    {"macro":1,"target":"forge.osc1.pos","start":0.2,"end":0.9}]},
  {"op":"automate","track":"Bass","target":"rack:macro.1","points":[{"tick":0,"value":0},{"tick":960,"value":1}]}
]}
```

`values` sets all eight manual bases (0–1). `mappings` replaces the whole
mapping list; `[]` clears it. Endpoints are in plain units and may be
reversed. At half travel the cutoff above is about 1,265 Hz: the rack uses
the destination's logarithmic taper. A rack lane overrides the manual base.
Clear a direct Forge lane before mapping the same destination. The seven
supported controls are marked with `target` in `actions.forge`. The track
stores the mapping under `org.rizzdaw.forge-rack` v1 and uses the regular
Rizz Rack values and lanes. Apply regenerates the print after any mapped edit.
Use recipes for these edits. The desktop Rizz Rack editor is read-only for
Forge tracks, including projects opened for compatibility playback.

### Rack automation

Use `rack:macro.1` through `rack:macro.8` on a track with a music rack.
The rack must be active and the macro mapped to an enabled continuous
control with distinct endpoints. A reversed mapping is valid: a value of
0 selects the first endpoint and 1 selects the second, regardless of order.
Use normalized 0–1 values for points or generator bounds.

```json
{"op":"automate","track":"Bass","target":"rack:macro.8","points":[{"tick":0,"value":0.25},{"tick":960,"value":1}]}
```

Each write replaces just that macro's curve. Use `"points":[]` to remove
it, even after disabling its stage, while the rack is still present.
The same timing and generator rules below apply to macros and devices.

### Device automation and curve timing

Device automation replaces one lane. Flow supports 64 effect lanes across
the project, including master and dormant lanes. Replace a lane in place
or clear one with `points: []` before adding a new lane at the limit.
Use `points` (strictly increasing
integer `tick` and plain-unit `value`, linear interpolation; `[]` clears)
or `generator`. The legacy `lane` form retains its original parser.
The example writes 200, 800, 200 Hz at ticks 0, 480, 960. The endpoint is
inclusive. Periods use `1/1` through `1/64` powers of two with optional D/T.
Sine starts midrange rising, sampled at 16 subdivisions; triangle starts low;
square starts high. Ramps reach the opposite extreme one tick before reset.
For one rise or fall, `ramp_up` and `ramp_down` also accept `period: "span"`
to put the exact extrema at the two requested ticks without a reset.
`steps` takes 2–64 normalized 0…1 fractions of min…max. Square and steps
hold their values. Subdivision ticks round down from each cycle origin.
Reject colliding steps or more than 1,024 points before expansion.

`actions` describes source variants, ranges and defaults under
`modulate.fields.source.oneOf`. For `automate`, use the action's `oneOf`
alongside `required` and `fields` to select the legacy, explicit device or
generated device form. Device ranges depend on the resolved insert.
