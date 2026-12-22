# FW157–168 sectional production: “Northbound Static”

This is the consumable sectional edition of the original FW141 32-bar
live-Forge production. It uses the published Astra CLI source at exact commit
`a253de22f1eec1fdfa648440d84bdce49eac0694`, whose `midi_clip` action creates
independently editable named clips and whose signed `forge:matrix.N.depth`
automation lanes modulate occupied Matrix routes.

This directory contains recipe/evidence material only. It is not a Studio/Rune
integration, a CLI change, a renderer change, a hosted-plugin claim, or a
commercial listening-quality claim. The verified projects/renders stayed in
`/tmp`; no WAVs, projects, binaries, or private audio are committed.

## Exact implementation

- CLI commit: `a253de22f1eec1fdfa648440d84bdce49eac0694`
- Parent: `fa2b3fbc7c9bc1511a686e74ce71dc18f23f508f`
- Tree: `4436039c0dc5768fbf6300d061905dffaba52106`
- Binary version: `rizzdaw-cli 0.9.2`
- Binary SHA-256: `cb344b63115aac168c061b5950fdff1e444a489a3387e8982cba8a19117f1bf2`
- Build command: `cargo build --locked --release -p rizzdaw-cli`, exit 0 in
  41.29 seconds on the verification machine.
- Action catalog: 28 actions, SHA-256
  `ad33255a26cbb55d96a890ba2ee4b6a1bd4e9fdb892d30698b094909c333435e`.

FW157 schema verification found `depth_target` and `requires_route` on all 16
`matrix.N.depth` controls. Example control metadata for slot 1 is
`default: 0.5`, `depth_target: forge:matrix.1.depth`, `plain: [-1.0, 1.0]`,
`requires_route: 1`; slot 16 correspondingly uses
`forge:matrix.16.depth` / `requires_route: 16`. The `automate` target
description says occupied `forge:matrix.1.depth` through
`forge:matrix.16.depth` accept signed `-1..1` values and must be cleared with
`points: []` before replacing a route.

The upstream `examples/agent-sections/run.py` without `--render` exited 0 and
verified six MIDI clips plus three automation lanes. With `--render` on this
Python 3.10 machine the CLI render itself exited 0, but the example then hit
Python `wave` limitation `unknown format: 65534` while parsing the PCM24
extensible WAV. That is an example/runtime compatibility observation, not a
CLI render failure.

## Musical/section map

The production remains in A minor at constant 124 BPM. The original form is
now split at exact bar boundaries:

| Section | Bars | Musical role | Clip names on Bass/Drums/Pad/Lead |
|---|---:|---|---|
| Intro pickup | 1–2 | sparse motif/pickup | first direct-Forge clip uses the track name |
| Verse | 3–8 | contrast bass/drums, answering lead | `Verse` suffix |
| Chorus A | 9–16 | hook, dense drums/bass, wide pads | `Chorus A` suffix |
| Breakdown | 17–20 | rhythmic space, shared LFO transition | `Breakdown` suffix |
| Chorus B reprisal | 21–28 | varied high hook/fills | `Chorus B` suffix |
| Resolved outro | 29–32 | resolves in A minor | `Outro` suffix |

The intro clip cannot currently be renamed away from the track name because
direct Forge clip rename remains blocked. Later clips are explicitly named,
for example `Lead Chorus A` and `Lead Chorus B`.

## Verified production structure

The final project has 6 tracks including the `Verb` and `Echo` returns,
24 clips, 24 silent backing-media rows, and 945 notes:

| Track | Notes | Intro | Verse | Chorus A | Breakdown | Chorus B | Outro |
|---|---:|---:|---:|---:|---:|---:|---:|
| Bass | 184 | 0 | 42 | 64 | 6 | 64 | 8 |
| Drums | 469 | 5 | 76 | 169 | 24 | 185 | 10 |
| Pad | 179 | 3 | 24 | 64 | 8 | 64 | 16 |
| Lead | 113 | 9 | 15 | 32 | 6 | 42 | 9 |

