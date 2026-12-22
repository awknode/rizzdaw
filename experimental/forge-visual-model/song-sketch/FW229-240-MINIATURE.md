# FW229–240 cohesive ensemble miniature

Isolated visual-model evidence only: no DSP/product/CLI/Studio/Rune mutation,
no factory-preset mutation, and no project/audio/media/binary upload. The piece
is an original 12-bar D natural-minor miniature at 100 BPM written directly for
the six FW217–228 bank voices. It does not copy the F♯ minor Tidemarks
arrangement.

Exact CLI: `b69ce251d5c3d65bd0e4a32b2345f06934e41803`, binary SHA-256
`26e53d1a4bd8b577221239e53956f7087240c2c010235fec71dd3867749b7cc8`.

## Form and listening/inspection map

| Section | Bars | Intended contrast |
| --- | --- | --- |
| Intro | 1 | Pad/Keys establish the D-minor color; Bass enters only after the first-half rest; Lead/Mallet/Percussion are silent. |
| A | 2–5 | Full moderate ensemble; broken keys and octave bass support the first lead phrase. |
| Turnaround | 6 | Pad/Keys/Bass/Lead deliberately leave the second half open while Mallet/Percussion answer; automation transitions into B. |
| B | 7–9 | Highest density, velocity and measured RMS; lead reaches the upper register. |
| Reprise | 10–11 | Lead contour returns at lower density, then receives the new scale/rhythm/length/humanize transforms. |
| Coda | 12 | Pad/Keys/Bass/Lead close quietly; Mallet/Percussion are silent. |
| Tail | render bar13 | Release/return tail only. |

## Executable chain

```sh
rizzdaw-cli blank a0.rizz
rizzdaw-cli apply a0.rizz fw229-foundation-miniature-recipe.json a1.rizz
rizzdaw-cli apply a1.rizz fw230-235-control-miniature-notes-recipe.json a2.rizz
rizzdaw-cli apply a2.rizz fw237-238-send-transition-automation-recipe.json a3.rizz
rizzdaw-cli validate a3.rizz
rizzdaw-cli inspect a3.rizz
rizzdaw-cli render a3.rizz control.wav --rate 48000 --range 13 --block 512
rizzdaw-cli apply a3.rizz fw236-lead-transform-inverse-recipe.json a4.rizz
rizzdaw-cli validate a4.rizz
rizzdaw-cli inspect a4.rizz
rizzdaw-cli render a4.rizz final.wav --rate 48000 --range 13 --block 512
rizzdaw-cli render a4.rizz final-repeat.wav --rate 48000 --range 13 --block 512
```

Fallbacks branch from `a4.rizz`:

```sh
rizzdaw-cli apply a4.rizz fw239-alternate-reharmonization-fallback-recipe.json a5.rizz
rizzdaw-cli render a5.rizz alternate.wav --rate 48000 --range 13 --block 512
rizzdaw-cli apply a4.rizz fw240-sparse-duet-fallback-recipe.json a6.rizz
rizzdaw-cli render a6.rizz sparse.wav --rate 48000 --range 13 --block 512
```

## New transform/inverse evidence

The control render is preserved before transformation. In the Lead reprise only,
the first edit applies D natural-minor diatonic `steps:+2`, `rhythm_ratio:[1,2]`,
`length_ratio:[3,4]` and seeded humanize `seed:229,timing±8,velocity±5`. The
inverse edit applies diatonic `steps:-2` in the narrowed reprise span. Ordered
reprise keys are exactly restored as `[74,72,70,69,67,65,67,69]`; timing,
length and humanized velocity remain intentionally transformed. The coda is
outside the inverse selection and remains untouched.

## Sends and transition automation

Static sends feed `Miniature Air` at Pad -14, Keys -15.5, Mallet -15, Lead -11.5
and Percussion -20 dB. Return-bus volume is automated across section
transitions because the current CLI exposes no per-track send-level automation
target. Occupied Matrix slot1 depth lanes are automated on Pad, Lead and Mallet.

## Evidence

Exact command counts, exits, revisions, file hashes, render hashes, section RMS,
fallback comparisons, rest counts and limitations are in
`fw229-240-evidence.json`.
