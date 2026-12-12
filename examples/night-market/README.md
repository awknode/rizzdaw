# Night Market · F♯ minor · 120 BPM

Open **Night Market.rizz.json** in RizzDAW and press **Space**. Keep all
38 WAVs beside the project, including the dry prints of the live synths.
No plugins, sample packs or Python installation needed for playback.

![Night Market playing on a nine-track timeline](../../docs/screenshots/night-market.png)

## Follow the call

Listen for three notes climbing up the first track: E, F♯, C♯. The first
time, the melody stops there. The next time it falls back through B and A
to F♯. A lower voice finishes the phrase from the other side of the mix.

| Time | Bars | Listen for |
| --- | --- | --- |
| 0:00 | 1–4 | **First light**. Staggered keys and a hollow pickup, then the first steps of the beat. |
| 0:08 | 5–12 | **Lantern call**. The full hook over Dmaj9 → E6/9 → F♯m9 → C♯m7. The second pass climbs higher and turns to C♯7. |
| 0:24 | 13–16 | **Quiet crossing**. Kick drops out, chords start on Bm9, then a snare roll gives way to a short rest. |
| 0:32 | 17–24 | **Two voices**. The original call returns with a harmony underneath, straighter kicks and a brighter top. **Last train** takes it up to F♯5. |
| 0:48 | 25–28 | **Lights out**. The hollow tone comes back, the bass settles on F♯ and the room fades by 0:56. |

## Take it apart

Save a copy first. Click once inside a clip, away from its edges.

* **Lanterns → Lantern call** (bar 5) opens the piano roll. Drop the third
  note from C♯5 to A4. Choose **Update MIDI clip** and compare the smaller
  jump with the untouched return at bar 17. The echo follows your edit.
* **Night bus → Arcade** (bar 5) opens Drums. Compare the kick row with
  **Side step** one bar later. Try removing the seventh step in Arcade.
  **Preview** auditions the pattern. Printing adds a new track at the
  cursor; mute the original beat to compare. Each bar stores its own grid.
* **Glass canopy → Glass tide** (bar 1) opens Sampler. The bright strikes
  over the drifting strings make useful chop points. Try the first two
  seconds as a single pad, then shorten it until only the first strike remains.
* In **Mix Map**, follow Night bus to Midnight sub and Glass canopy.
  They duck to let the beat through. Turn down **Afterimage** to hear how
  much of the lead's rhythm comes from the eighth-note echo. **Arcade room**
  is a separate return for the keys, canopy and percussion.

The loop range is set to bars 5–12 and starts disabled. For more on the
editors, see [Workspace](../../docs/workspace.md).

![Lantern call open in the piano roll, showing its opening three notes](../../docs/screenshots/night-roll.png)

*Watch the first three note rectangles climb. The third is the C♯5 you can lower to A4.*

## Reproduce the session

From this directory, with `rizzdaw-cli` on your path, choose a new output WAV:

```sh
rizzdaw-cli validate 'Night Market.rizz.json'
rizzdaw-cli render 'Night Market.rizz.json' night.wav
rizzdaw-cli analyze night.wav
```

The unedited stereo render at 48 kHz has 2,688,000 frames, −15.53 LUFS
integrated, −1.97 dBFS sample peak and zero clipped samples. A separate
oversampled true-peak check measured −2.0 dBTP.

To regenerate the project and media in a **new** directory, use Python 3
with NumPy and SciPy (tested with NumPy 2.4.2 and SciPy 1.15.3 on Linux):

```sh
python3 compose.py "$(command -v rizzdaw-cli)" rebuilt
```

`compose.py` contains the score, mix and sound design. It synthesizes
detuned string partials, phase-modulated tines, filtered noise, claps and
room tails with a fixed seed. The CLI prints each unique drum pattern and
hashes the media. Stable IDs let two runs on the same setup produce the
same files. The arrangement plays 28 live MIDI clips, 24 drum bars and
18 texture clips through seven source tracks and two effects returns.

**Credits and license:** Original composition, programming, synthesized
sounds and mix for RizzDAW by the RizzDAW project. The score, generator,
project and recordings are distributed under [MIT](../../LICENSE-MIT) or
[Apache-2.0](../../LICENSE-APACHE), at your option.
