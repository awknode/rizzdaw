# FW141–156 original production: “Northbound Static”

This is a consumable recipe chain for one original 32-bar live-Forge production.
It is not a Studio/Rune integration, a CLI change, a renderer change, or a
listening-quality claim. The verified outputs stayed local; no WAVs, project
files, or binaries are committed.

The exact verified implementation was the combined CLI at commit
`85350a055f6bb21b67cb763c560c58f6fd3ee273`, binary version `rizzdaw-cli 0.9.2`,
SHA-256 `7d9492d4bcec07f6f7981ecb407ac2d9c1cc344cc797a61f4a023f82468f4855`.
The current action catalog had 27 actions and SHA-256
`5a3ab0f6afacaed0e9294f7a1ec8229dc8a796c0b13a795d18b8224cd331659a`.

## Musical map

- Bars 1–2: intro motif and pickup into the first downbeat.
- Bars 3–8: verse; sparser bass/drums with an answering lead.
- Bars 9–16: chorus; four-on-floor drums, eighth-note bass, hook and wider pads.
- Bars 17–20: breakdown; half-time drums and sustained pads leave rhythmic space.
- Bars 21–28: varied reprisal; the hook returns with altered high notes/fills.
- Bars 29–32: resolved outro in A minor.

The center is A minor. The verse uses `Am F C G Am G`; the chorus/reprisal uses
`F G Em Am F G C Am`; the breakdown uses `Am F Am G`; the outro resolves through
`Am F C Am`.

The production tempo is constant 124 BPM. This CLI exposes only one constant
project tempo, not tempo automation, so section energy is mapped through note
density, orchestration and supported Forge automation. The separate downtempo
variation is constant 92 BPM.

## Instruments

| Track | Role | Forge design |
|---|---|---|
| Bass | legato low end | Low Voltage carrier, Basic support oscillator, lowpass, legato glide |
| Drums | pitched percussion roles | Sand Tray noise/table source with short percussive envelope; keys 36/38/42/46/49/51 act as kick/snare/hat/open-hat/crash/ride roles |
| Pad | harmonic bed | Underpass Choir plus Slow Braid, wide unison, long attack/release |
| Lead | motif/hook | Gold Keys plus a quieter Wire Chime layer, fast attack and controlled release |

FW149 then makes these patches expressive rather than static:

- Bass: velocity opens `filter1.cutoff` (+0.32 signed depth), `lfo1` adds slow
  cutoff movement (+0.14), and key slightly moves `osc1.pos` (+0.06).
- Drums: velocity increases `osc1.level` (+0.24), and key opens
  `filter1.cutoff` (+0.10) so low and high percussion roles separate.
- Pad: transport `lfo1` breathes cutoff (+0.22), transport `lfo2` morphs
  `osc1.pos` (+0.14), and `env2` adds a smaller opening transient (+0.08).
- Lead: velocity opens cutoff (+0.36) and raises the Wire Chime level (+0.20);
  key adds a smaller cutoff lift (+0.10).

The saved `matrix.N.depth` control is normalized. Its signed musical depth is
`(2*x)-1`; normalized 0.5 means zero modulation. The static fallback recipe sets
all matrix depths to 0.5 while preserving the base patch.

## Build/regeneration setup

Build or locate the exact combined CLI, then set `$CLI` to its path. One
reproduction route is:

```bash
git worktree add /tmp/rizzdaw-combined-85350a05 85350a055f6bb21b67cb763c560c58f6fd3ee273
cd /tmp/rizzdaw-combined-85350a05
cargo build --locked --release -p rizzdaw-cli
CLI=/tmp/rizzdaw-combined-85350a05/target/release/rizzdaw-cli
```

Run recipe commands from this directory:

```bash
cd experimental/forge-visual-model/song-sketch
```

Use one output directory throughout. The CLI intentionally refuses to write a
project in a different directory because live backing media paths are relative.
The output directory can use about 330 MiB because each 32-bar live track has a
silent stereo float backing WAV. Those WAVs are CLI compatibility artifacts;
their data was verified as all zero and they are not the audible source.

## Full production chain

