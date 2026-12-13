# Gravity

**144 BPM · F♯ minor · 4/4 · 68 bars · 1:53.333**

Open `Gravity.rizz.json` in RizzDAW Inspire with the WAVs beside it. For a
first edit, switch on the saved loop (bars 9–16) and open **Orbit** in the
piano roll. Try moving the little G natural down a semitone: that rub against
F♯, followed by the E♯ leading back up to the tonic, gives the call its bite.

## Listening map

| Bar | Time | Cue |
| --- | --- | --- |
| 1 | 0:00.000 | Filtered bell call and a slowly opening chord. |
| 7 | 0:10.000 | First low note under the pressure sweep. |
| 9 | 0:13.333 | First drop. The 808 slides up an octave at **0:14.583**. |
| 14, beat 3 & | 0:22.708 | The sub swings up to A and back. |
| 21 | 0:33.333 | The reed takes the lead. The bell comes back an octave lower at bar 25. |
| 28, beat 3 | 0:45.833 | Missing backbeat: a reversed C♯ fills the hole. |
| 37 | 1:00.000 | Drums and sub drop out. The chords turn towards D and B minor. |
| 45 | 1:13.333 | Second drop. Listen for nine hat strokes across six sixteenths at **1:19.375**. |
| 53 | 1:26.667 | Octave answer under the bell; the kick leaves extra room. |
| 61 | 1:40.000 | Rhythm falls away in stages. |
| 65 | 1:46.667 | Last F♯, a quiet high answer and a long release. |

## Tracks

| Track | What to edit |
| --- | --- |
| Cold Glass | Glass Drop with a short phase scoop and a fading metallic edge. Dotted-eighth ping-pong delay, plate and an automated low-pass. |
| Redshift | Bloom Ash chord voicings. The voices enter a few milliseconds apart. Chorus and a wide hall behind the attack. |
| Distress Call | Ember Smoke answer with phase vibrato, a phaser and quarter-triplet echoes. |
| Subspace 808 | Subspace Floor with a phase envelope on the attack and tube saturation. Change notes and gates here. |
| Impact Pins | Impact Wood pitched rim part with triplet echoes. |
| 808 Bends | Five continuous pitch curves printed as short audio clips. They fit the gaps in Subspace 808. Both bass tracks duck from Hull Kick. |
| Hull Kick | Short swept drum head with an initial noise click. |
| Wire Snap / Flicks | Half-time snare with three noise bursts; separate ghost claps push against it. |
| Mica Hats / Open Air | Individual hits with different tunings and lengths. Move a hit, change its gain, or draw a new pan move through a roll. |
| Airlock | Rising filtered noise and siren, reverse chime and falling hiss. |

The five native voices store their edited patches in each MIDI clip. The dry
mono 24 kHz WAVs are backing media; Inspire plays those patterns live at the
engine rate. Drum, slide and transition clips use their own 48 kHz audio.
The master uses gentle compression, stereo imaging with mono bass below
120 Hz, and a true-peak limiter.

## Rebuild

Only regeneration needs Python (tested with 3.13, NumPy 2.4.2, SciPy 1.15.3,
blake3 1.0.12) and the Inspire CLI. From this directory, in a fresh copy:

```sh
python3 compose.py /path/to/rizzdaw-cli
```

This overwrites the project and named WAVs. `compose.py` contains the score,
patches, fixed noise seeds and all sound generation. It uses the CLI to print
the dry MIDI backing files on a temporary timeline. To change a continuous
bass bend, edit the `(sixteenth, MIDI pitch)` points in `slides()`.

Original composition, patches, arrangement and audio: [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).
Generator: [MIT](../../../LICENSE-MIT) OR [Apache-2.0](../../../LICENSE-APACHE).
