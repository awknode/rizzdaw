# Three studio sessions

[Listen in the browser](http://daw.rizz.click/rizzdaw/showcase.html) or open
one of these `.rizz.json` files with the [Inspire preview](../../docs/inspire.md).
Keep the project together with all its WAVs. No external plugins are required.
Use **Collect and Save** to create your own version. The Windows v0.1.0 build
predates these instruments and effects.

| Session | Length | Tempo | First edit |
| --- | --- | --- | --- |
| [Gravity](gravity/README.md) | 1:53 · 68 bars | 144 BPM | Loop bars 9–16. Listen to the Subspace notes and the separate audio bends with and without the kick. |
| [Neon Cathedral](neon-cathedral/README.md) | 2:14 · 56 bars | 100 BPM | At bar 21, open Spire’s melody. Mute Lattice to isolate the effect of its octave arpeggio. |
| [Paper Lanterns](paper-lanterns/README.md) | 2:00 · 36 bars | 72 BPM | Compare the two violin sections at bar 19. Mute the Ember reed to hear how it changes the string line. |

## What you can change

Click a MIDI clip to open the notes and inspect its patch. Each session also
uses original audio: drum hits and pitch slides in Gravity, percussion and
transitions in Neon Cathedral, and modeled piano and string phrases in Paper
Lanterns. Editing a MIDI layer changes that part only. For the score and
sound generators, see the individual session folders. Work in a fresh copy
when regenerating media.

## Render a copy

From the repository root with the Inspire CLI on PATH, use fresh output paths:

```sh
rizzdaw-cli render examples/showcase/gravity/Gravity.rizz.json gravity.wav --rate 48000 --pcm24
rizzdaw-cli render "examples/showcase/neon-cathedral/Neon Cathedral.rizz.json" neon.wav --rate 48000 --pcm24
rizzdaw-cli render "examples/showcase/paper-lanterns/Paper Lanterns.rizz.json" paper.wav --rate 48000 --pcm24
```

Music, arrangements, patches and original sounds: [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).
Generator code: [MIT](../../LICENSE-MIT) or [Apache-2.0](../../LICENSE-APACHE).
