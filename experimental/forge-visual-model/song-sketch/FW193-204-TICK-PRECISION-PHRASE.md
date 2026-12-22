# FW193–204 — tick-precision reversible sections

This directory contains a new original arrangement, **“Half-Light Answer —
tick-shifted modal call and response.”** It was produced with the isolated exact
CLI revision:

- commit `44d70c0514092133c04913683cf70446d73d1bab`
- binary `/tmp/rizzdaw-astra-44d70c05/target/release/rizzdaw-cli`
- binary SHA-256 `ccacb537ac14fee950b1460e4a51160356262dc51380f095c8d4a8a93cb5062c`
- actions-schema SHA-256 `042bcc23738d1a7ba31880e9626b4af16bbb27ee45c60d7e8a4cf919890f9cf7`

The arrangement uses four live-Forge voices (Lead, Harmony, Bass, Drums), one
shared reverb return, 16 independently editable two-bar clips and 117 final
notes at 112 BPM. The clip grid is intentionally non-contiguous so section
movement can be measured without accidental overlap or note-tail clipping.
No project, WAV or media artifact is committed.

## Musical map

| Section | Project ticks | Seconds | Musical behavior |
| --- | ---: | ---: | --- |
| Intro | 0–7680 | 0.000–4.286 | original two-bar E-minor call; all four voices use the newly renamed clip name `Intro` |
| Echo | 9622–17302 | 5.369–9.655 | whole sections moved +22 ticks; kick pickup moves from project tick 12960 to 12982 |
| off-grid Answer | 20160–27840 | 11.250–15.536 | copied at 5.25 bars, not an integer-bar boundary; only late attacks are transformed |
| Reprise | 32640–40320 | 18.214–22.500 | copies the developed Echo pattern into a shared-return reprise |

Measured final-render landmarks:

| Section | Peak | RMS |
| --- | ---: | ---: |
| Intro | 0.03805786743760109 | 0.010398940578094875 |
| Echo +22 ticks | 0.044500481337308884 | 0.010946354074309567 |
| off-grid Answer | 0.044240206480026245 | 0.010571167624811842 |
| Reprise | 0.04255494475364685 | 0.01085503653546349 |

These are waveform measurements, not acoustic listening claims.

## Editable regeneration recipe

Use a fresh scratch directory and the exact isolated CLI:

```sh
OUT=/tmp/forge-fw193
CLI=/tmp/rizzdaw-astra-44d70c05/target/release/rizzdaw-cli
cd experimental/forge-visual-model/song-sketch

$CLI blank "$OUT/fw193-blank.rizz.json"
$CLI apply "$OUT/fw193-blank.rizz.json" fw193-foundation-named-intro-recipe.json "$OUT/fw193-01-foundation.rizz.json"
$CLI apply "$OUT/fw193-01-foundation.rizz.json" fw193-intro-notes-recipe.json "$OUT/fw193-02-notes.rizz.json"
$CLI apply "$OUT/fw193-02-notes.rizz.json" fw193-echo-tick-copies-recipe.json "$OUT/fw193-03-echo.rizz.json"
$CLI apply "$OUT/fw193-03-echo.rizz.json" fw194-echo-development-preautomation-recipe.json "$OUT/fw193-04-development.rizz.json"
$CLI apply "$OUT/fw193-04-development.rizz.json" fw194-198-move-and-align-automation-recipe.json "$OUT/fw193-05-move-align.rizz.json"
$CLI apply "$OUT/fw193-05-move-align.rizz.json" fw196-offgrid-answer-copies-recipe.json "$OUT/fw193-06-answer.rizz.json"
$CLI apply "$OUT/fw193-06-answer.rizz.json" fw197-late-answer-transforms-recipe.json "$OUT/fw193-07-late.rizz.json"
$CLI apply "$OUT/fw193-07-late.rizz.json" fw198-reprise-shared-return-recipe.json "$OUT/fw193-final.rizz.json"

$CLI inspect "$OUT/fw193-final.rizz.json"
$CLI validate "$OUT/fw193-final.rizz.json"
$CLI render "$OUT/fw193-final.rizz.json" "$OUT/fw193-final-b512.wav" --rate 48000 --range 11 --block 512
$CLI render "$OUT/fw193-final.rizz.json" "$OUT/fw193-final-b127.wav" --rate 48000 --range 11 --block 127
```

