# Edit a song through a local MCP client

Use any [MCP stdio client](https://modelcontextprotocol.io/specification/2025-06-18/basic/transports)
that supports protocol `2025-06-18`. You'll need Python 3.10+ (standard library
only) and a build of `rizzdaw-cli` with `actions`, `style list`, `new-song`, `beat`, `analyze`
and `align`. Configure the client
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

## From a style to a reviewed copy

Start with `tools/list` for this session. Call `rizz_style` with `{}` for
installed IDs, names and BPM ranges. It runs `style list`; it doesn't load
a directory or create a song. Check `rizz_actions` for supported edits.
`forge_presets` names select sounds, not arrangement styles.

For example, create the four-bar [Glass Orchard study](agent-guide.md#a-four-bar-listening-loop)
inside the workshop with the CLI. If `minimal` is listed, call `rizz_songs`
and `rizz_inspect` with `{}` and `{"song":"Orchard/Song.rizz"}` respectively.
Check the file and revision, then try `rizz_plan` with this replacement for
the guide's fader edit. It adds two bars after the original four and needs
existing synth media:

```json
{
  "song":"Orchard/Song.rizz",
  "recipe":{"version":1,"revision":"REPLACE_WITH_INSPECT_REVISION",
    "actions":[{"op":"style","style":"minimal","section":"Answer","key":"Am","at_bar":5,"bars":2,"seed":7}]}
}
```

Review the new tracks and warnings. To keep them, enable `--allow-write`
and send the same arguments to `rizz_apply` with `"output":"Longer.rizz"`
alongside `song`. Inspect `Orchard/Longer.rizz` for its own revision.
Use the [CLI listening loop](agent-guide.md#a-four-bar-listening-loop)
to compare the shared four-bar opening, then render six bars. With
`--allow-review`, measure the new Answer separately using `rizz_listen`:

```json
{"song":"Orchard/Longer.rizz","range":"5:6"}
```

Check that `revision` matches the inspected copy. Add the exact new track
name from `rizz_inspect` as `track` to isolate its post-fader signal. The
four-bar `minimal` critique cannot grade these extra bars. For a suggested
fix to the opening, take one non-null `fix` recipe, add the reviewed copy's
revision, and plan it against that copy before saving another sibling.
Measure both ranges again, since a fader edit can affect the whole song.

## Pair with a running desktop (optional)

![Agent Link starts with status-only access](screenshots/link-access.png)

**Disconnect** or **Ctrl+Alt+D** revokes access. The session lasts up to
30 minutes and ends on project changes. Delete the old pairing file after
disconnecting. A new session always needs a new file.

1. In RizzDAW press **Ctrl+K**, open **Agent Link**, leave **Allow transport** off and start
   a link. Save the fresh pairing file in the suggested private folder. Keep
   it outside the workshop and out of chat, logs and version control.
2. Add `--live-session /absolute/private/Link/pairing.json` to the launch
   command above, using the actual file's absolute local path. Only the host
   supplies the file. On Unix it must belong to you with no group or other
   access. The bridge checks it at startup and again before each request;
   links, malformed data or changed credentials give `invalid_pairing`.
3. Call `rizz_live_status` with `{}`. Read `status.playing`, `position_ticks`,
   `sample_rate`, `tempo_bpm`, `track_count` and `transport_allowed` for the
   paired desktop session. This can differ from any saved workshop file.
4. To control playback, start a link with **Allow transport** enabled and
   restart the bridge with **both** `--live-session /absolute/path/to/new.json`
   and `--allow-transport`. This exposes `rizz_transport` independently of
   `--allow-write`, which only enables workshop writes. Use `{"action":"play"}`,
   `{"action":"pause"}`, `{"action":"stop"}` or `{"action":"seek","ticks":3840}`.
   Only seek takes `ticks`: absolute integer 0–1,000,000,000 at 960 ticks per
   quarter note. Pause holds the observed musical tick. Stop returns to
   the playback start, including the latest seek or resumed position.
   Seek to zero to rewind.
   There are no live recording or project edit commands.

For transport, `accepted:true` means the desktop accepted the request. The
returned `status` is an observed snapshot and can still show the prior state.
Check `rizz_live_status` again to confirm. On `busy`, close dialogs and return
to the arrangement; `transport_denied` means the desktop link is status only.
After a timeout or connection error, check the desktop before sending another
command. The bridge never retries automatically.

Disconnect in the desktop when finished. Stop the bridge and discard the old
pairing file. After disconnect, expiry or project change, pair afresh and
restart the bridge. Use a trusted machine: the bridge sends the pairing token
to `127.0.0.1` on the paired port, without authenticating the listener. Each
live tool call opens one connection with a two-second I/O deadline and one
UTF-8 JSON line each way (16,384 bytes including the newline).

## Listen to a saved copy

Start the bridge with **`--allow-review`** and a matching CLI, then refresh
`tools/list`. This permission is independent of `--allow-write` and desktop
transport. It adds two read-only tools. For `rizz_listen`, omit `track` to
measure the master or specify an exact unique name for the post-fader tap:

```json
{"song":"Orchard/Song.rizz","range":"1:2"}
```

`rizz_critique` compares the saved mix against an installed ID returned by
`rizz_style`. It returns findings and proposed edits. Use a range within the
style's first arrangement. For example, `minimal` schedules four bars even
if your song repeats those sections. Review any suggestion with `rizz_plan`
and the measured revision before acting on it.

```json
{"song":"Orchard/Song.rizz","style":"minimal","range":"1:4"}
```

For the [standalone 32-bar drop](agent-guide.md#a-standalone-32-bar-drop),
use the CLI's `critique ... --section Drop`. The bridge compares against
the full song's section order, which begins with the Intro. It has no
section override.

Both take inclusive first:last bars. Read `revision` and `report` in the
result. A listen report omits dense spectral frames; the
[CLI](agent-guide.md#a-four-bar-listening-loop) provides those. The bridge
uses a private copy of a saved `.rizz` and its project-relative WAVs, including
inactive sources. It rejects plugins, links, missing media, conflicting paths
and inputs that change during the measurement. Keep all assets at most one
directory below the workshop root. Projects are limited to 2 MiB, WAVs to
96 MiB combined, and each review to a shared 30-second deadline. File reads
check the deadline between chunks. The bridge handles one request at a time;
a queued client cancellation cannot interrupt a running review. Try a shorter
range for oversized reports. Forge plays through its compatibility print.

## Desktop permissions

Version 1 pairings allow status and optional playback only. The desktop
rejects negotiation, selection, proposal and receipt requests even when the
client has transport permission. Proposal support requires a fresh v2
pairing with mutual authentication on every connection. That transport is
pending implementation. Prototype users will need to pair again. Keep v1
credentials private; there is no automatic upgrade or downgrade.

For contributors, the [local decision and audition journey](evidence/T-195-journey-linux.md)
uses a test-only server. `tools/test_link_proposals.py` uses synthetic
credentials and `tools/test_workshop_review.py` exercises a fake workshop. The
[activation draft](changes/CR-draft-T-195.md) tracks the listener identity
requirement. Keep those fixtures separate from real pairing files.

## Measure or make a beat

Call `rizz_wavs` with `{}` to list workshop WAV filenames. Pass one to
`rizz_analyze`, for example `{"wav":"Drums.wav"}`. Both tools work read-only.
The report includes duration, sample peak (not true peak), clipped sample
count, RMS, stereo correlation and integrated LUFS. Some values can be `null`,
for example correlation on mono audio or loudness on silence.

To check timing, call `rizz_align` with two files from `rizz_wavs`:

```json
{"reference":"Cue.wav","recorded":"Takes/Loopback.wav"}
```

Use the same sample rate and time origin, with one distinctive cue near the
start. Positive `lag_frames` and `lag_ms` mean the recording is late. For
example, 480 frames at 48 kHz is 10 ms late; `correction_ms` is then −10 ms
assuming zero prior offset. `confidence` measures match strength, not a
probability. If the signal is too quiet or ambiguous, try a clearer cue.
This read-only comparison doesn't change a file or the desktop record offset.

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

`rizz_new_song` makes the plain three-track starter. It doesn't accept a
style ID. For a seeded style start use the [CLI](agent-guide.md#a-four-bar-listening-loop).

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
- The CLI commands include `style list`, `actions`, `inspect`, `plan`, `apply`, `new-song`, `beat`,
  `analyze`, `align` and the optional `workshop-report` adapter. The bridge passes recipes and rack
  objects on stdin. Audio export remains a CLI operation.
- The client sends `initialize`, then `notifications/initialized`, then
  `tools/list` or `tools/call`. `ping` is supported. Send one UTF-8 JSON object
  per line (1 MiB including newline). Each CLI call has 30 seconds; after a
  timeout check `rizz_songs` or `rizz_wavs` before retrying a save.
- Read `result.structuredContent` or the same JSON in `result.content[0].text`.
  On `isError`, check `error.code`, `error.message` and, for a bad action,
  its zero-based `error.index`. Unknown tools and malformed requests return
  JSON-RPC errors. To test a build in a temporary folder, run
  `python3 scripts/check-mcp.py --cli /absolute/path/to/rizzdaw-cli`.
