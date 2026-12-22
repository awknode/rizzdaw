# Studio and agent workflow coverage

Source baseline: combined `ef4dba9e3577dda915bb415b8817feb27c5fe017`. The v1 CLI edits saved projects. A future Hermes caller should negotiate with the **executable it will run**. This inventory describes action families, not permission to send keystrokes to a running Studio window.

## Caller protocol

1. Read `rizzdaw-cli actions`. Reject unsupported operations before composing a batch. Read the alternate `midi_clip` signatures `copy_form`, `tick_form`, `tick_copy_form` in addition to the bar-based empty form. Do not treat the conditional Matrix depth targets as extra continuous destinations.
2. Use `blank Song.rizz`, or `inspect` an existing source. Preserve its opaque fields; stop on read-only or relevant warnings. Capture `revision` and real track/clip IDs. `overview` omits individual events.
3. Send `{ "version": 1, "revision": "…", "actions": [...] }` to `plan Song.rizz -`. New IDs in a plan are provisional. Refer to newly created objects within the batch by unique names. Use integer ticks, 960/quarter and 3840/bar. Automation uses project time, MIDI uses pattern-local time.
4. Apply the identical bytes with `apply Song.rizz - Take2.rizz`. Keep prior generations for undo. If the source changed, inspect again and re-resolve the musical selection. On failure read stderr JSON and `error.index` when present; never silently substitute another patch, track or plugin.
5. Inspect and validate the new file. Compare musical landmarks, not random IDs or filenames across independent builds. Audit dry/wet and muted controls. Render to a new path, measure channels and compare matched settings before listening.

Per batch limits: 128 expanded actions, 1 MiB recipe, 32 MiB project, 16 MiB per imported WAV, 64 MiB audio budget. Stage long arrangements as successive guarded sibling projects. A generated silent backing is expected for live Forge; evaluate the rendered signal.

## Capability matrix

| Musician workflow | Available headless operation | Remaining Studio integration or product gap |
|---|---|---|
| Start and navigate | `blank`, `new-song`, `style`, `inspect`, `overview`, `info`, `validate` | Welcome, recent list, active session, open dialogs, tabs, selection, search, template browser and unsaved edits are not controlled. |
| Project history | `plan`, `apply` with revision, adjust by inverse recipe or reopen previous output | No active undo/redo stack control, gesture grouping across batches, dirty confirmation, recovery checkpoint discovery, Save As adoption or crash simulation. |
| Tempo and transport | `tempo` constant BPM, `loop`, explicit render range | No live seek/play, punch, metronome, Link, chase, count-in, tempo map or meter changes. |
| Arrangement | `audio`, `clip`, `trim`, `crossfade`, `uncrossfade`; `midi_clip` for empty or copied sections on one live Forge track | Direct MIDI supports whole move, rename and color. No direct resize, split/tie across cuts, cross-track transfer, ripple, multi-track region clipboard, general duplicate track, freeze or comp lanes. Moving a clip does not move project automation. |
| Piano Roll | `notes`, `compose`, `tone`, `note_edit`: attack range, pitch filter, transpose, timing shift, duration, grid quantize, dynamics ramp, copy | No live audition, ghost context, visual selection, note recording, cross-clip paste, ratchet/strum commands or pattern extension in place. Full note replacement can express some outcomes. |
| Forge | `live_forge`, `forge`, `forge_rack`, `wobble`, `riser`; preset or patch, supported conversion, mapping, saved score and compatibility print | No live preset preview, A/B draft switching, monitor keyboard, oscilloscope, physical controller learning or generic replace-instrument command. |
| Strings, Grains, sampler | Import rendered material via `audio` | Missing typed create/edit/restore, pressure and attack controls, verified grain source/crops, textures, pads, sampler zones and native print. A WAV is not an editable instrument. |
| Rhythm | `beat`, `rack`, `style`, `riser` and explicit MIDI | Missing interactive pad monitoring, capture, native Euclidean Pattern panel and full pattern-to-track editing parity. |
| Media and recording | Sibling WAV import, trims, fades, `align` measurements | No browser preview, device recording, MIDI port management, take comping, stretch editor, media collection, checksum relink or missing-media repair transaction. |
| Mix and signal flow | `mix`, `bus`, `route`, `add_return`, `routing_recipe`, `master`; inspect graph, pre/post taps where described | No live meter drain, peak reset, linked selection, monitoring, device switching, solo audition gestures or remote mixer window. |
| Effects | `chains`, `insert`, `device` for catalogued built-ins | No generic third-party insert/replacement, editor lifecycle, live authorization, offline repair, hosted auxiliary configuration or platform scan UI. `scan-plugins` is separate from recipe authorization. |
| Automation | `automate`, `modulate`: supported device, macro and Forge targets, explicit signed Matrix depths for occupied routes | No write/touch/latch recording, graphical selection, generic hosted automation editor or direct region clipboard. Send complete point lists; clear a binding before topology changes. |
| Analysis | `analyze`, `listen`, `align`, `review`, `critique`, `workshop-report` | Numerical reports do not establish perceived quality or device performance. Review dry tracks are not post-fader stems. |
| Delivery | `render` float or PCM24, selected block size/rate/range, trusted cache controls | No equivalent single transaction for Studio master + stems with silence report, Collect, delivery UI or monitored playback. |
| Workspace and accessibility | No document recipe | Dock, float, redock, layout recall, keyboard focus, assistive navigation, DPI and display recovery require executable verification. |

## Example: leave the original melody intact

Forge FW287 supplied three rejected recipes (`dec530578`, `experimental/forge-visual-model/song-sketch/fw277-288-evidence.json`). Each returned `invalid_action` at index 0, exit 64. Select a complete simultaneous chord for inversion, place a duplicate at a free tick rather than over the original clip, and remove unknown fields such as `unexpected_key` from `master`. Keep these rejection checks: silently accepting any of the three changes the requested musical edit.

`note_edit` selects original attacks in `[from_tick,to_tick)`. Pitch order is `chord_inversion` (whole, closed, same-onset chord), `invert_key` (MIDI pivot), `diatonic` scale steps, then semitone transpose. Timing order is whole-note `retrograde`, `rhythm_ratio`, `quantize` (boolean or grid with swing 0–60% and strength 1–100%), shift, duration or `length_ratio`, then seeded `humanize`. A release beyond the mirror interval, invalid pitches, collapsed notes or new unisons reject the edit. Velocity ramps follow original attack order. See `apps/rizzdaw-cli/src/studio/phrase.rs` for the exact action schema.

```json
{"version":1,"actions":[
  {"op":"live_forge","name":"Lead","bars":1,"preset":"Gold Finch"},
  {"op":"clip","track":"Lead","clip":"Lead","name":"Question"},
  {"op":"notes","track":"Lead","clip":"Question","notes":[
    {"start":0,"duration":480,"key":60,"velocity":85},
    {"start":960,"duration":720,"key":64,"velocity":92}]},
  {"op":"midi_clip","track":"Lead","name":"Answer","at_tick":4200,"copy_from":"Question"},
  {"op":"note_edit","track":"Lead","clip":"Answer","edit":{
    "from_tick":0,"to_tick":1920,"transpose":7,"velocity_ramp":[100,65]}}
]}
```

See `examples/agent-sections` for an arrangement from blank and `examples/agent-northbound` for the longer section, automation and independent variation checks. Test sources: `apps/rizzdaw-cli/tests/{agent,live_forge,section_clips,duplicate_midi,matrix_depth}.rs`. Use `experimental/rune/src/controller/` and `experimental/rune/src/studio/` to review parity as commands change.
