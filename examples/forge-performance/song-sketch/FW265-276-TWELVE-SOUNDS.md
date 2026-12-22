# FW265–276 — twelve purpose-built sounds and register/response demos

This packet builds twelve original Forge performance sounds in the existing
visual-model evidence lane. It is Studio preset-selection and CLI evidence only:
no generated project, WAV, media or binary is committed or uploaded, and no
acoustic-listening or hosted-performance claim is made.

## Exact CLI

- Commit `db0b9ff0f86af74bcd9613da0c22f2883f142a3c`
- Parent `fd9aff06648565430e978ed7c71cdceccc4c7957`
- Tree `a8d1b08d9908f21321e79cd0d6afff1576355b76`
- Binary SHA-256 `38ddf6712a1c053764f1a044e516e4d360dfa42da0dd6349763e65f3c94b6719`
- Actions schema SHA-256 `09725eefd3b915ec2570657e512603266a76d4ea5c6e877ef68d3da415350aa5`, 29 actions

## Compact Studio role index

`fw265-276-studio-role-index.json` is the compact index intended for Studio
preset selection. The six register/response pairs are:

| Pair | First sound | Second sound |
|---|---|---|
| low-end register/response | Anchor Wire Sub | Copperline Electric Bass |
| harmonic attack/response | Prism Reed Pluck | Copper Chorus Poly Keys |
| synth body/response | Vector Reed Articulator | Aerial Field Atmosphere |
| lead contrast/response | Meridian Bright Lead | Smoked Glass Lead |
| texture motion/response | Shuttered Choir Gate | A7 Horizon Transition |
| performance response | Bloom Grid Percussion | Velvet Response Performance |

The 12 ordered demo bars are practical one-bar playing demonstrations. They
cover sub, electric-style bass, pluck, articulated synth, atmospheric pad,
poly keys, two contrasting leads, gated texture, transition, percussion and a
velocity-responsive performance patch. The original demo project contains 86
written notes. Every patch file is a reproducible original parameter definition
under `performance-sounds/`.

## Per-sound practical registers

| Sound | Intended part | Practical range |
|---|---|---|
| Anchor Wire Sub | sub bass roots and fifths | 24..40; demo 26..38 |
| Copperline Electric Bass | electric-style picked bass movement | 28..48; demo 31..46 |
| Prism Reed Pluck | short harmonic pluck arpeggios | 55..79; demo 58..77 |
| Vector Reed Articulator | articulated synth stabs/answers | 48..72; demo 50..72 |
| Aerial Field Atmosphere | slow atmospheric harmony bed | 45..72; demo 46..70 |
| Copper Chorus Poly Keys | polyphonic chord comping | 53..81; demo 53..79 |
| Meridian Bright Lead | bright agile lead lines | 67..91; demo 69..86 |
| Smoked Glass Lead | dark legato lead answers | 55..79; demo 57..77 |
| Shuttered Choir Gate | rhythmic gated texture pulses | 48..76; demo 50..74 |
| A7 Horizon Transition | rising transition/turnaround color | 36..84 as pitched effect-like rows |
| Bloom Grid Percussion | noise-grid percussion accents | 35..72 timbral rows, not harmony |
| Velvet Response Performance | velocity-responsive keys/leads | 48..84; demo 50..81 |

## Expressive mapping and macro boundary

The CLI patch format exposes matrix routes and sources, not named performance
macro objects. Therefore this packet does **not** claim macro support. The role
index records only true mappings: matrix slot, source, destination, wire depth
and signed depth. Any desired single control such as “Macro 1” is documented
as a mapping gap rather than invented.

## Identity-preserving variation

`fw265-276-identity-variations-recipe.json` applies only small patch moves:
filter cutoff `+0.03` and matrix-slot-1 wire depth `+0.02` where present. Note
rows are unchanged for every sound. The variation render is distinct from the
original, while patch names, roles, routes and musical intent remain stable.

## Headroom and stereo metric definitions

- Left/right are computed independently: `peak=max(abs(sample))`,
  `RMS=sqrt(mean(sample^2))`.
- Mid is computed only after constructing `mid[n]=(left[n]+right[n])/2`.
- At 100 BPM and 960 ticks/beat, one bar is exactly 115,200 frames at 48 kHz.
  Demo-bar ranges are half-open.
- `demoBarHeadroomMargin = 1 - max(left peak, right peak)` in that demo bar
  after the master trim. This is rendered-mix margin, not raw oscillator or
  true-peak headroom; release tails can enter the next bar.

Exact whole-render and per-demo-bar left/right/mid values are in
`fw265-276-evidence.json`.

## Optional `db0b9ff0` feature checks

Two bounded feature checks are executable and distinct:

1. `fw265-chord-inversion-feature-recipe.json` applies
   `chord_inversion:+1` to the complete first Copper Chorus Poly Keys attack.
   Original keys `[53,60,64]` become `[65,60,64]`; the lowest voice rises by
   exactly 12 semitones.
2. `fw265-swung-grid-feature-recipe.json` applies quantize
   `{grid_ticks:240,strength:100,swing:18}` to Prism Reed Pluck. Five rows move;
   exact original/swung rows and start deltas are recorded in evidence.

## Limits

The demos are compact register/response demonstrations, not complete songs.
Rendered headroom is after master trim and may include tails. Transition is a
pitched Forge voice used as transition color, not dedicated noise/riser DSP.
No acoustic listening, realtime CPU, Studio/Rune integration or commercial-host
claim is made.
