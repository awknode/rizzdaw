# Freeze a native MIDI track

Select a synth clip in Arrange, then choose **Freeze track** in Studio's
MIDI tools. The source is the **stored** MIDI across the selected track.
Use **Update MIDI clip** first if you want to include piano roll draft edits.
Wait for the freeze notice before making another project edit. A changed
project cancels the pending render rather than applying stale audio.

Frozen clips play WAVs. Track mix, routing and effects remain live. Clip
edits, overdubs to the frozen track and project tempo changes require
unfreezing first. Click the track's clip and choose **Unfreeze track**, then
click the clip again to edit its notes. Each transition is one undo step.
Use **Collect and Save** to move a project with its audio. If the WAV is
missing, the frozen clip is silent but unfreezing restores the stored MIDI.

## Integration points

- `rizz_engine::freeze::ensure_editable(track)` gates assignment and source
  edits. Check it again at async commit; undo can change the target. For UI
  state use `is_frozen(track)`. The lock covers mixed tracks as a unit.
- Only v1 native synth recipes are rendered. `render_native` uses the same
  compiler and voice renderer as live playback at the original backing's
  native rate. If track presets override per-clip tone, pass a resolved
  temporary clip to `render_native` in `media/freeze.rs`, keeping the
  original unchanged for `store`. Route any future external instrument
  through its own trusted worker or reject it before native rendering.
- The complete `org.rizzdaw.pattern` value moves to `org.rizzdaw.freeze`
  on each rendered clip. No project path or plugin instructions are added.
  The new normal media reference remains as the up-to-date fallback on
  thaw. Identical verified previous WAVs can be reused. Original files are
  never overwritten. The render budget is 12 million native frames per
  clip and 24 million frames per track (charging the larger of native and
  engine-rate lengths per clip).