The media rows total 11,891,612 frames / 95,134,528 bytes across the four
instrument tracks, but every backing-data byte is zero. These files are direct
live-MIDI compatibility artifacts, not the audible source.

## FW158–160 conversion and preservation

The original full-timeline FW148 notes were converted into clip-local notes.
Comparing the sectional timeline back to the original performance pass:

- 945/945 notes are present.
- 940/945 round-trip to the exact original note object.
- Bass, Pad and Lead are 100% exact.
- Five Drums key-36 downbeat pickups moved exactly +2 ticks onto section
  boundaries so their full durations fit inside the following clip:
  7678→7680 (+2, duration 180), 30718→30720 (+2, duration 175),
  61438→61440 (+2, duration 190), 76798→76800 (+2, duration 175), and
  107518→107520 (+2, duration 190). Keys, velocities and durations did not
  change.
- Pickup notes inside sections remain exact. No explicit tied note pair existed
  in the FW141 arrangement.

`fw160-exact-tail-crossing-probe.json` is the minimal exact blocker: a note
beginning two ticks before a one-bar clip end and lasting 180 ticks exits 64
with `notes[0] needs positive duration within 0..3840 ticks`, and no output is
written. Exact tails therefore cannot cross hard clip cuts.

## FW161 section-targeted revision

`fw161-second-chorus-only-recipe.json` edits `Lead Chorus B` by clip name.
After applying it:

- `Lead Chorus A` is exactly unchanged (32/32 note objects).
- The only changed clip in the whole project is `Lead Chorus B`.
- `Lead Chorus B` remains 42 notes, with deterministic pitch/velocity
  alterations for the reprisal.

This is independent section revision without touching the first chorus.

## FW162–164 signed Matrix modulation

The final modulation lanes are:

| Track | Slot/source/destination | Signed automated depth points |
|---|---|---|
| Bass | slot 1 velocity → `filter1.cutoff` | 6 points |
| Lead | slot 1 velocity → `filter1.cutoff` | 6 points |
| Lead | slot 3 key → `filter1.cutoff` | 5 points |
| Pad | slot 1 transport `lfo1` → `filter1.cutoff` | 6 points |
| Pad | slot 3 voice-local `env2` → `filter1.cutoff` | 6 points |

Positive velocity depth brightens accents; negative depth makes louder notes
darker. Pad slot 1 is the shared transport-LFO transition while Pad slot 3 is
the voice-local envelope contrast. Both are inspectable as separate signed
automation lanes.

The automated and static-matrix renders differ broadly but coherently. Peak/RMS
by section:

| Section | Seconds | Automated peak/RMS | Static peak/RMS | Peak delta |
|---|---:|---:|---:|---:|
| Intro pickup | 1.935–3.871 | 0.026306 / 0.002867 | 0.026330 / 0.003531 | -0.000023 |
| Verse | 3.871–15.484 | 0.068507 / 0.015719 | 0.067203 / 0.015707 | +0.001303 |
| Chorus A | 15.484–30.968 | 0.096348 / 0.017430 | 0.102081 / 0.017873 | -0.005732 |
| Breakdown | 30.968–38.710 | 0.058800 / 0.011276 | 0.058225 / 0.011279 | +0.000575 |
| Chorus B reprisal | 38.710–54.194 | 0.087228 / 0.018041 | 0.085561 / 0.018002 | +0.001667 |
| Resolved outro | 54.194–61.935 | 0.056382 / 0.012011 | 0.057973 / 0.012015 | -0.001590 |

The automated/static sample comparison differs by maximum absolute delta
0.08318021148443222 and RMS delta 0.005053646350941108 over 5,829,474
nonidentical samples. Static depth is therefore a usable signed fallback, not
silence or bypass.

## FW165 clear → route change → rebind

