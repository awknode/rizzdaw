# Blend two audio clips

Move two audio clips onto one track so the second starts before the first
ends, but extends past it. Right-click either clip and choose **Crossfade
overlap**. The aqua X marks the equal-power blend. Drag the incoming edge to
change the duration. Choose **Remove crossfade** to return to the usual
later-clip-wins playback. The menu applies to crossings touching the selection.

Turn on **X-Fade** next to the snap grid to create transitions automatically
when you move, nudge or trim clips. It starts off. Turning it off leaves
existing transitions intact. Both actions are also available in the command
palette under “crossfade”. A move or trim and its transition undo together.

Only isolated partial overlaps of two audio clips qualify. Stacked takes,
three-way overlaps, missing media and editable instrument or drum patterns
do not qualify. The transition follows the two clips, goes silent when they
separate and returns if the same pair crosses again in the same order.
Clip gain and individual fades still apply during the blend.

## Trim or repeat

Drag a side below the top corner to preview the new length. Release to
commit, or press **Esc** to cancel. Hold **Alt** to bypass snap. You can
restore trimmed material up to the source boundaries. Top corners adjust
individual fades. **Shift-drag the right edge** outward for whole copies
of the current clip, up to 64 per gesture. For pitch-preserving time
stretch, use [Sampler](studio.md).

## Project compatibility

The incoming clip carries `org.rizzdaw.crossfade.v1` in its existing
passthrough object. Its value is the outgoing clip ID string. A missing or
mismatched predecessor cannot blend with an unrelated clip. Older builds
preserve the field but play the later clip alone. Neither audio file changes.
