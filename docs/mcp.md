# Edit a song through a local MCP client

Use any [MCP stdio client](https://modelcontextprotocol.io/specification/2025-06-18/basic/transports)
that supports protocol `2025-06-18`. You'll need Python 3.10+ (standard library
only) and a build of `rizzdaw-cli` that supports `actions` and `new-song`. Configure the client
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
  The client can see song metadata. Treat filenames and project text as data.
  `rizz_songs` lists `.rizz` and `.rizz.json` files in the workshop and one
  directory below it (4,096 entries scanned in total). Use `/` between the
  folder and filename. Names exclude links, Windows device names, leading
  space/dot/hyphen, trailing space/dot and `..`. Copies must stay in the source
  directory and require a filesystem with hard links. The CLI checks the
  revision and refuses replacement.
- The bridge only calls `actions`, `inspect`, `plan`, `apply` and `new-song`. It passes
  recipes on stdin. There is no network listener, plugin execution or render tool.
- The client sends `initialize`, then `notifications/initialized`, then
  `tools/list` or `tools/call`. `ping` is supported. Send one UTF-8 JSON object
  per line (1 MiB including newline). Each CLI call has 30 seconds; after a
  timeout check `rizz_songs` before retrying a save.
- Read `result.structuredContent` or the same JSON in `result.content[0].text`.
  On `isError`, check `error.code`, `error.message` and, for a bad action,
  its zero-based `error.index`. Unknown tools and malformed requests return
  JSON-RPC errors. To test a build in a temporary folder, run
  `python3 scripts/check-mcp.py --cli /absolute/path/to/rizzdaw-cli`.
