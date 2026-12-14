# Groove · shape a piano roll performance

In **Studio → Piano roll**, draw or load a few notes. Try four quarter notes
with the grid at 1/16. Select a note and open **Groove**. In short or narrow
docks, look in **Edit** for both **Groove** and **Paint velocity**.

1. Choose **Chords**, C Major, and **All notes**. The outlines are the original
   notes; the solid notes and velocity stems show the proposed performance.
2. Click **Preview** (Ctrl+Space in Studio) to hear the synth or the current
   sampler. Changing settings stops that snapshot. Preview again to listen to
   the new one. Null audio shows a silent playhead.
3. **Commit groove** puts the result in the piano roll draft in one edit.
   Reopen Groove and try **Arpeggio** with a 1/16 division and an 80% gate.
   Commit, then try **Pocket**. Use the roll's Undo/Redo to compare stages.
4. **Cancel** leaves the draft and history alone. To keep committed notes,
   save the project. Use the usual Studio add/update controls to put the
   draft on the timeline. When editing a borrowed clip, committing counts as
   an edit and replaces the parked draft.

## Choose what changes

[Change the timing at bar 5](flow.md#change-the-timing-at-bar-5) shows how
to compare the new note starts against the original outlines in Night Market.

**Scope** starts on **All notes**. **One note**, **Same pitch**, **Same start**
and **Same bar** use the selected note as an anchor (otherwise the first
stored note). Change **Note #** for another anchor. Numbers follow storage
order, not necessarily time. Check the displayed pitch, tick and velocity.
Scope applies to starts, including notes outside the visible page. Use the
bar and pitch controls to inspect them. Drag a numeric control or click and
type a value. A beat is 960 ticks; a sixteenth is 240 ticks.

| Tool | What to listen for |
| --- | --- |
| Pocket | Combines swing, velocity accents on quarter beats, and seeded timing and velocity variation. |
| Swing | 50% is straight. At 60%, the second of two 240-tick divisions lands at tick 288. Snap blends the original start with the swung grid. |
| Humanize | Vary timing and velocity by the indicated maximums. **Link starts** keeps simultaneous attacks together while varying individual dynamics. |
| Timing | Shift by signed ticks and scale gate length. Starts and ends stay inside the pattern. |
| Velocity ramp | Set first and last velocities, interpolated by start time. A single onset uses the first value. |
| Probability | **Keep %** chooses a fixed subset. Link starts to keep or skip entire chords. Commit removes skipped notes. An empty result cannot be committed. |
| Repeats | Divide each note into 2–16 hits. At 100% gate the last hit ends exactly at the original end, even with indivisible tick counts. |
| Ghost notes | Add quiet, half-division pickups one division early, skipping occupied spaces at the same pitch. |
| Fit scale | Move to the nearest degree of the chosen root and scale; ties go lower. |
| Chords | Start with a melody. Fit each root to the scale and stack alternate degrees, optionally adding a fourth voice or raising one or two low voices an octave. Both scale tools set the roll's overall scale highlighting. |
| Inversion | Raise the lowest voice or lower the highest voice by an octave. |
| Strum | Delay successive pitches low-to-high or high-to-low by the spacing in ticks. Ends stay fixed. |
| Arpeggio | Cycle pitches up or down over the longest note in each chord at the chosen division. Short chords can fit fewer steps than voices. |

Inversion, Strum and Arpeggio group **exactly simultaneous** starts. Apply
these before individual timing changes. Single notes in a mixed phrase are
left intact. Extreme pitch, density or spacing choices can prevent a valid
preview. Reduce the effect or narrow the scope. The roll holds up to 4,096
notes and 16 bars; the usual preview/print resource limits still apply.

## Paint by hand

Toggle **Paint velocity** and sweep across the **PAINT** lane under the roll.
Higher is louder. The stroke interpolates between pointer samples, including
all pitches starting under it. Release to finish one undoable stroke. Turn it
off to return to individual velocity handles. For a precise keyboard-entered
level, use Groove → Velocity ramp → One note instead.

**Reroll** advances a seed. With the same notes, order and settings the result
is repeatable. Preview settings and undo history are local to the editor;
only committed pitch, attack velocity (1–127), start, duration and existing
pattern fields are saved. Probability does not reroll during playback. These
expression tools shape note attacks and gates; they do not create controller,
pressure or pitch-bend lanes. The original-note outlines are a preview aid,
not a second track.