`fw165-clear-route-change-rebind-recipe.json` performs the supported lifecycle
for Lead slot 3:

1. clears `forge:matrix.3.depth` with `points: []`;
2. uses a `forge` route patch to change slot 3 from key → `filter1.cutoff` to key → `osc1.pos`;
3. rebinds and writes replacement signed depth points.

The success branch exits 0, preserves the new lane, and renders SHA-256
`0a731d891a2c88ac8f308b371ab4bc5b7344b9e5a371c99178ba5c7f3abcbc53`.

`fw165-atomic-route-failure-probe.json` omits the clear step. It exits 64 with
`Matrix 3 route changed · clear forge:matrix.3.depth automation before replacing the route`,
and no output file is written. This is the desired atomic failure behavior.

## FW166 reopen, returns, solo and wet/dry

Reopened `inspect` output matches the apply-state tracks exactly, revision
`7a1987e04e72d52d4dfd8d1d09de9a6b4a6068959a1a0290b22a3575786555df`, with six
tracks, 945 notes and no warnings. `validate` exits 0.

Return routing is intact on reopen:

- `Verb`: `builtin.reverb`, mix 1.0, volume -8 dB.
- `Echo`: `builtin.delay`, mix 1.0, volume -12 dB, pan +0.10.
- Lead sends: Verb -13 dB post, Echo -19 dB post.
- Pad send: Verb -17 dB.
- Drums send: Verb -24 dB.

`fw166-solo-lead-recipe.json` solos Lead. Its render SHA-256 is
`512a1ce5337c02560d5ef44d33f1c018c6e152ab92175b766f82edb1cafa8ffa`, with peak
0.02453907672315836 and RMS 0.002845369626934027.
`fw166-unsolo-lead-recipe.json` restores solo false; the resulting render is
bit-exact to the final automated master.

The wet/dry comparison is audible but controlled: maximum absolute delta
0.0023114647046895698 and RMS delta 0.0002664003698375612. Dry render SHA-256
is `ff515a133bfdbd696915fa6bb715c036af61a178904568e28355427554de07a8`.

## FW167 deterministic rebuild and block comparison

The rebuild repeated blank plus 11 positive apply stages; every stage exited 0.
After canonicalizing random IDs/media paths, the rebuilt reopened project is
semantically identical in notes, all 24 clip names/boundaries, Forge
patches/routes, matrix lanes/bindings, physical automation, track levels/pan,
sends/returns/effects and master volume.

The final render is 2,972,903 frames / 61.935 seconds, peak
0.09634840860962868, RMS 0.015430396463342664. Block-size 127 and 512 renders
are byte-identical with SHA-256
`0235dcffa297151fdb61484796f31debf254bb49f5415fb835a93e7fe9a3c46b`.
The independent rebuild render is also byte-identical to that hash.

## Regeneration commands

Build the exact CLI in an isolated location:

```bash
git worktree add /tmp/rizzdaw-astra-a253de22 a253de22f1eec1fdfa648440d84bdce49eac0694
cd /tmp/rizzdaw-astra-a253de22
cargo build --locked --release -p rizzdaw-cli
CLI=/tmp/rizzdaw-astra-a253de22/target/release/rizzdaw-cli
```

Run from this directory and use one output directory because live backing paths
are relative:

