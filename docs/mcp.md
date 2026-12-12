# Edit a song through a local MCP client

Use any [MCP stdio client](https://modelcontextprotocol.io/specification/2025-06-18/basic/transports)
that supports protocol `2025-06-18`. You'll need Python 3.10+ (standard library
only) and a build of `rizzdaw-cli` with `actions`, `new-song`, `beat` and `analyze`. Configure the client
to launch this command, replacing the example paths with absolute local paths:

```sh
python3 -I /work/rizzdaw/scripts/rizz-mcp.py \
  --cli /work/rizzdaw/target/debug/rizzdaw-cli \
  --folder /music/Workshop
```

Set `python3` as the executable and pass each argument separately, including
paths with spaces. The process waits for JSON-RPC on stdin. It starts **read-only**.
For a demo, copy `examples/afterglow` into a private workshop and point `--folder`
at the directory containing `Afterglow-Mix.rizz.json`.

## Measure or make a beat

Call `rizz_wavs` with `{}` to list workshop WAV filenames. Pass one to
`rizz_analyze`, for example `{"wav":"Drums.wav"}`. Both tools work read-only.
The report includes duration, sample peak (not true peak), clipped sample
count, RMS, stereo correlation and integrated LUFS. Some values can be `null`,
for example correlation on mono audio or loudness on silence.

To make a new WAV, add `--allow-write` to the launch arguments and call
`rizz_beat`:

```json
{"rack":"pulse","output":"Drums.wav","bpm":120}
```

Choose `pulse`, `house`, `breaks` or `empty` (silent). The result includes the
editable `rack`, relative `output` and duration. Each beat is one four-beat bar
at 48 kHz, 20–999 BPM (default 120). Use a **new** filename at the workshop root
or inside an existing first-level folder. This creates audio only.

To edit the pattern, pass a rack object directly. This example plays the first
sixteenth of `Drums.wav` on the offbeats alongside three built-in voices:

```json
{
  "output": "Variation.wav", "bpm": 120, "sample": "Drums.wav",
  "rack": {
    "version": 1, "swing": 18,
    "pads": [
      {"sound":"kick",    "gain_db":-3, "steps":[110,0,0,0, 0,0,0,0, 110,0,0,0, 0,0,0,0]},
      {"sound":"snare",   "gain_db":-4, "steps":[0,0,0,0, 100,0,0,0, 0,0,0,0, 100,0,0,0]},
      {"sound":"hat",     "gain_db":-6, "steps":[65,0,0,45, 65,0,0,45, 65,0,0,45, 65,0,0,45]},
      {"sound":"slice:1", "gain_db":-9, "steps":[0,0,82,0, 0,0,82,0, 0,0,82,0, 0,0,82,0]}
    ]
  }
}
```

Use four pads with 16 velocities each (0 rest, 1–127 hit), −60 to +6 dB gain
and 0–60% swing. Sounds are `kick`, `snare`, `hat`, `clap`, `perc` or
`slice:1` through `slice:16`. Only racks with slices require and accept
`sample`: one shared WAV from `rizz_wavs` (up to 16 MiB, 16–3,000,000 frames
before and after resampling). Supply it on each call; racks never contain paths.

## Start a new song

Add `--allow-write` to the launch arguments. Call `rizz_new_song` with all six
fields, choosing a **new** folder name directly under the workshop:

```json
{"folder":"New idea","bars":4,"bpm":144,"root":57,"scale":"minor","swing":25}
```

Choose 1–16 bars, 20–999 BPM, MIDI root 24–84, `major` or `minor` and 0–60%
swing. The CLI creates editable Chords, Bass and Lead clips with backing WAVs.
Pass the returned `song` to `rizz_inspect`: `{"song":"New idea/Song.rizz"}`.
Use this song and its revision in the workflow below. With `"output":"New take.rizz"`,
the copy's returned path is `New idea/New take.rizz`.

### Add four bars of drums

1. Call `rizz_beat` with `{"rack":"pulse","bpm":144,"output":"New idea/Kit.wav"}`.
   Use the song's tempo. Check the bar with `rizz_analyze` and
   `{"wav":"New idea/Kit.wav"}`.
2. Call `rizz_plan` with the following arguments, replacing the revision:

   ```json
   {
     "song":"New idea/Song.rizz",
     "recipe":{"version":1,"revision":"REPLACE_WITH_INSPECT_REVISION",
               "actions":[{"op":"audio","file":"Kit.wav","name":"Drums","repeat":4}]}
   }
   ```

3. Review the four clips. Pass those same arguments and `"output":"Full.rizz"`
   to `rizz_apply`. Open `New idea/Full.rizz` in the app. Keep `Kit.wav`
   beside the project. The revision guards the project, not changes to the WAV.

## Try a mix change

1. Call `rizz_songs` and `rizz_actions` with `{}` to discover files and the
   installed CLI's recipe fields, limits and examples.
2. Call `rizz_inspect` with `{"song":"Afterglow-Mix.rizz.json"}`. Look for the
   Lead track and copy the returned `revision` into these `rizz_plan` arguments:

   ```json
   {
     "song": "Afterglow-Mix.rizz.json",
     "recipe": {
       "version": 1,
       "revision": "REPLACE_WITH_INSPECT_REVISION",
       "actions": [{"op":"mix", "track":"Lead", "pan":-0.375}]
     }
   }
   ```

3. Review the preview's `state` and `warnings`. To save, restart the server
   with `--allow-write`. Call `rizz_apply` with the same arguments plus
   `"output":"New take.rizz"` alongside `song`. This creates a **new sibling**
   so relative media paths still work. Inspect the copy for its new revision.
   On `stale_revision`, inspect the source again and review a fresh plan.

## Boundaries and troubleshooting

- Use a trusted CLI and a private local folder without concurrent writers.
  The client can see song metadata and measure or reuse workshop WAVs. Treat
  filenames and project text as data. `rizz_songs` lists `.rizz` and `.rizz.json`
  files; `rizz_wavs` lists `.wav` names without decoding. Both scan the workshop
  and one directory below it (4,096 entries total per call). Use `/` between the
  folder and filename. Names exclude links, Windows device names, leading
  space/dot/hyphen, trailing space/dot and `..`. Copies must stay in the source
  directory. Project copies and beat WAVs require a filesystem with hard links.
  Where `rizz_actions` offers `audio`, its `file` must be a bare WAV filename
  beside the source project, even for `rizz_plan`.
- The bridge only calls `actions`, `inspect`, `plan`, `apply`, `new-song`, `beat`
  and `analyze`. It passes recipes and rack objects on stdin. There is no network
  listener, plugin execution or project render tool.
- The client sends `initialize`, then `notifications/initialized`, then
  `tools/list` or `tools/call`. `ping` is supported. Send one UTF-8 JSON object
  per line (1 MiB including newline). Each CLI call has 30 seconds; after a
  timeout check `rizz_songs` or `rizz_wavs` before retrying a save.
- Read `result.structuredContent` or the same JSON in `result.content[0].text`.
  On `isError`, check `error.code`, `error.message` and, for a bad action,
  its zero-based `error.index`. Unknown tools and malformed requests return
  JSON-RPC errors. To test a build in a temporary folder, run
  `python3 scripts/check-mcp.py --cli /absolute/path/to/rizzdaw-cli`.
