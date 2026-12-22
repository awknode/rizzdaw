# FW289–300 — companion duets for the twelve-sound bank

This packet turns the FW265–276 bank into six small editable companion duets,
one per register/response pair. It is Studio Ensemble browser + CLI runner
evidence only. Lucas's exact phrase sheet was not available in this lane, so
the duets use the published D-minor/108-BPM grid plus explicit provisional
gaps rather than claiming avoidance of his real entries.

## Grid and provisional gaps

- Grid: D minor, 108 BPM, 4/4, `Dm–Bb–F–C` twice per 8-bar cell.
- Provisional gaps intentionally left free: bar1 beat1, bar4 beats3–4, and
  the second half of bar8.
- Because Lucas's exact phrase sheet was unavailable, these are provisional
  gaps only; no exact non-doubling claim is made.

## Ordered pairs

1. Anchor Wire Sub / Copperline Electric Bass — sub pickup and electric response.
2. Prism Reed Pluck / Vector Reed Articulator — pluck question and articulated answer.
3. Aerial Field Atmosphere / Copper Chorus Poly Keys — pad space and keys syncopation.
4. Meridian Bright Lead / Smoked Glass Lead — bright call and dark counterline.
5. Shuttered Choir Gate / A7 Horizon Transition — gated texture and transition.
6. Bloom Grid Percussion / Velvet Response Performance — percussion grid and velocity response.

`fw289-300-companion-index.json` is the reusable ordered recipe set/index. It
contains per-pair recipes, playable ranges, roles, articulations, note counts,
written ranges and how to hear each part.

## Verification shape

Each pair is generated from blank, foundation and duet recipes, then validated
and inspected in fresh CLI processes. Saved/reopened note counts match the
index for all six pairs. Every pair render is nonzero and unclipped with exact
left/right/mid metrics and headroom margin in `fw289-300-evidence.json`.

## Four fallbacks

1. Single-hand voicing: reduces Copper Chorus Poly Keys simultaneous chord
   stabs to one note per attack.
2. Sparse accompaniment: keeps every other Copperline Electric Bass response.
3. Softer register demo: transposes both leads down one octave and lowers
   velocity.
4. Simplified gate: reduces Shuttered Choir Gate to fewer, shorter, softer
   pulses.

All four validate, inspect, render nonzero/unclipped and are distinct from
their base pair renders.

## Limits

Short playable companion demonstrations, not full arrangements. Offline CLI
validation/render evidence only; no acoustic listening, realtime CPU, Studio
browser presentation or hosted-performance claim. No program-change behavior
is claimed.
