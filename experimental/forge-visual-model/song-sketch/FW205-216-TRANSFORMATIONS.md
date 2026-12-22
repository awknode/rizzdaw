# FW205–216 — inversion and retrograde transformation study

This directory contains a new original arrangement, **“Mirror Lantern —
inversion and retrograde theme study.”** It was produced with the isolated exact
CLI revision:

- commit `ef4dba9e3577dda915bb415b8817feb27c5fe017`
- binary `/tmp/rizzdaw-astra-ef4dba9e/target/release/rizzdaw-cli`
- binary SHA-256 `a20e5d03aabecb9f9df6f3bd3fcac380ec2437f73f988fc046398f1cce7b2af4`
- actions-schema SHA-256 `8335e09ea0cc841992b76d56412d4069ac6362225ca681388d98f482875a363b`

The arrangement is 16 bars at 112 BPM. It uses four live-Forge voices (Lead,
Harmony, Bass, Drums), one new reverb return, 16 independently editable
four-bar clips and 207 final notes. No project, WAV or media artifact is
committed.

## Musical and transformation map

| Bars | Section | Transformation | Measured peak/RMS |
| ---: | --- | --- | ---: |
| 1–4 | Theme | original four-bar theme; Lead enters with delayed pickup at tick 480 | 0.03862924873828888 / 0.008462021461893465 |
| 5–8 | Inverted Answer | chromatic inversion around explicit pivot key 64 | 0.04514160938560963 / 0.007786577851900998 |
| 9–12 | Retro thinned | full-span retrograde with complete durations preserved; Harmony/Drums/Bass texture deliberately thinned | 0.03690165840089321 / 0.007633878296614019 |
| 13–16 | Crescendo Reprise | independent copy receives both inversion and retrograde as copied notes, then a 48→96 velocity ramp and new return balance | 0.038618503138422966 / 0.008656157643126465 |

These are waveform measurements, not acoustic listening claims.

## Exact regeneration commands

Use a fresh scratch directory and the exact isolated CLI:

```sh
OUT=/tmp/forge-fw205
CLI=/tmp/rizzdaw-astra-ef4dba9e/target/release/rizzdaw-cli
cd experimental/forge-visual-model/song-sketch

$CLI blank "$OUT/fw205-blank.rizz.json"
$CLI apply "$OUT/fw205-blank.rizz.json" fw205-foundation-theme-recipe.json "$OUT/fw205-01-foundation.rizz.json"
$CLI apply "$OUT/fw205-01-foundation.rizz.json" fw205-original-theme-notes-recipe.json "$OUT/fw205-02-notes.rizz.json"
$CLI apply "$OUT/fw205-02-notes.rizz.json" fw205-section-copies-recipe.json "$OUT/fw205-03-copies.rizz.json"
$CLI apply "$OUT/fw205-03-copies.rizz.json" fw216-min-inversion-pivot64-recipe.json "$OUT/fw205-04-inversion.rizz.json"
$CLI apply "$OUT/fw205-04-inversion.rizz.json" fw216-min-retrograde-full-span-recipe.json "$OUT/fw205-05-retrograde.rizz.json"
$CLI apply "$OUT/fw205-05-retrograde.rizz.json" fw216-min-invert-retrograde-copy-recipe.json "$OUT/fw205-06-both.rizz.json"
$CLI apply "$OUT/fw205-06-both.rizz.json" fw209-210-bass-countermelody-thin-texture-recipe.json "$OUT/fw205-07-thin.rizz.json"
$CLI apply "$OUT/fw205-07-thin.rizz.json" fw211-212-crescendo-matrix-return-recipe.json "$OUT/fw205-final.rizz.json"

$CLI inspect "$OUT/fw205-final.rizz.json"
$CLI validate "$OUT/fw205-final.rizz.json"
$CLI render "$OUT/fw205-final.rizz.json" "$OUT/fw205-final-b512.wav" --rate 48000 --range 16 --block 512
$CLI render "$OUT/fw205-final.rizz.json" "$OUT/fw205-final-b127.wav" --rate 48000 --range 16 --block 127
```

## Row mapping

- **FW205 original theme:** the four-bar Lead theme starts with a delayed pickup at tick 480, not on the clip downbeat. Its final note ends exactly at tick 15360.
- **FW206 tonal answer inversion:** `invert_key:64` maps each key exactly as `key -> 128-key`; velocities, starts and durations remain unchanged.
- **FW207 retrograde:** `retrograde:true` over `[0,15360)` mirrors complete note durations. The original duration multiset `[480,480,720,720,720,720,960,960,960,960]` is preserved exactly.
- **FW208 both transformations:** the independent `Reprise` copy receives inversion+retrograde with `copy:true`, producing 10 source plus 10 transformed notes without altering the original Theme.
- **FW209 bass countermelody:** Bass Answer is confined to MIDI keys 40–47 (E2–G2).
- **FW210 deliberate silent spans:** Bass Answer leaves bar 2 silent; Harmony Retro has no attacks from tick 11200 onward; Drums Retro has no attacks from tick 9600 onward.
- **FW211 crescendo reprise:** Lead Reprise velocities ramp from 48 to 96; the new `Crescendo Verb` balance is Lead -10 dB, Harmony -12 dB, Drums -18 dB and return -7 dB.
- **FW212 Matrix expression:** automated depth lanes target occupied routes only. Lead uses slots 1–2, Harmony uses negative slot-1 depth and Bass uses positive slot-1 depth.
- **FW213 inverse restoration:** applying pivot inversion twice exits 0 with `changed:false`, identical source/output revision and exact velocity preservation.
- **FW214 cut-crossing rejection/source safety:** retrograding `[0,15000)` rejects `edit.retrograde: notes[9] ends after to_tick`; the input project SHA-256 is unchanged after the failure.
- **FW215 render contrast:** block127, block512 and independent rebuild renders are byte-identical. Retro RMS is below Theme RMS; Crescendo Reprise has the highest section RMS; Inverted Answer has the highest section peak.
- **FW216 smallest recipes:** the one-action inversion, retrograde and combined-copy transformation recipes are the same recipes used in the main chain and are listed below.

## Smallest usable transformation recipes

- `fw216-min-inversion-pivot64-recipe.json` — one action, inversion around pivot 64.
- `fw216-min-retrograde-full-span-recipe.json` — one action, full-span duration-preserving retrograde.
- `fw216-min-invert-retrograde-copy-recipe.json` — one action, independent copied inversion+retrograde layer.

## Exact remaining blockers

1. Retrograde requires every selected note to end at or before `to_tick`; there is no automatic cut-tail mode.
2. Collision protection is atomic but has no assisted resolution policy.
3. Copy transformations increase note count; they cannot thin/delete source notes in the same operation.
4. Inversion is chromatic around the pivot key; there is no scale-correct tonal inversion mode.
5. Automation remains project-ticked and must be manually aligned if clips move.