```bash
rm -rf /tmp/forge-fw141
mkdir -p /tmp/forge-fw141

$CLI blank /tmp/forge-fw141/fw141-blank.rizz.json
$CLI apply /tmp/forge-fw141/fw141-blank.rizz.json fw141-foundation-rhythm-recipe.json /tmp/forge-fw141/fw141-01-rhythm.rizz.json
$CLI apply /tmp/forge-fw141/fw141-01-rhythm.rizz.json fw141-foundation-harmony-recipe.json /tmp/forge-fw141/fw141-02-foundation.rizz.json
$CLI apply /tmp/forge-fw141/fw141-02-foundation.rizz.json fw142-147-strict-arrangement-recipe.json /tmp/forge-fw141/fw141-03-strict.rizz.json
$CLI apply /tmp/forge-fw141/fw141-03-strict.rizz.json fw148-performance-pass-recipe.json /tmp/forge-fw141/fw141-04-performance.rizz.json
$CLI apply /tmp/forge-fw141/fw141-04-performance.rizz.json fw149-matrix-patches-recipe.json /tmp/forge-fw141/fw141-05-matrix.rizz.json
$CLI apply /tmp/forge-fw141/fw141-05-matrix.rizz.json fw150-automation-recipe.json /tmp/forge-fw141/fw141-06-automation.rizz.json
$CLI apply /tmp/forge-fw141/fw141-06-automation.rizz.json fw151-mix-fx-recipe.json /tmp/forge-fw141/fw141-final.rizz.json
```

All eight commands exited 0 in verification. The foundation is deliberately
split into rhythm and harmony recipes because each 32-bar `live_forge` action
creates a large silent compatibility WAV; two tracks per recipe remain inside
the 64 MiB recipe audio budget, while four tracks in one recipe would not.

`fw142-147-strict-arrangement-recipe.json` writes the complete sectioned
arrangement in one full-pattern replacement per track. FW148 replaces those
same complete patterns with deterministic velocity, articulation and timing
updates. Counts verified against the strict pass:

| Track | Notes | Starts moved | Velocities changed | Durations changed | Max timing shift |
|---|---:|---:|---:|---:|---:|
| Bass | 184 | 96 | 52 | 6 | 4 ticks |
| Drums | 469 | 269 | 458 | 230 | 10 ticks |
| Pad | 179 | 15 | 64 | 0 | 2 ticks |
| Lead | 113 | 113 | 44 | 9 | 11 ticks |

The final project has 945 editable notes in four clips, six tracks including
two returns, four silent backing media rows, 22 Forge automation points, and
master volume -3 dB.

## Branch recipes and listening candidates

Dry mix, no returns/send effects:

```bash
$CLI apply /tmp/forge-fw141/fw141-06-automation.rizz.json fw155-dry-mix-recipe.json /tmp/forge-fw141/fw155-dry.rizz.json
```

Static matrix fallback:

```bash
$CLI apply /tmp/forge-fw141/fw141-04-performance.rizz.json fw149-static-fallback-recipe.json /tmp/forge-fw141/fw149-static.rizz.json
$CLI apply /tmp/forge-fw141/fw149-static.rizz.json fw150-automation-recipe.json /tmp/forge-fw141/fw149-static-auto.rizz.json
$CLI apply /tmp/forge-fw141/fw149-static-auto.rizz.json fw151-mix-fx-recipe.json /tmp/forge-fw141/fw149-static-final.rizz.json
```

Sparse chorus/lower-density fallback:

```bash
$CLI apply /tmp/forge-fw141/fw141-final.rizz.json fw155-sparse-chorus-fallback-recipe.json /tmp/forge-fw141/fw155-sparse.rizz.json
```

Downtempo second-genre variation:

```bash
$CLI apply /tmp/forge-fw141/fw141-final.rizz.json fw152-downtempo-variation-recipe.json /tmp/forge-fw141/fw152-downtempo.rizz.json
```

Render commands:

```bash
$CLI render /tmp/forge-fw141/fw141-final.rizz.json /tmp/forge-fw141/fw141-final.wav --range 32
$CLI render /tmp/forge-fw141/fw155-dry.rizz.json /tmp/forge-fw141/fw155-dry.wav --range 32
$CLI render /tmp/forge-fw141/fw149-static-final.rizz.json /tmp/forge-fw141/fw149-static.wav --range 32
$CLI render /tmp/forge-fw141/fw155-sparse.rizz.json /tmp/forge-fw141/fw155-sparse.wav --range 32
$CLI render /tmp/forge-fw141/fw152-downtempo.rizz.json /tmp/forge-fw141/fw152-downtempo.wav --range 32
```

All render commands exited 0. WAV SHA-256 and measurements:

| Candidate | SHA-256 | Frames | Peak | RMS |
|---|---|---:|---:|---:|
| Master wet | `7632c27a108be32b0024db840ace9a1b57b29e62f3fd352b4fe2c7a8d8d354e8` | 2,972,903 | 0.10208085179328918 | 0.015552042932319746 |
| Dry mix | `8632b64dad271c0295308f4896bda03f1ab635b63777a3156ca952a7b1f9f68d` | 2,972,903 | 0.10199578106403351 | 0.015544710739622557 |
| Static matrix | `b50f78985a51648af9a78d5cfbd5be5ac5188501f4e0b16a8a91987183de2a4c` | 2,972,903 | 0.08195388317108154 | 0.015503309177983213 |
| Sparse chorus | `d159a6c654544c45606c9cf9fde2e03914e1eef689a3e416668bf6b7cdce9722` | 2,972,903 | 0.09570711106061935 | 0.01546890921935375 |
| Downtempo | `7db8714317741898465fc8b4e08c08794808feaceb14a9a2aa32e693172584e3` | 4,006,957 | 0.04766521230340004 | 0.011921994249204853 |

