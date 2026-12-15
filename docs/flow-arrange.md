# Flow · Arrange

Select clips on the timeline. Shift-click to add clips across tracks, or use
**Select track clips** for the active track. Check the counts in Flow before
applying an edit. Adjusting a number only changes the draft. Each successful
edit takes one Undo; if any clip fails validation the whole edit is cancelled.

## Move a phrase or close a gap

1. Enter an **Offset** in ticks (960 per beat; 3840 per 4/4 bar). **Reverse**
   switches direction. Choose a grid and check the start → destination readout.
2. **Move snap** pulls the earliest selected start toward the nearest grid
   line. At 0% the raw offset wins; at 100% the start lands on the grid.
   Halfway ties go forward. Hold **Alt** while clicking to bypass the pull.
   For example, starting at 10 with offset +180, grid 240 and strength 50%
   lands at 215. Other clips get the same delta, keeping their spacing.
   These settings apply to the Flow move buttons; timeline drags have their
   own grid.
3. **Move** shifts only the selection. **Ripple move** also shifts every clip
   starting at or after each affected track's first selected start. Earlier
   clips stay put. Moving before zero is rejected. Overlaps are allowed.

**Ripple delete** deletes the selection and closes its occupied time on each
affected track. Overlapping intervals count once, and gaps between cuts stay
intact. If an unselected clip crosses a cut, select the other layer too or
use ordinary Delete. Ripple affects clips; markers, loop, automation and
tracks without a selection stay anchored.

## Adjust the sound

- Trim an audio clip to leave spare material. **Slip** reads a different
  part of the same file while keeping both timeline edges fixed. Positive
  offsets read later audio. Slip uses the raw tick offset at each file's
  native rate. It rejects patterns and slips beyond the source.
- **Set gain** applies an absolute level (−96 to +24 dB); **Silence** sets
  −∞. Set 0 dB to return to unity. This does not move the mixer fader.
- **Set fades** applies both lengths in ticks and the chosen curve. Their
  sum must fit the shortest selected clip. Set both to zero to clear them.
- **Crossfade overlaps** blends isolated partial overlaps touching the
  selection. Use **Remove crossfades** to restore later-clip-wins playback.
  See [crossfade eligibility and playback](arrange-crossfades.md).

## Duplicate a track

**Duplicate track** inserts a copy after the active source track and selects
it. Media files are shared. Clips, devices and CLAP instances get fresh IDs;
source-edit links detach. Crossfades and comp pairs within the copy point at
the copied clips. The device chain retains order, settings, bypass and
checkpointed plugin state. Instrument steps target the new instance. A plugin
must still be available and authorized to play.

The copy inherits folder, mute, level, pan, mix automation, output, send and
duck source. Solo is off and the Mix Map position resets. Other tracks keep
their routes. Both tracks can sound together, so check the level. Unfreeze
first. Groups, returns, invalid routing, unsupported link or plugin automation
data, and devices with opaque extra settings cannot be copied safely here.

## Edit time across all tracks

Place the playhead where the change should begin. Set **Timeline bars**
to 1–64 (3,840 ticks per bar), then choose **Insert bars** to open a gap
or **Delete bars** to close one. The start stays at the playhead, even
between beats. Choose **Duplicate** beside a section to insert a copy
immediately after it. Each operation takes one Undo or Redo.

Ranges include the start and exclude the end. Crossing clips split at the
cut, keeping their source offsets and existing source links. Section copies
share media but have independent clip identities and no source links.
Markers, sections and loop boundaries follow the edit. Removing an entire
loop clears it.

When a cut falls inside a fade, the fade keeps its shape and shortens to
fit the piece that retains the original edge. New cut edges have no fade.
Listen at the join after deleting time and adjust the fades if needed.

Keep both clips of a crossfade, or a comp overlay and its source take,
together. They can move, duplicate or be removed as a whole. Copies refer
to their new partners. If an edit would split a pair, affect only one
partner or leave an unresolved reference, the entire edit stops. Move the
boundaries or remove the crossfade or comp first.

Volume, pan and cutoff points move with the music in both mix versions.
Sends and detector keys keep their routing. Effect, instrument-step and
rack macro points also move, including dormant macro lanes. Duplication
copies points inside the range. No edit adds boundary points: a ramp with
anchors on either side of the edit can stretch or shorten. Transport-synced LFOs
and steps keep their rates and phases. Followers still use their input.

Unfreeze affected tracks first. Edits that would retime Forge prints or
their embedded scores are blocked. Tracks with a Forge automation bank
also block time edits: points can extend beyond the last clip, and moving
them requires regenerating the print. Unsupported cue, modulation,
automation or affected link data also stops the whole edit.

## Navigate and organize

Enter a name, then add a marker at the playhead or make a section spanning
the selection. Click a name to seek, **Loop** to set a section loop or
**Remove** to delete a cue. Sections cannot overlap. Use the ruler to refine
labels, bounds and colors. **New folder** groups the selected clips' tracks
(or just the active track if no clips are selected). Fold or expand the
active folder here. Folder membership is visual and leaves routing intact.
