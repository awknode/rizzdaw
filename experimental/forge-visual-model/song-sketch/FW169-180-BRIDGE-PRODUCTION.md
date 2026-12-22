# FW169–180 bridge production: “Northbound Static” bridge study

This is a consumable 16-bar original bridge arrangement in the same live-Forge
recipe lane. It uses the exact Astra CLI implementation at commit
`a253de22f1eec1fdfa648440d84bdce49eac0694` (`rizzdaw-cli 0.9.2`, binary SHA-256
`cb344b63115aac168c061b5950fdff1e444a489a3387e8982cba8a19117f1bf2`). It is not a
DSP/product/CLI/Studio/Rune change, hosted-plugin claim, realtime benchmark or
acoustic listening claim. Projects and WAVs remained local and are not committed.

## Musical map

The bridge is in A minor at constant 124 BPM. Three contrasting four-bar parts
are followed by a four-bar reprise return:

| Section | Bars | Role |
|---|---:|---|
| Bridge A | 1–4 | sparse dry modal breakdown; bass answers around isolated drums |
| Bridge B | 5–8 | rhythmic lift; pluck and legato lead enter |
| Bridge C | 9–12 | tension and dynamic reduction; drum/pluck pickup gaps expose the transition |
| Reprise Return | 13–16 | wetter return with denser but still bounded arrangement |

Progression by bar: `Am Am F F | C C G G | Am F Dm E | F G C Am`.

The final project has 7 tracks including `Verb` and `Echo` returns, 20 editable
clips, 362 notes and 20 zeroed backing-media rows. Backing data is
59,458,080 bytes / 56.704 MiB, under the 64 MiB arrangement budget; it is silent
compatibility data rather than the audible source.

## Voices and reusable patches

- **Bass:** `Low Voltage` + `Basic`, legato, revoiced around drums with fifth/
  octave colors. In bridge A/B/C its attacks generally avoid the primary kick
  attack; in the reprise it becomes a driving eighth-note part.
- **Drums:** `Sand Tray` + `Basic`, sparse in A, lifting in B, thinning in C,
  and returning with a crash/four-on-floor pattern in the reprise.
- **Pad:** `Underpass Choir` + `Slow Braid`, pressure-free expressive patch.
  No pressure/aftertouch source is used. Signed Matrix expression comes from
  transport `lfo1` → cutoff (-0.18 route depth), voice-local `env2` → osc1.pos
  (+0.12), and velocity → osc1.level (+0.14); slot 1 automation sweeps signed
  depth from -0.22 to +0.12.
- **Pluck:** editable percussive pluck using only factory tables `Wire Chime`
  and `Basic`. Both are in the canonical 48-table catalog.
- **Lead:** main arrangement uses the legato patch recipe (`mode legato`,
  legato trigger, normalized glide 0.028 = 0.056 s). A detached alternative
  preserves all 35 lead start/key/velocity values while shortening every note
  and switching to poly/no-glide.

`fw174-reusable-control-map.json` maps normalized reusable patch controls into
physical units. Examples: Bass filter cutoff 0.34 → 209.43 Hz; Pad attack
0.18 → 1.8 s; Pluck cutoff 0.72 → 2890.88 Hz; Lead glide 0.028 → 0.056 s.
The expression recipe also exercises host-backed physical automation units:
Bass cutoff in Hz, Pluck oscillator position as ratio, and Lead glide time in
seconds.

## Arrangement evidence

The complete chain is split into consumable stages, and also concatenated as
`fw179-complete-bridge-recipe.json` (75 actions). The complete recipe applied
from blank in one transaction with exit 0, no warnings, revision
`d17cc53153b46693717b1af6178911799a49143a7c0868ce4ead8457c23f696e`; its render
is bit-exact to the staged final render.

### FW175 dry breakdown → wet reprise return

The pre-wet project is the no-return alternate fallback. The wet stage adds
Verb/Echo returns and sends, then automates both return volume lanes from -60 dB
offset through the bridge to 0 dB offset in the reprise. Measured section
peak/RMS:

| Section | Seconds | Wet peak/RMS | Dry peak/RMS |
|---|---:|---:|---:|
| Bridge A | 0.000–7.742 | 0.028144 / 0.008698 | 0.028144 / 0.008698 |
| Bridge B | 7.742–15.484 | 0.041881 / 0.009219 | 0.041881 / 0.009219 |
| Bridge C | 15.484–23.226 | 0.040196 / 0.005788 | 0.040196 / 0.005788 |
| Wet reprise | 23.226–30.968 | 0.058582 / 0.012617 | 0.058105 / 0.012614 |