The positive recipe chain is intentionally editable: section positions are
plain `at_tick`/`start_ticks` numbers, late-attack windows are clip-local
`[3840,7680)`, and the automation endpoints visibly move from `9600/17280` to
`9622/17302`.

## Row mapping

- **FW193 named Intro:** `clip` rename succeeds on all four direct-Forge voices; each track now has an editable clip named `Intro`.
- **FW194 kick pickup placement:** all four Echo sections move as whole clips from tick 9600 to 9622. The first Echo kick pickup therefore moves from project tick 12960 to 12982 while every note pattern remains byte-for-byte unchanged inside its clip.
- **FW195 note tails with gaps:** the longest Harmony tail still ends exactly at local tick 7680. After the move, Echo ends at 17302 and the Answer begins at 20160, leaving a 2858-tick gap. No note end exceeds its pattern.
- **FW196 off-grid call/answer:** all four Answer clips are independent `copy_from` copies of `Intro` at tick 20160 (5.25 bars).
- **FW197 late attacks only:** the Lead Answer's first half is exactly unchanged; late Lead attacks transpose +2, Harmony late attacks gain +6 velocity, and Drums late attacks gain a quantized +24-tick copied counter-layer.
- **FW198 explicit automation alignment:** clip moves do not move project-tick automation. The lanes are therefore rewritten after movement from 9600/17280 to 9622/17302, preserving positive Lead depth and negative Harmony depth.
- **FW199 UUID restore:** after reordering all Answer sections +120 ticks, four `clip` actions address the Answer clips by UUID and restore tick 20160. The output revision equals the pre-reorder final revision.
- **FW200 compact inverse batch:** four musician-readable actions apply transpose +2/-2 and velocity +6/-6 to the same Lead Answer selection. The batch exits 0 with `changed:false` and identical source/output revisions.
- **FW201 clipping/overlap refusals:** actual-arrangement probes preserve exact overlap failures for copying over `Intro` and moving `Answer` onto `Intro`, plus a tail clipping failure: `edit: notes[4] would exceed pattern, pitch or velocity bounds`.
- **FW202 multi-stage vs single-file chain:** the grouped `examples/agent-northbound` multi-stage run and the original blank+11 single-file-per-stage chain are semantically equal after canonicalizing generated IDs/paths/metadata and render bit-identically.
- **FW203 complete master reference:** exact release CLI `44d70c05` renders the complete Northbound master at SHA-256 `0235dcffa297151fdb61484796f31debf254bb49f5415fb835a93e7fe9a3c46b`, exactly matching the FW167 release reference. There is therefore no first divergent section in the exact release-CLI comparison. The owner-reported debug hash `e5785021b8e644797f2f459865d68f09b6f06398185bd87cce2496f7ffe462f3` remains a separate debug-build divergence, not release evidence.
- **FW204 walkthrough/blockers:** this file is the editable walkthrough; exact remaining blockers are below and in `fw193-204-evidence.json`.

## Exact remaining blockers

1. `note_edit` still has no inversion, retrograde or delete-style performance operation.
2. Collision protection is atomic but has no assisted resolution policy.
3. Clip movement does not automatically move project-tick automation; explicit realignment is required.
4. UUID-addressed recipes are instance-specific because fresh rebuilds generate fresh UUIDs.
5. Direct Forge clip moves cannot overlap, so dense rearrangements need temporary positions or deliberate gaps.
6. Exact note tails still cannot cross clip ends.

## Northbound comparison commands

The exact combined CLI ran `examples/agent-northbound` successfully with 945
original sectional notes and a 32-note independent Answer. Explicit comparison
renders used:

```sh
$CLI render "/tmp/fw193-northbound/Northbound Static.rizz" /tmp/fw193-northbound/master-b127.wav --rate 48000 --range 32 --block 127
$CLI render "/tmp/fw193-northbound/Northbound Static.rizz" /tmp/fw193-northbound/master-b512.wav --rate 48000 --range 32 --block 512
```

Both explicit renders and the runner render are byte-identical at SHA-256
`0235dcffa297151fdb61484796f31debf254bb49f5415fb835a93e7fe9a3c46b`.
