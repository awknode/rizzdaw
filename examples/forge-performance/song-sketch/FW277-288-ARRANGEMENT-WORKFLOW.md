# FW277–288 — editable arrangement workflow, blockers and musician guide

This packet proves a complete small arrangement workflow using six purpose-built
FW265–276 Forge sounds. It is CLI + Studio browser evidence only: no generated
project, WAV, media or binary is committed or uploaded, and no DSP/dependency
or hosted-integration claim is made.

## Workflow rows

- **FW277 editable duplicate:** the original 8-bar clip on each of six tracks
  is copied to bar9 with `midi_clip.copy_from`. Each copy has independent media
  backing and initially identical notes. Later variation changes reprise clips
  without changing source clips.
- **FW278 reusable harmonic cell:** 8 bars of `Dm–Bb–F–C` twice, voiced for
  Aerial Field Atmosphere, Copper Chorus Poly Keys and Meridian Bright Lead.
- **FW279 rhythm cell:** Anchor Wire Sub roots/pickups, Bloom Grid Percussion
  grid and an A7 Horizon Transition lift in bar8.
- **FW280 pattern variation:** reprise-only chord inversion, lead gate/velocity
  change, swung percussion quantize and shorter pad gates.
- **FW281 point automation:** exact Lead volume, Keys pan and Percussion volume
  point lanes.
- **FW282 Matrix modulation:** exact `forge:matrix.1.depth` point lanes for
  Pad, Lead and Keys in wire-depth units.
- **FW283 sends:** Pad/Lead/Transition feed Cell Verb; Keys feeds Cell Echo.
- **FW284 returns:** Cell Verb reverb and Cell Echo delay with exact return
  volume lanes.
- **FW285 gain staging:** exact track volume/pan settings plus master `-2.5` dB.
- **FW286 alternate arrangement:** reprise inversion color, lower lead register
  and displaced percussion; render is distinct.
- **FW287 saved/reopened comparison:** every validate/inspect/render is a fresh
  CLI process; final validation/inspection pass and the repeated primary render
  is bit-identical.
- **FW288 blockers + musician guide:** three real CLI failures are captured
  with exact exit/stderr and plain-language corrections below.

## Editable duplicate evidence

The six copied clips start at project tick `30720` (bar9). Evidence records
source/copy clip IDs and media IDs. All six copies initially equal their
source notes; all six media IDs are independent. Reprise variation changes
Keys, Pad, Lead and Percussion rows while source clips remain unchanged. Sub
and Transition copies remain intentionally unchanged because no variation was
written for those roles.

## Cell facts

- Tempo/meter: 108 BPM, 4/4.
- Cell length: 8 bars; duplicated arrangement length: 16 bars.
- Written cell notes: 235 total — Pad24, Keys72, Lead24, Sub23, Percussion88,
  Transition4.
- The cell is deliberately compact and reusable rather than a release song.

## Real CLI blocker cases

1. **Incomplete chord inversion** —
   `fw287-blocker-incomplete-chord-recipe.json` exits `64`:
   `edit.chord_inversion: tick 0 needs more than 1 voices with distinct pitches spanning less than an octave`.
   Musician correction: select the whole simultaneous chord, not a single-note
   melodic fragment, before inversion.
2. **Overlapping duplicate** —
   `fw287-blocker-overlap-duplicate-recipe.json` exits `64` because a copy at
   bar1 overlaps the source clip. Musician correction: place copies at a free
   bar/tick; adjacent clips are allowed, overlapping live-Forge MIDI clips are
   not.
3. **Unknown recipe key** —
   `fw287-blocker-unknown-key-recipe.json` exits `64`:
   `master: unknown field "unexpected_key"`. Musician correction: recipes are
   strict and all-or-nothing; remove unknown fields rather than expecting them
   to be ignored.

## Stereo metrics and headroom definitions

Left/right are computed independently as `peak=max(abs(sample))` and
`RMS=sqrt(mean(sample^2))`. Mid is computed only after constructing
`mid[n]=(left[n]+right[n])/2`. Headroom margin is
`1-max(left peak,right peak)` after final mix/master; it is not true-peak or
raw oscillator headroom. Exact values are in `fw277-288-evidence.json`.

## Limits

Offline render/hash/peak/RMS evidence only. No acoustic listening, realtime
CPU, Studio/Rune visual lane or commercial-host claim. Matrix lanes are project
data, not proof of Studio browser presentation. No named macro support is
claimed.
