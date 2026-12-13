# Arrangement recipes in RizzDAW 0.2

Use `rizzdaw-cli overview Song.rizz` for the arrangement and `rizzdaw-cli
inspect Song.rizz` for the full notes, drum steps, media, devices and routing.
Both report the same IDs and file revision. Keep the `revision` in your
version 1 recipe and use IDs instead of ambiguous names. See the
[agent guide](agent-guide.md) for the saved-project workflow.

## Read the structure

- `overview.end_ticks` is the last exclusive clip end. `bars` counts 4/4
  bars from tick zero, rounding up. Empty arrangements have zero bars.
- `tracks[].overview` gives the Mix Map role, clip count, first start and
  last end (null on empty tracks), MIDI and rack clip counts, and internal
  gaps and overlaps. A clip starting before the furthest earlier end counts
  as one overlap. Touching edges count as neither a gap nor an overlap.
- `tracks[].clips[]` includes the timing, source frame offset, gain, fades
  and any `crossfade_from` clip ID. A valid synth `midi_summary` gives
  pattern bars, tone, root pitch class, scale, note count and key range
  (null for no notes). A `rack_summary` gives swing, total hits and hits by
  pad sound. A nonzero step counts as one hit.
- Project `overview.note_count` and `overview.rack_hit_count` count the
  complete saved patterns once per clip, including muted and trimmed
  material. These are structural counts, not a playback analysis. The
  top-level `rack_summary` describes the separate Studio draft and does
  not contribute to the totals. Unsupported tags report `midi_error` or
  `rack_error` instead of contributing guessed counts.

`inspect`, `plan` and `apply` include the same summaries, under `state` for
the last two. This also exposes the summaries to existing recipe clients.

## Try a transition

Starting with a saved 120 BPM song and no track named Beat, print a one-bar
WAV beside the project:

```sh
rizzdaw-cli beat breaks beat.wav --bpm 120
rizzdaw-cli overview Song.rizz
```

Save this as `join.json`. Add the revision from the preceding command as a
top-level `revision` field for a guarded edit.

```json
{"version":1,"actions":[
  {"op":"audio","file":"beat.wav","name":"Beat","repeat":2,"rack":"breaks"},
  {"op":"trim","track":"Beat","clip":"Beat 1","edge":"start","delta_ticks":60},
  {"op":"clip","track":"Beat","clip":"Beat 1","gain_db":-2.375,"fade_in_ticks":120,"fade_shape":"linear"},
  {"op":"clip","track":"Beat","clip":"Beat 2","fade_out_ticks":240,"fade_shape":"equal_power"},
  {"op":"crossfade","track":"Beat","left":"Beat 1","right":"Beat 2","length_ticks":120}
]}
```

```sh
rizzdaw-cli plan Song.rizz join.json
rizzdaw-cli apply Song.rizz join.json Joined.rizz
rizzdaw-cli overview Joined.rizz
```

Beat 1 now starts at tick 60 and still ends at 3840. Beat 2 moves to
3720, so the transition overlaps for 120 ticks. New IDs in a plan are
provisional. Inspect the written file for the final IDs.

## Edit rules

- `clip` sets absolute values. `gain_db` takes fractional dB from −120 to
  +24 or the string `"-inf"` for silence. `fade_in_ticks` and
  `fade_out_ticks` must fit together within the resulting length;
  `fade_shape` applies to both. Zero clears an edge. `start_ticks` moves the
  clip without changing which audio it starts on. `source_offset_frames`
  selects an exact first frame inside the media at its native rate. For
  example, set it to 441 to skip 10 ms of a 44.1 kHz recording.
- `trim` moves `start` or `end` by signed `delta_ticks`; positive means
  later. The other edge stays put. A start trim adjusts the source offset
  at the current tempo and native sample rate. A shortened clip reduces
  fades only as needed, starting with the edited edge. Leave at least one
  tick, start at or after zero, and end by tick 1,000,000,000. Check
  `warnings` for source ends that playback must clamp.
- `crossfade` links two consecutive audio clips on one track. For an
  existing partial overlap omit `length_ticks` to keep both positions.
  For touching or partially overlapping clips, supply a positive length
  shorter than either clip to move only the right clip. Gaps, nested
  clips, MIDI patterns and third clips in the transition are rejected.
  The 0.2 engine blends the actual available overlap at equal power, on
  top of any individual fades. Older engines use latest-clip-wins.
- The link stores the left clip's ID on the right clip. Later edits that
  separate the pair or break adjacency can leave a stored but inactive
  link. To remove it and keep both positions, use
  `{"op":"uncrossfade","track":"Beat","clip":"Beat 2"}`. Use `clip` to
  reposition the right clip separately if desired.

`rizzdaw-cli actions` lists fields and examples. A rejected action reports
its zero-based `error.index`; no partial batch is published.
