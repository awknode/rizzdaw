# From a beat to a finished mix

Make a one-bar beat feel different by changing just one snare hit. Start in
**Drums** with the supplied **Side Street** pattern. You can finish in the
desktop app or use the optional terminal lesson to add chords, bass and lead.

## Make the beat your own

1. In an empty song, set the tempo to **107 BPM**. Open **Drums** below
   the playback controls. Choose **Import JSON…** and open
   `examples/afterglow/side-street.rack.json`. Import replaces the current
   beat; **Undo beat** brings it back.
2. Turn on **Repeat** and choose **Preview**. Count four beats. Each row
   plays one sound; each group of four columns is one beat. Listen for the
   softer snare just before beat three. That's a *ghost note*.

![Four drum pads aligned with their colored steps. The velocity strip underneath follows the selected pad and step.](screenshots/learn-drums.png)

*This example shows the Pulse groove. In Side Street, look for 34 on the Snare row at step 8.*

3. Right-click **Snare, step 8** to select it without switching it off.
   Choose **Accent**. Press **Preview** again to hear how the stronger hit
   changes the rhythm. Choose **Undo beat** and preview again to compare.
4. Set **Swing** from **22%** to **0%** and restart the preview. Every
   second step now falls exactly on the grid. Try returning to **22%**.

**Keyboard tip:** With the grid focused, arrows move between cells, Space
toggles a hit, **+** and **−** change its strength (velocity), and **1–4**
play the pads. Use **Stop preview** before listening to the whole song.

**Try a variation:** Each group counts **1 e & a**, then **2 e & a**,
and so on. Each number starts a beat (steps 1, 5, 9 and 13). Right-click
any step on the Hat row or use **Shift+F10**. Choose **Rotate right 1 step**
to move just the hats one sixteenth later. Step 16 wraps to step 1. Use
**Undo beat** to compare. **Copy 1–8 to 9–16** repeats the first two beats
of one row, including the rests, replacing the last two beats.

### Put the beat in the song

1. Use **Return to start** in the top bar, then **Print audio** in Drums.
   Click the new clip once. It opens Drums with that bar's saved grid.
2. Choose **Selection** to loop the selected bar. Use the top play button
   to hear the timeline. Later changes to the grid only affect new prints.
3. Use **Export JSON…** to share the editable pattern under a new name,
   or [export a WAV](studio.md#export-your-song) to share what you hear.

**Try a sampled pad:** Choose **Load slice audio…**, open
`examples/afterglow/break.wav` and change the fourth pad's sound to
**Slice 2**. Preview before printing. Share the original WAV too: the
pattern stores which slice to play, so reload the sound after reopening.

## Reproduce a beat from a terminal

This builds a fresh four-bar mix with the original pattern. To use your
variation, substitute your exported JSON path in the `beat` command.
The commands below run from the repository root with the debug binaries on
PATH. Substitute `./target/debug/rizzdaw-cli` and `./target/debug/rizzdaw`
if needed. Choose a new folder and output filenames.

```sh
rizzdaw-cli new-song Night --bars 4 --bpm 107 --root 57 --scale minor
rizzdaw-cli beat examples/afterglow/side-street.rack.json Night/Beat.wav --bpm 107
rizzdaw-cli analyze Night/Beat.wav
```

**Checkpoint:** One bar at 107 BPM lasts about **2.24 seconds**. The
[rack](../examples/afterglow/side-street.rack.json) uses 16 values per
pad. `0` is a rest and `1` through `127` are velocities. Try changing the
fourth sound to `slice:2` in a copy and supplying `--sample examples/afterglow/break.wav`.
The sample is divided into 16 equal sections, numbered from one. Sample
paths aren't embedded in the pattern.

## Fit it to the song

Use the same BPM for the song and beat. Save this as `night.recipe.json`
in the repository root. `Beat.wav` is relative to the song's folder.

```json
{
  "version": 1,
  "actions": [
    {"op":"audio", "file":"Beat.wav", "name":"Side Street", "repeat":4},
    {"op":"mix", "track":"Side Street", "volume_db":-7},
    {"op":"route", "track":"Bass", "duck_from":"Side Street", "duck_db":5}
  ]
}
```

```sh
rizzdaw-cli plan Night/Song.rizz night.recipe.json
rizzdaw-cli apply Night/Song.rizz night.recipe.json Night/Mix.rizz
rizzdaw --mix-map Night/Mix.rizz
```

1. In Mix Map, start playback. Follow the dotted line from **Side Street**
   to **Bass**. The drum hits briefly lower the bass, leaving space for the
   kick. This is called *ducking*.
2. Select **Bass** and choose **Disconnect** beside **Make space for**.
   Listen for the bass under the kick. Choose **Undo** to restore the dip.
3. Choose **Back** and click any Side Street bar. It opens Sampler because
   this recipe adds plain audio. Keep `Beat.wav` beside the song; all four
   bars share that recording. For clips that reopen Drums, see [Radio Walk](link.md).

## Listen before sharing

These commands use the saved version. Save desktop changes first if you
want them in the mix. Choose an unused output filename each time.

```sh
rizzdaw-cli render Night/Mix.rizz Night/Listen.wav --pcm24
rizzdaw-cli analyze Night/Listen.wav
```

**Checkpoint:** The unchanged four-bar mix measured **8.97 seconds**,
**−5.14 dBFS** sample peak and **−15.65 LUFS** on Linux. If the file lasts
only 2.24 seconds, check that you opened `Listen.wav` rather than `Beat.wav`.

- **Sample peak** tells you how close the loudest stored sample is to the
  digital ceiling. If the result reaches full scale, lower the mix and
  render again. A sample peak is different from an oversampled true peak.
- **RMS** describes average signal energy. A kick can have a high peak but
  low average level because there is quiet space between hits.
- **Stereo correlation** near +1 indicates similar channels. A negative
  reading is a reason to listen in mono: parts may cancel. Silence carries
  no useful stereo information.
- **Integrated LUFS** estimates perceived loudness across the programme.
  More negative numbers indicate quieter material. Very short files or
  silence can have no measured value. Compare similar songs at the same
  playback volume rather than targeting a number by itself.

See the [agent guide](agent-guide.md) for guarded file edits, and the
[design notes](pulse-design.md) for timing and measurement details.
