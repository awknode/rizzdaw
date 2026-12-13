# Factory · Ten studies

Try [Silt Radio](sessions/Silt%20Radio/Silt%20Radio%20-%20Full%20Mix.rizz.json)
for a slow pocket, [Rose Quartz](sessions/Rose%20Quartz/Rose%20Quartz%20-%20Full%20Mix.rizz.json)
for a house arrangement, or [Signal Hill](sessions/Signal%20Hill/Signal%20Hill%20-%20Full%20Mix.rizz.json)
for a faster broken beat. Each **Full Mix** has 28 bars and seven tracks. Jump
to the bridge at bar 13 to hear the hook inverted over a new progression.
Change notes in Lead or Answer, edit the drum grid, or move the two audio
layers. All projects use built-in sounds and local WAVs.

For a smaller starting point, open any **Starter**. These four-bar projects
loop drums, bass, chords and a hook. Try replacing the second drum clip with
the matching Lift kit or layering Marbles with the chords. Use **Collect and
Save** to make your own copy, or copy the whole study folder before editing.
The project JSON needs the WAV files beside it.

| Study | Style | BPM | Key |
| --- | --- | ---: | --- |
| Silt Radio | Dusty hip hop | 84 | D minor |
| Rose Quartz | Deep house | 120 | A flat major |
| Signal Hill | Liquid breaks | 168 | E minor |
| Cinder | Half time trap | 144 | G minor |
| Hammock | Island pop | 96 | F major |
| Polar Light | Ambient downtempo | 75 | A minor |
| Gold Wire | Disco funk | 112 | B flat major |
| Blue Finch | Soul swing | 90 | E flat major |
| Lift Shaft | Techno | 135 | C minor |
| Kite String | Garage | 128 | B minor |

## Catalog

[catalog.json](catalog.json) is an array of 303 entries. Paths are relative
to this directory. `tags` is a search string, `bpm` is zero for one-shots,
and `key` is empty for unpitched material. Flats use `b`, minor uses `m`.

| Category | Count | Content |
| --- | ---: | --- |
| Samples | 200 | Twenty short voices per study: drums, tuned strikes, keys, bass, chords and effects. Mono 44.1 kHz PCM16. |
| Kits | 20 | Pocket and Lift: two-bar v2 racks with eight synthesized pads each, pitch, decay, pan, ghost notes, shifted backbeats, rolls and seeded probability. No sample bank needed. |
| MIDI | 50 | Bass, Chords, Lead, Arp and Answer for each study. Four-bar standard MIDI files, type 0 at 960 PPQ. Set the host tempo when importing notes. |
| Loops | 20 | Marbles (four-bar mallet arpeggio) and Skins (two-bar tuned percussion). Mono 24 kHz PCM16, tempo and key in the catalog and filename. |
| Templates | 10 | Editable starters, one per study. |
| Songs | 3 | Full arrangements with named sections and a coda. |

The other WAVs under `sessions/` are required project media. Editable synth
patterns have compact 16 kHz mono backing prints; the engine plays the notes
live. Drum clips play 32 kHz mono prints of the CLI rack render. The stored
grid retains its pan settings for stereo re-rendering. Clips reuse the same
files across repeats and between a starter and its full mix.

## License and provenance

The original sounds, scores, MIDI files, racks, catalog and projects in this
directory are released under [CC0 1.0 Universal](https://creativecommons.org/publicdomain/zero/1.0/)
(`CC0-1.0`). You may use, change, redistribute and release music with them,
including commercially, without attribution. The Python source uses the
repository's `MIT OR Apache-2.0` license. There are no external recordings,
samples, sound libraries or plugins. `sound.py` builds the audio from
oscillators, decaying resonances, filtered seeded noise and envelopes;
`score.py` defines the original music and synthesized drum racks.

## Rebuild or verify

Playback needs no Python environment. For generation use the matching
RizzDAW CLI and Python with NumPy and SciPy. The checked-in build used
Linux x86-64, Python 3.13, NumPy 2.4.2 and SciPy 1.15.3. Run from the repo root:

```sh
cargo build --locked -p rizzdaw-cli
python3 -B examples/factory/generate.py target/debug/rizzdaw-cli --check --render
```

`--check` regenerates in a temporary directory and compares every generated
file byte for byte. Omit `--check` to write the assets (back up edits first).
Generation fixes seeds, UUIDs, dates and ordering, renders all kits with
`beat`, probes media and computes hashes with `apply`, then runs `validate`
and `inspect` on every project. It checks catalog counts, distinct files and
size limits. `--render` additionally renders each project and checks its peak.
Use matching tool versions for byte comparisons: changes to the DSP or math
libraries may affect PCM rounding and therefore project hashes.
