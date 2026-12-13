# Neon Cathedral

Original cinematic synthwave for RizzDAW Inspire. **100 BPM · F♯ minor · 4/4 · 56 bars · 2:14.4**

Open **Neon Cathedral.rizz.json** in Inspire. Keep the WAVs beside the project.
Use **Collect and Save** to make an editable copy. Playback needs no plug-ins,
Python installation or separate sample pack.

Listen for the three-note climb **F♯–C♯–D**: up a fifth, then up just a
semitone. The little bell that opens the piece is playing the first line of
the chorus. The bass changes underneath it when the lead takes over.

| Bar | Time | Cue |
| ---: | ---: | --- |
| 1 | 0:00.0 | Glass bells over the opening F♯ minor ninth. |
| 5 | 0:09.6 | The octave bass and broken kick pattern come in together. |
| 13 | 0:28.8 | The kick moves to four on the floor. Listen for the filter opening on the lead. |
| 21 | 0:48.0 | First full theme: Nova over D major ninth, E, F♯ minor ninth and A/C♯. |
| 29 | 1:07.2 | Breakdown. The snare drops out and the bells answer the high lead. |
| 37 | 1:26.4 | Half-time rebuild into the tom run and a one-beat gap. |
| 41 | 1:36.0 | Reprise with Ember moving underneath the melody. Loop range is set to bars 41–48, initially off. |
| 48 | 1:52.8 | High A, then the lead walks back down to the final cadence. |
| 53 | 2:04.8 | C♯7 resolves to F♯ minor add9. Bells, echoes and hall tail. |

## Inside the session

- **Spire** carries the Nova melody. Open *Crown of light* at bar 21 in
  Studio → MIDI and try moving the D down a semitone. **Belfry** (Glass)
  and **Procession** (Ember) play independent responses and harmony.
- **Vault** uses a slow Bloom attack with stereo chorus and hall. **Vector**
  plays the moving Subspace bass. Solo them together to follow the inversions.
  Both duck from **Piston**, the kick track.
- **Lattice** is a Mosaic octave arpeggiator. The piano roll shows the pivot
  notes; the patch plays four steps per beat. Try changing the arp to Fifths
  in **Track tone…**. The pan lane moves it between the sides of the mix.
- **Thunder** runs a synthesized snare through a plate and then a gate. Bypass
  the gate to hear the plate ring out. Kick, snare, hats (**Filament**), toms
  (**Arc**) and transitions (**Air**) are separate audio clips. Slide the
  hits or replace a hat strip without having to reprint the drums.
- The master uses tape saturation, an imager with centered bass, then a limiter.

## Regenerate

The score, instrument patches, automation and procedural drum synthesis are in
`generate.py`. To regenerate the project and WAVs **in place**, use Python 3
with NumPy and SciPy and pass the path to an Inspire CLI build. For example,
from this directory:

```sh
python3 generate.py /path/to/rizzdaw-cli
```

The script renders the native MIDI to compact 12 kHz mono compatibility WAVs.
Inspire plays the editable synth patches live at the engine rate. The drum and
transition audio is 48 kHz. No full mix is included.

The original composition, arrangement, patch designs and audio are dedicated
to the public domain under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).
Generator code: [MIT](../../../LICENSE-MIT) OR [Apache-2.0](../../../LICENSE-APACHE).