Playback landmarks for the 124 BPM master:

- 0.000–3.871 s: intro/pickup, peak 0.031362101435661316.
- 3.871–15.484 s: verse, peak 0.06273609399795532.
- 15.484–30.968 s: chorus, peak 0.10373710095882416.
- 30.968–38.710 s: breakdown, peak 0.05951889231801033.
- 38.710–54.194 s: varied reprisal, peak 0.0863916203379631.
- 54.194–61.935 s: resolved outro, peak 0.05093332380056381.

These are measurements, not acoustic listening claims. The wet/dry difference
is intentionally subtle: maximum absolute float delta 0.0023234793916344643,
but 5,851,415 samples differ. The sparse fallback reduces the arrangement from
945 to 809 notes and lowers peak level. It is a lower-density comparison, not a
realtime CPU benchmark.

## Reusable instruments

Each single-instrument recipe was applied independently from the same blank
project and exited 0:

```bash
$CLI apply /tmp/forge-fw141/fw141-blank.rizz.json fw152-bass-instrument-recipe.json /tmp/forge-fw141/fw152-bass-instrument.rizz.json
$CLI apply /tmp/forge-fw141/fw141-blank.rizz.json fw152-drums-instrument-recipe.json /tmp/forge-fw141/fw152-drums-instrument.rizz.json
$CLI apply /tmp/forge-fw141/fw141-blank.rizz.json fw152-pad-instrument-recipe.json /tmp/forge-fw141/fw152-pad-instrument.rizz.json
$CLI apply /tmp/forge-fw141/fw141-blank.rizz.json fw152-lead-instrument-recipe.json /tmp/forge-fw141/fw152-lead-instrument.rizz.json
```

They are starting points, not factory presets. Each creates one 32-bar empty
editable live Forge clip and then writes the patch. Rename the track in the
first action if layering several instances in one project.

## Rebuild verification

The full seven-apply chain was run a second time from the same blank project.
The reopened final projects were canonically compared after excluding random
UUIDs, media paths and project identity. Compared content included notes,
clips, patch JSON/routes, automation lanes/points, track levels/pan, sends,
returns, device types/parameters and master volume. The canonical snapshots
were equal. Independent renders were bit-exact:

`7632c27a108be32b0024db840ace9a1b57b29e62f3fd352b4fe2c7a8d8d354e8`

## Current CLI blockers and working fallback

The executable blocker probes are committed as small recipes. Exact results:

1. A note beginning at tick 3840 in a one-bar pattern exits 64:
   `notes[0] needs positive duration within 0..3840 ticks`.
   Pattern bar count cannot be extended after creation.
2. A copy/section edit against a direct Forge clip exits 64:
   `clip: use notes or compose to edit a direct Forge MIDI pattern`.
   The catalog says `live_forge` creates “one empty pattern at tick 0” and
   `notes` “replace[s] all notes of a live synth clip”; no action creates,
   duplicates or splits another direct Forge MIDI clip.
3. `forge:matrix.1.depth` automation exits 64:
   `target: expected continuous Forge control`. Matrix depth is patch state,
   not one of the seven continuous Forge automation destinations.
4. Generic `tempo` target automation exits 64:
   `target: expected device:<insert>/<key>`. Tempo is constant per project in
   this CLI revision.

The working arrangement fallback is therefore one long 32-bar pattern per
instrument, with section identity encoded in note placement rather than
section-local clips. That is what this production uses.

## Studio vs hosted evidence boundary

Verified here: the saved project keeps `org.rizzdaw.pattern` note data editable,
keeps `org.rizzdaw.live-midi` at 1, embeds Forge patch JSON per track, and uses
silent backing WAVs. The offline render is therefore evidence of direct live
Forge synthesis in the combined CLI/engine path.

Not verified here: Studio/Rune interactive ingestion, hosted VST3 playback,
commercial-host behavior, acoustic playback, realtime CPU use, or editor/UI
behavior. Studio/Rune ingestion remains Astra/integrator owned. The only
evidenced hosted-adapter comparison is interface scope: this project lane can
write full patch JSON and the seven local Forge automation destinations, while
the independently audited VST3 host adapter exposes a smaller host-parameter
surface. No new hosted playback parity claim is made from these recipes.
