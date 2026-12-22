# FW181–192 — reversible modal phrase study

This directory now contains a new original short arrangement, **“Lantern
Answer — reversible modal phrase study.”** It was produced with the isolated
exact CLI revision

- commit `52764fc5bd655f1b99eb0f5dd1aae4253aa13a70`
- binary `/tmp/rizzdaw-astra-52764fc5/target/release/rizzdaw-cli`
- binary SHA-256 `357bda07e737762dc6568a7a20e0f7e7a7d8b565b8e1cf540587d9a8d1d6634d`
- actions-schema SHA-256 `343caff203ad5daae755cb51b9a802c69bda0a430f5ca3f84bab9960c4f5655c`

The arrangement is twelve bars at 112 BPM in a D-Dorian modal center. It has
four live-Forge tracks and one shared reverb return. Every editable voice is a
direct live-Forge clip with generated silent backing; no project, WAV or other
media artifact is committed.

## Musical map

| Bars | Section | Musical behavior |
| ---: | --- | --- |
| 1–4 | sparse modal statement | Lead enters with a one-beat pickup before bar 2; pedal-centered harmony, bass and drums remain sparse. |
| 5–8 | named Echo | independent copies of the original clips; harmony upper band moves up a step while key-38 pedal pitch/start/duration remain fixed; chord attacks ramp upward in velocity; drums gain a quantized 120-tick counter-layer. |
| 9–12 | filtered varied Reprise | independent copies again; upper harmony is copied at the fifth, Lead motif is layered a step upward in the first half, and signed Matrix depth automation shapes the filtered return. |

Final machine-measured section landmarks from the offline render:

| Section | Time | Peak | RMS |
| --- | ---: | ---: | ---: |
| motif statement | 0.000–8.571 s | 0.04258286766707897 | 0.010328812624684979 |
| echo development | 8.571–17.143 s | 0.04037286341190338 | 0.010510539804228254 |
| filtered varied reprise | 17.143–25.714 s | 0.046486563980579376 | 0.010665191967713462 |

These are waveform measurements, not acoustic listening claims.

## Exact regeneration commands

Use a temporary output directory, for example:

```sh
OUT=/tmp/forge-fw181
CLI=/tmp/rizzdaw-astra-52764fc5/target/release/rizzdaw-cli
cd experimental/forge-visual-model/song-sketch

$CLI blank "$OUT/fw181-blank.rizz.json"
$CLI apply "$OUT/fw181-blank.rizz.json" fw181-foundation-modal-motif-recipe.json "$OUT/fw181-01-foundation.rizz.json"
$CLI apply "$OUT/fw181-01-foundation.rizz.json" fw181-sparse-modal-motif-recipe.json "$OUT/fw181-02-motif.rizz.json"
$CLI apply "$OUT/fw181-02-motif.rizz.json" fw182-named-section-duplicates-recipe.json "$OUT/fw181-03-duplicates.rizz.json"
$CLI apply "$OUT/fw181-03-duplicates.rizz.json" fw183-186-phrase-development-edits-recipe.json "$OUT/fw181-04-development.rizz.json"
$CLI apply "$OUT/fw181-04-development.rizz.json" fw187-189-filtered-reprise-shared-return-recipe.json "$OUT/fw181-05-return.rizz.json"
$CLI apply "$OUT/fw181-05-return.rizz.json" fw189-varied-motif-recipe.json "$OUT/fw181-final.rizz.json"

$CLI inspect "$OUT/fw181-final.rizz.json"
$CLI validate "$OUT/fw181-final.rizz.json"
$CLI render "$OUT/fw181-final.rizz.json" "$OUT/fw181-final-b512.wav" --range 12 --block 512
$CLI render "$OUT/fw181-final.rizz.json" "$OUT/fw181-final-b127.wav" --range 12 --block 127
```

A fresh rebuild repeats `blank` plus the six applies into a second scratch tree
and renders that result. Exact row-level commands, counts, exits and hashes are
in `fw181-192-evidence.json`.

## Row mapping

- **FW181 sparse modal motif with pickup:** `fw181-sparse-modal-motif-recipe.json` writes the original four-bar material. The first Lead attack is clip tick 2880, one beat before the bar-2 downbeat.
- **FW182 echo via named section duplicate:** `fw182-named-section-duplicates-recipe.json` uses `midi_clip.copy_from` eight times. Each named `Echo` and `Reprise` clip exactly matches its source immediately after duplication.
- **FW183 transform pitch band and preserve pedal tones:** the first `note_edit` transposes only Harmony Echo keys `>=50` upward by two semitones. The four key-38 pedal attacks keep exact pitch/start/duration; their velocities are intentionally included in the later ramp.
- **FW184 velocity ramp across chord attacks:** the second Harmony Echo edit applies absolute endpoints `[52,86]`. The four onset groups measure 52, 63, 75 and 86.
- **FW185 copy harmony at fifth:** Harmony Reprise keys `>=50` are transposed by +7 with `copy:true`, doubling 12 upper chord notes to 24 while four pedal notes remain un-copied.
- **FW186 counter-rhythm via quantize and shift:** Drums Echo and Reprise attacks are snapped to the stored grid, shifted +120 ticks, copied and made quieter. Every expected shifted copy is present.
- **FW187 filtered reprise via signed Matrix:** Harmony uses negative `lfo1 -> filter1.cutoff` depth and automated negative `forge:matrix.1.depth`; Lead/Bass use positive depth lanes.
- **FW188 intentionally contrasting original patch pair:** Lead pairs short bright `Glass Pennant` with restrained `Basic`; Harmony pairs slow `Quiet Nave` with wide `Slow Braid`. All tables are canonical factory table names.
- **FW189 varied motif over shared return:** Lead and Harmony feed the same `Shared Verb`; Lead Reprise receives one additional quieter +2 copied layer in its first two bars.
- **FW190 restore altered section by inverse operations:** transposing Lead Echo keys `>=70` by +2 then -2 exits 0, reports `changed:false`, emits the same project revision as its source and restores every note exactly.
- **FW191 fresh replay, reopen and landmarks:** inspect/validate pass, a fresh rebuild is semantically equal after canonicalizing generated IDs/metadata, and final/rebuild/block127/block512 render bytes are bit-identical.
- **FW192 structured blockers:** four executable probes preserve exact failures for empty selection, collision protection, single-onset velocity ramp and missing inversion/retrograde support.

## What a musician would notice

The phrase is deliberately reversible rather than merely copied: the Echo and
Reprise begin as exact named snapshots, then diverge through edits that can be
explained and, in the transpose probe, inverted exactly. The D pedal gives a
stable modal center while upper harmony changes color. The counter-rhythm adds
motion without rewriting the original drum pattern. The final reprise becomes
denser and more filtered while sharing the same return space.

## Remaining smallest expressive blockers

The executable probes in FW192 show the smallest current editing boundaries:

1. `edit: no matching note attacks` — selections are explicit but require the musician/agent to know where attacks exist.
2. `edit: collision at tick 0 key 64` — collision protection is atomic and exact, but there is no assisted resolution policy.
3. `edit.velocity_ramp: distinct endpoints require two different attack times` — a ramp over one onset group is meaningless and rejected.
4. `edit: unknown field 'invert'` — inversion/retrograde-style phrase reversal is not represented by `note_edit`.

Already-known adjacent blockers remain: integer-bar-only clip placement, no
direct-Forge clip rename operation and no exact cross-boundary note tails.
