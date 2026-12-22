# FW217–228 original expressive ensemble bank

This is an isolated visual-model evidence package: original Forge patch JSON,
CLI recipes and measured offline replay facts. It is not a factory-preset
mutation, Studio/Rune integration, DSP change or acoustic listening claim.
No project, audio, media or binary artifact is committed.

## Bank

`expressive-patches/fw217-228-ensemble-bank.catalog.json` links six original
self-contained Forge v1 patches and documents their editable routes, useful
pitch ranges, response-curve assumptions and fallbacks.

| Row | Patch | Playable intent | Useful keys |
| --- | --- | --- | --- |
| FW217 | Hush Felt Keys | 18 ms soft-attack keys; velocity opens cutoff and chime level | 53–79 |
| FW218 | Lantern Field Pad | 1.15 s slow midrange pad; transport LFOs and env2 evolve cutoff/table position | 48–76 |
| FW219 | Twine Octave Bass | restrained legato root/octave bass with 26 ms legato glide | 28–45 |
| FW220 | Copper Rain Mallet | short metallic mallet with strong velocity accent | 64–88 |
| FW221 | Glass Meridian Lead | expressive legato lead with 42 ms controlled glide | 67–91 |
| FW222 | Static Bloom Percussion | modulation-shaped noise/percussion texture | 35–72 |

Canonical depth storage note: patch `route[]` rows carry route identity with
`depth: 0.0`; the actual signed depth is in `matrix.N.depth` as
`(signed + 1) / 2`. Matrix automation uses the signed musical value.

## Short playable studies

The catalog contains six compact one/two-bar practice studies: broken keys,
overlapping pad, octave bass, accented mallet, legato lead and modulation-grid
percussion. They are deliberately small enough to transpose ±12 without
rewriting the patch. If touch is too sensitive, reduce matrix depth magnitude
before changing oscillator tables.

## Executable ensemble study

Run the exact CLI used for this evidence (`ef4dba9e3577dda915bb415b8817feb27c5fe017`,
binary SHA-256 `a20e5d03aabecb9f9df6f3bd3fcac380ec2437f73f988fc046398f1cce7b2af4`):

```sh
rizzdaw-cli blank a0.rizz
rizzdaw-cli apply a0.rizz fw217-222-foundation-bank-recipe.json a1.rizz
rizzdaw-cli apply a1.rizz fw224-complementary-voicing-study-recipe.json a2.rizz
rizzdaw-cli validate a2.rizz
rizzdaw-cli inspect a2.rizz
rizzdaw-cli render a2.rizz dry.wav --rate 48000 --range 9 --block 512
rizzdaw-cli apply a2.rizz fw225-dry-return-balance-recipe.json a3.rizz
rizzdaw-cli apply a3.rizz fw226-automated-depth-phrasing-recipe.json a4.rizz
rizzdaw-cli validate a4.rizz
rizzdaw-cli inspect a4.rizz
rizzdaw-cli render a4.rizz wet.wav --rate 48000 --range 9 --block 512
rizzdaw-cli apply a4.rizz fw227-low-polyphony-variant-recipe.json a5.rizz
rizzdaw-cli validate a5.rizz
rizzdaw-cli inspect a5.rizz
rizzdaw-cli render a5.rizz low.wav --rate 48000 --range 9 --block 512
```

The complementary eight-bar study uses 260 notes at 100 BPM. Pad sustains
keys41–69, Keys play broken keys53–76, Bass stays in keys29–48, Mallet accents
keys72–85, Lead phrases keys69–79, and Percussion uses keys36–53 as timbral
rows. Maximum simultaneous held notes in the written MIDI are 5 for Pad and 1
for every other row; pad overlap is the intentional voicing test.

## Listening/inspection map

- Bars 1–2: soft keys and pad establish attack/voicing separation; bass uses restrained octave answers.
- Bars 2–4: mallet enters with explicit velocity accents; lead begins in bar 3.
- Bars 5–6: pad automation lowers then reopens signed matrix depth; lead depth rises into the phrase peak.
- Bars 7–8: mallet and lead depth automation diverge; percussion remains sparse rather than becoming a drum replacement.
- Compare `dry.wav` with `wet.wav` for return balance, then `wet.wav` with `low.wav` for the low-polyphony variant. WAVs are local evidence only and must not be uploaded.

Exact render hashes, peaks/RMS, revisions, command counts and limitations are in
`fw217-228-evidence.json`.
