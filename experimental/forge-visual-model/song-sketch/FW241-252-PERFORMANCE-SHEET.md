# FW241–252 — six-voice performance ingestion sheet

This packet turns the FW217–228 six-voice ensemble bank into a compact,
host-independent performance-ingestion sheet. It is evidence for interface and
ingestion planning, not a Studio/Rune integration patch and not acoustic
listening approval.

## Scope and provenance

- Exact CLI: isolated `b69ce251d5c3d65bd0e4a32b2345f06934e41803`
  (`rizzdaw-cli 0.9.2`).
- Project shape: 4 bars at 100 BPM, 16/16-step grid, six original FW217–228
  voices: Hush Felt Keys, Lantern Field Pad, Twine Octave Bass, Copper Rain
  Mallet, Glass Meridian Lead, Static Bloom Percussion.
- Musical material is newly written in this lane; no F♯ minor Tidemarks rows
  or third-party material are copied.
- Gesture A occupies bars 1–2 (`ticks 0..7680`); contrasting gesture B occupies
  bars 3–4 (`ticks 7680..15360`).
- Recipes are ordered, exact-project JSON and use only stable CLI actions.

## Six-voice sheet

| Voice | Patch | Gesture A | Gesture B | Stable modified move | Inverse move | Practical range |
|---|---|---|---|---|---|---|
| Hush Felt Keys | Keys | soft even broken chord | accented syncopated broken chord | transpose `+2`, velocity `+8` | transpose `-2`, velocity `-8` | keys 53..81; keep velocity below 96 for felt attack |
| Lantern Field Pad | Pad | close sustained chords | wide broken voicing | transpose `-2`, velocity `+4` | transpose `+2`, velocity `-4` | keys 41..76; low/high extremes crowd neighboring voices |
| Twine Octave Bass | Bass | long restrained roots | active octave/root alternation | transpose `+12`, velocity `-6` | transpose `-12`, velocity `+6` | keys 28..48 ordinary bass register; higher rows are register tests |
| Copper Rain Mallet | Mallet | soft even repeated taps | wide velocity-accented leaps | shift `+120` ticks, velocity `+10` | shift `-120` ticks, velocity `-10` | keys 64..88; velocity contrast is primary |
| Glass Meridian Lead | Lead | legato stepwise line | wide accented interval line | transpose `-2`, velocity `+10` | transpose `+2`, velocity `-10` | keys 67..91; keep legato overlaps short |
| Static Bloom Percussion | Percussion | straight modulation grid | offbeat syncopated grid | shift `+60` ticks, velocity `+6` | shift `-60` ticks, velocity `-6` | keys 35..72 are timbral rows, not harmony |

Machine-readable rows are in `fw241-252-performance-ingestion-sheet.json`.
Measured per-voice deltas and exact row counts are in `fw241-252-evidence.json`.

## Original / modified / inverse evidence

The original matrix has 134 written notes. Applying the modified-gesture
recipe preserves count at 134 and changes only the selected bars-3–4 rows.
The inverse recipe restores the ordered MIDI rows exactly on all six voices;
the inverse render is also bit-identical to the original render.

Interpretation guard: inverse exactness is ordered MIDI-row equality and
audio-render equality, not a claim of byte-for-byte project equality.

## Fallbacks

1. **High vs reduced polyphony phrase.** The original project uses the bank's
   high-performance capacities (Keys10/Pad8/Bass4/Mallet6/Lead5/Percussion8).
   `fw251-reduced-polyphony-fallback-recipe.json` reduces them to
   Keys4/Pad3/Bass2/Mallet3/Lead2/Percussion4. The reduced render hash is
   distinct from the original, while the note rows remain unchanged.
2. **Octave aliasing check by pitch.**
   `fw252-octave-aliasing-check-recipe.json` copies Bass gesture-A rows
   exactly `+12` semitones. The check passes only when every copied row has a
   source row with identical start, duration and velocity and exact `key+12`.
   The octave project contains 138 notes and its render is distinct.

## Render boundaries

Renders used `--rate 48000 --range 5 --block 512` and are 576,000 frames
(12 s, 4,608,068 bytes). Original and repeated
original renders are bit-identical; original and inverse are bit-identical;
modified, reduced-polyphony and octave-check renders are distinct. This is
offline hash/RMS evidence only: no acoustic listening, realtime CPU, hosted
performance or commercial-host claim.

## Host-independent limitations

- Reduced polyphony verifies exact capacity values and audible-bitstream
  difference, but the CLI does not expose steal-order voice diagnostics.
- The octave check is pitch-copy identity, not spectral aliasing analysis.
- There is still no per-track send-level automation target; no send motion is
  part of this packet.
- Register and practical-range language is interface guidance derived from
  written pitch rows and patch intent, not acoustic approval.
