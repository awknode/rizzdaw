# Paper Lanterns

**D minor → D major · 72 BPM · 4/4 · 36 bars · 2:00**

Open `Paper Lanterns.rizz.json` in RizzDAW Inspire with the WAVs beside it.
The piano reaches up a minor sixth, slips down a semitone, then takes the
long way home: **A–F–E–C–D**. Listen for the same gesture moving up through
the strings. At the end two of the notes change, and the spaces between
them get longer.

## Follow the score

| Bar | Time | Cue |
| ---: | ---: | --- |
| 1 | 0:00.0 | **First fold.** Soft rolled fifths under the piano call. The cellos enter low in bar 3. |
| 5 | 0:13.3 | **A single flame.** The cellos take the tune down an octave. Violas, then second violins join behind them. |
| 9 | 0:26.7 | **The crossing.** First violins answer C–A–G–E over a moving bass. Listen for the viola imitation a bar later. |
| 15 | 0:46.7 | **Reflections.** The ensemble drops away. Piano restates the figure lower over B♭; B natural briefly brightens the harmony in bar 17. |
| 19 | 1:00.0 | **Updraft.** Two violin lines overlap, with the second violins entering midway through the first phrase. |
| 23 | 1:13.3 | **Hundreds.** The high strings climb over D–B♭–A–G in the bass. The opening leap reaches F6 in bar 24 and the section crests in bar 27 (1:26.7). |
| 29 | 1:33.3 | **Drifting.** A deceptive move from A to B♭ leaves the piano exposed. The F♯ in bar 31 changes the light. |
| 33 | 1:46.7 | **Daybreak.** A–F♯–E–B–D, with a widening pause before the last D at about 1:52. Leave the last two bars for decay. |

## Inside the arrangement

| Track | What to try |
| --- | --- |
| Felt piano | Solo the audio to hear the hammer, paired beating strings and lingering pedal. |
| Velvet · resonance | Open the MIDI clips for the keyboard part. The edited **Velvet Felt** patch adds a quiet second attack and a trace of octave shimmer. |
| Violins I / Violins II | Two separately generated sections, four and three modeled players respectively, seated on opposite sides. Compare their entrances at bar 19. |
| Violas / Cellos | Three modeled violas and two modeled cellos. Follow the cellos from melody to bass support and back to the tenor register. |
| Ember · reed | Editable MIDI doubles the cellos at bar 5, then the first violins at bars 9 and 19. The edited **Ember Glow** plays an octave below the high line at bar 23. |
| Ember · basses | Editable low string-like foundation on a modified **Ember Smoke** patch. Mute it to hear how much the bass inversions change the phrase. |
| Concert hall | Shared post-fader sends feed a fully wet native Hall reverb. Open Mix Map for the volume rides. A gentle compressor and true-peak limiter finish the master. |

The acoustic parts are original synthesized phrase samples. The generator
models stiff piano strings, body resonances, bow pressure, pitch drift,
vibrato and friction. The players share small timing pushes and pulls around
the steady project clock. There are no recorded performers, external sound
libraries or plugins. The three MIDI layers play native patches; editing one
doesn't change the corresponding audio. For a fresh take on both, edit the
score in `generate.py` and regenerate.

## Rebuild in a separate directory

With Python 3, NumPy, SciPy and the Inspire CLI, from the repository root:

```sh
python3 examples/showcase/paper-lanterns/generate.py target/debug/rizzdaw-cli --out target/lanterns
target/debug/rizzdaw-cli render 'target/lanterns/Paper Lanterns.rizz.json' target/lanterns-preview.wav
target/debug/rizzdaw-cli analyze target/lanterns-preview.wav
```

The generator prints native dry MIDI backings, indexes all media with the
CLI and validates the resulting project. Without `--out` it replaces the
project and generated WAVs beside the script. Keep edits in a separate copy.

Original composition, arrangement, project and sounds:
[CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).
Generator: MIT OR Apache-2.0.