The output is nonidentical (max delta 0.0016471687704324722; RMS delta
0.0001242225731929919). The difference is intentionally a transition structure,
not a loudness-matched perceptual claim.

### FW176 dynamics and pickup gaps

- Pad velocities rise from 50–54 in A to 78–82 in the reprise.
- Drums go from 5 notes in A to 48 in B, thin to 20 in C, then return with 57.
- Drums Bridge C has no notes in local ticks 11520–15360 (the full fourth bar).
- Pluck Bridge C has no notes in local ticks 11520–14400 (beats 1–3 of the
  fourth bar), then pickup notes at 14400 and 14880.
- Lead has an intentionally empty first clip and enters only in Bridge B.

### FW177 low-cost arrangement

`fw177-low-cost-arrangement-recipe.json` removes selected offbeat hats/pluck
notes and reduces unison/polyphony. Every retained Drums/Pluck note is an exact
subset of the full arrangement (165 exact retained notes, 52 removed), so timing
is preserved by construction. Low-cost means lower note/voice density only; no
CPU or realtime benchmark is claimed.

### FW178 single-clip revision

`fw178-pluck-bridge-c-revision-recipe.json` changes only `Pluck Bridge C`
(14 → 17 notes). Every other clip in every track is exactly unchanged.

### FW179 replay/reopen/export

- Staged chain: blank plus eight applies, all exit 0.
- Complete recipe: 75 actions, one apply, exit 0, no warnings.
- Reopened inspect: exit 0, no warnings; validate: exit 0.
- Independent staged rebuild: all blank/apply commands exit 0; canonical project
  comparison after random-ID/path normalization is semantically equal.
- Independent rebuild render is bit-exact to final.
- Block-size 127 and 512 renders are byte-identical.
- Final render SHA-256: `694f41c0e75868bff331ad5c61a44ddbfd5024a20c647a6c53aab13e1be111d4`
  (1,486,452 frames, peak 0.058582084253430367, RMS 0.009398722978275868).

## Regeneration commands

```bash
git worktree add /tmp/rizzdaw-astra-a253de22 a253de22f1eec1fdfa648440d84bdce49eac0694
cd /tmp/rizzdaw-astra-a253de22
cargo build --locked --release -p rizzdaw-cli
CLI=/tmp/rizzdaw-astra-a253de22/target/release/rizzdaw-cli

cd experimental/forge-visual-model/song-sketch
rm -rf /tmp/forge-fw169
mkdir -p /tmp/forge-fw169
$CLI blank /tmp/forge-fw169/fw169-blank.rizz.json
$CLI apply /tmp/forge-fw169/fw169-blank.rizz.json fw179-complete-bridge-recipe.json /tmp/forge-fw169/fw169-complete.rizz.json
$CLI inspect /tmp/forge-fw169/fw169-complete.rizz.json
$CLI validate /tmp/forge-fw169/fw169-complete.rizz.json
$CLI render /tmp/forge-fw169/fw169-complete.rizz.json /tmp/forge-fw169/fw169-complete.wav --range 16 --block 512
```

For stage-by-stage editing, apply the component recipes in this order:
`fw169-foundation-bridge-recipe.json`, `fw169-section-clips-recipe.json`,
`fw169-176-bridge-notes-recipe.json`, `fw171-174-expression-depth-recipe.json`,
`fw173-legato-lead-patch-recipe.json`, `fw176-bridge-mix-recipe.json`,
`fw178-pluck-bridge-c-revision-recipe.json`, then
`fw175-wet-reprise-transition-recipe.json`. The pre-wet project is the dry /
no-return alternate.

## FW180 smallest remaining expressive blockers

1. Direct-Forge intro clips cannot be renamed: `clip: use notes or compose to edit a direct Forge MIDI pattern` (exit 64).
2. `midi_clip` placement is integer-bar only: `at_bar: expected {"maximum":260416,"minimum":1,"type":"integer"}` (exit 64).
3. Exact tails cannot cross clip ends: `notes[0] needs positive duration within 0..3840 ticks` (exit 64).
4. This CLI has no `copy_clip`/section duplicate transaction: `unknown op "copy_clip"; see actions` (exit 64).

Machine-readable hashes, exits, render statistics and structured gap output are
in `fw169-180-evidence.json`. The focused executable checker is
`../examples/fw169_180_bridge_production.rs`.