```bash
cd experimental/forge-visual-model/song-sketch
rm -rf /tmp/forge-fw157
mkdir -p /tmp/forge-fw157

$CLI blank /tmp/forge-fw157/fw157-blank.rizz.json
$CLI apply /tmp/forge-fw157/fw157-blank.rizz.json fw157-foundation-sectional-recipe.json /tmp/forge-fw157/fw157-01-foundation.rizz.json
$CLI apply /tmp/forge-fw157/fw157-01-foundation.rizz.json fw158-lead-section-clips-recipe.json /tmp/forge-fw157/fw157-02-leadclips.rizz.json
$CLI apply /tmp/forge-fw157/fw157-02-leadclips.rizz.json fw158-pad-section-clips-recipe.json /tmp/forge-fw157/fw157-03-padclips.rizz.json
$CLI apply /tmp/forge-fw157/fw157-03-padclips.rizz.json fw159-bass-section-clips-recipe.json /tmp/forge-fw157/fw157-04-bassclips.rizz.json
$CLI apply /tmp/forge-fw157/fw157-04-bassclips.rizz.json fw159-drums-section-clips-recipe.json /tmp/forge-fw157/fw157-05-drumsclips.rizz.json
$CLI apply /tmp/forge-fw157/fw157-05-drumsclips.rizz.json fw158-160-sectional-notes-recipe.json /tmp/forge-fw157/fw157-06-notes.rizz.json
$CLI apply /tmp/forge-fw157/fw157-06-notes.rizz.json fw161-second-chorus-only-recipe.json /tmp/forge-fw157/fw157-07-chorusb.rizz.json
$CLI apply /tmp/forge-fw157/fw157-07-chorusb.rizz.json fw162-163-signed-matrix-patches-recipe.json /tmp/forge-fw157/fw157-08-matrix.rizz.json
$CLI apply /tmp/forge-fw157/fw157-08-matrix.rizz.json fw162-163-matrix-depth-automation-recipe.json /tmp/forge-fw157/fw157-09-depthauto.rizz.json
$CLI apply /tmp/forge-fw157/fw157-09-depthauto.rizz.json fw150-automation-recipe.json /tmp/forge-fw157/fw157-10-physical.rizz.json
$CLI apply /tmp/forge-fw157/fw157-10-physical.rizz.json fw151-mix-fx-recipe.json /tmp/forge-fw157/fw157-final.rizz.json
```

All 12 positive production-chain commands exited 0 in verification. Useful
render probes:

```bash
$CLI render /tmp/forge-fw157/fw157-final.rizz.json /tmp/forge-fw157/fw157-final-b127.wav --block-size 127
$CLI render /tmp/forge-fw157/fw157-final.rizz.json /tmp/forge-fw157/fw157-final-b512.wav --block-size 512
$CLI inspect /tmp/forge-fw157/fw157-final.rizz.json
$CLI validate /tmp/forge-fw157/fw157-final.rizz.json
```

## Remaining executable CLI gaps for Astra

These recipes are intentionally minimal and are not UX feature requests; they
are executable contract gaps/blockers found while making a real sectional
production.

1. **Initial direct-Forge clip cannot be renamed to a section label.**  
   `fw168-rename-intro-clip-probe.json` exits 64:
   `clip: use notes or compose to edit a direct Forge MIDI pattern`.
2. **`midi_clip` placement is integer-bar only.**  
   `fw168-tick-cut-probe.json` exits 64:
   `at_bar: expected {"maximum":260416,"minimum":1,"type":"integer"}`.
   Tick-precision cuts are unavailable even when a musical pickup or fill does
   not align to a bar boundary.
3. **Exact tails cannot cross clip ends.**  
   `fw160-exact-tail-crossing-probe.json` exits 64:
   `notes[0] needs positive duration within 0..3840 ticks`.

## Current limitations

- The intro clip keeps the track name because direct Forge clip rename is still
  blocked.
- Five kick onsets moved +2 ticks as documented conversion adaptations; all
  other 940 notes are exact.
- No Studio/Rune ingestion, hosted VST3 playback, realtime CPU benchmark,
  acoustic listening, or commercial-host behavior is claimed.
- The upstream section example renders successfully but Python 3.10 stdlib
  `wave` cannot parse the extensible PCM24 WAV afterward.

## Files in this chain

Machine-readable hashes, stage revisions, full render statistics, executable
gap output and verification receipts are consolidated in
`fw157-168-evidence.json`. The focused executable checker is
`../examples/fw157_168_sectional_production.rs`.
