# FW253–264 — original complete production and executable phrase map

This packet turns the six ensemble-voice handoffs into one original, complete
production rather than disconnected hash studies. It is private interface and
CLI evidence only: no generated project, WAV, media or binary is committed or
uploaded, and no acoustic-listening or hosted-performance claim is made.

## Accepted grid and form

- Key/meter/tempo: D natural minor, 4/4, 108 BPM.
- Accepted grid: 8-bar phrases `Dm–Bb–F–C` twice, turnaround `A7`.
- Complete form: intro bars1–2, phrase A bars3–10, phrase B bars11–18,
  turnaround bar19 (`A7`), release/ending bar20 (`Dm`).
- CLI: exact locked `b69ce251d5c3d65bd0e4a32b2345f06934e41803`.
- Voices: Hush Felt Keys, Lantern Field Pad, Twine Octave Bass, Copper Rain
  Mallet, Glass Meridian Lead and Static Bloom Percussion.

## Staged editable recipes

1. `fw253-foundation-production-a/b/c-recipe.json` — blank-project foundation,
   six Forge voices, 108 BPM and master trim. The foundation is split into
   three ordered recipes because one combined six-voice/20-bar live-forge
   recipe exceeds the CLI's 64 MiB per-recipe backing budget.
2. `fw254-bass-pickup-recipe.json` — bass roots and eighth-tick pickups.
3. `fw255-responding-lead-recipe.json` — restrained phrase-A calls and denser
   phrase-B responses.
4. `fw256-chord-motif-recipe.json` — syncopated chord motif.
5. `fw257-evolving-pad-recipe.json` — sustained evolving harmony.
6. `fw258-rhythm-recipe.json` — percussion rhythm plus mallet transition color.
7. `fw259-textural-transitions-recipe.json` — `Production Air` return, sends,
   return moves and shared matrix-depth lanes.
8. `fw260-reversible-variation-recipe.json` — phrase-B velocity/gate variation.
9. `fw260-inverse-variation-recipe.json` — exact inverse used for closure.
10. `fw261-contrasting-orchestration-recipe.json` — patch-only orchestration
    contrast.
11. `fw262-intro-release-ending-recipe.json` — intro lift, release and ending
    volume shaping.

## Musical handoff studies inside the production

- **Exposed tails:** pad release and `Production Air` expose handoff ring-out;
  the ending automation leaves a controlled tail rather than a hard stop.
- **Offbeat pickups:** bass anticipates harmony changes by 240 ticks while the
  4/4 bar grid remains unchanged.
- **Inversion response:** lead call/response writing uses contrary contour and
  register answers; the packet does not claim transform-level inverse
  equivalence for this compositional inversion.
- **Attack contrast:** short mallet articulations contrast with longer lead
  gates; phrase-B variation halves selected gates exactly.
- **Shared timbre changes:** Pad, Lead and Percussion matrix-depth lanes move
  together through the production while preserving patch identity.
- **Register:** lead responses climb through phrase B, then the octave-down
  fallback checks the same production one octave lower.

## Dry comparison and reversible variation

The dry comparison is rendered after the five note layers but before textural
transitions, variation, orchestration and intro/ending shaping. It therefore
uses the same core arrangement as the expressive final production.

The reversible variation selects phrase-B Lead and Keys rows in
`ticks 38400..53760`, applies velocity `+6` and halves gates. Measured rows:
Lead16, Keys20. All measured durations halve exactly; the inverse restores the
ordered note rows exactly, and the inverse project file is byte-identical to
the pre-variation transitioned project in this deterministic chain.

## Fresh-process reopen/export evidence

Every CLI invocation is a fresh process. Final project validation and inspect
passed, and two independent final render/export invocations are bit-identical.
The machine-readable phrase map for Lucas is
`fw253-264-phrase-map.json`; it includes form, section tick ranges, production
roles and host-unit suggestions for the six studies.

## Stereo metrics: exact definitions

- Left/right are computed independently. For each channel,
  `peak = max(abs(sample))` and `RMS = sqrt(mean(sample^2))` over the exact
  frame range.
- Mid is not a channel copy: first construct `mid[n]=(left[n]+right[n])/2`,
  then compute the same peak/RMS on `mid`.
- Section frame boundaries are `round(tick * 48000 * 60 / (960 * 108))`;
  ranges are half-open `[start,end)`.
- Evidence JSON reports whole-render and per-section left/right/mid values
  separately.

## Four independent fallbacks

1. **Sparse duet:** Lead/Bass only (58+44=102 notes; the other four voices are
   empty), then the same production transition/orchestration/ending treatment.
2. **Alternate meter phrasing within 4/4:** percussion accents regroup as
   3+3+2 inside unchanged 4/4 bars. Representative bar offsets move from
   `[0,1920]` to `[0,1440,2880]`.
3. **Octave-down study:** every final-production Lead row transposes exactly
   `-12` semitones with matching starts, durations and velocities.
4. **Low-polyphony voicing:** capacities reduce from the performance bank to
   Keys4/Pad3/Bass2/Mallet3/Lead2/Percussion4 while note rows remain intact.

All four fallback renders validate and are distinct from the final production
render.

## Limits

Offline render/hash/peak/RMS evidence only. No acoustic listening, realtime
CPU, Studio/Rune integration, commercial-host or acoustic-output claim.
Reduced polyphony does not expose steal-order diagnostics. The production is
complete but compact; it is interface evidence, not a release song.
