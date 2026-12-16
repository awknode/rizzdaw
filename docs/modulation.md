# Modulation · change the rhythm of a sound

**NL1 development preview.** A low frequency oscillator (LFO) moves a
control while a note plays. A route says which control and how far. A rate
pattern changes the speed of that movement. Try these separately on a copy
of the [Forge triplet patch](forge.md).

## Follow a route

Open **Project → Forge instrument…**, choose the track and switch to **Mod**.
In **MODULATION MATRIX**, find the row with **Source** `lfo1` and
**Destination** `filter1.cutoff`. On **Wobble 1/8T** this is slot 1.

* Turn **Depth** down to zero to hear the base cutoff. Bring it back slowly.
  Negative depth reverses the direction. **Via** scales the movement with
  another signal. Leave it at **None** for this test.
* For a new patch, **Add route** starts that same connection at zero depth.
  Avoid doubling an existing route. There are 16 slots. **Remove route**
  clears the route and its depth override.
* Select **LFO 1**. **Division** follows tempo. **Free rate** sets speed in
  Hz when **Division** is `free`. Clear the pattern first. Use `transport`
  for **Origin** with **Global** enabled. **Phase** shifts the starting point. **Bipolar** lets
  the signal swing to both sides of zero. **Delay** waits before modulation
  starts; **Fade** brings it in gradually.

Use **Apply** and replay the same phrase for each comparison. If the change
is hard to hear, try a brighter wavetable or lower the base **Cutoff**.

## Fit four speeds into one bar

1. On **Mod → LFO 1**, expand **Rate pattern**. With no pattern, choose
   **Start pattern**. It supplies `1/4`, `1/8`, `1/8T`, `1/16`, each lasting
   `1/2` (two beats in 4/4). The initial phrase spans **two bars**.
2. Set **Length** to `1/4` on each row. Leave **Rate** as supplied. With
   **Fine** at 1, count one, two, three and four cycles on successive beats.
   At 140 BPM the third beat runs at 7 Hz.
3. Try `hold` as a **Rate** to freeze phase. **Continuous phase** carries
   phase across changes; leave it off to restart at each step. **Add step**
   extends the sequence up to 32 steps. **Clear pattern** returns to the
   selected division.

To change the contour instead, select `steps` under **Shape**. **Step count**,
**Step 1** and **Glide 1** edit values and transitions within a cycle.
For motion tied to the life of each note, look under **ENVELOPE** for
**Attack**, **Decay**, **Sustain** and **Release**.

## Choose the right recipe

| Want to… | Use |
| --- | --- |
| Change the patch's own pattern | `forge` with `set["lfo1.pattern"]`; each entry in `steps` has `length` and `rate`. |
| Add a timed sweep to an existing sound | `wobble` with `pattern`, `step`, `depth` and optional `bars`. Repeating it adds another source. |
| Route a track source | `modulate` with `source` and `targets`. A Forge target uses `param:"forge:osc1.pos"` without `device`. |
| Draw a specific change over song time | `automate` with `target:"forge:filter1.cutoff"` and `points` in ticks and Hz. |

Track sources occupy separate slots (0–7). Forge prints require self-contained
motion. See [track modulation and automation](agent-modulation.md) for source
restrictions, [Make it wobble](agent-guide.md#make-it-wobble) for a complete
recipe and [Listen](listen.md) for beat-by-beat checks.
