# Radio Walk · a song you can hand back and forth

Make a four-bar song with a moving lead, a bass that dips on the drums
and an editable drum pattern. This exercise uses the built-in sounds.
You don't need a controller, a plugin or an agent account.

You'll use a terminal to make two project files, then the desktop app to
compare them. `Song.rizz` is the starting point; `Mix.rizz` adds the drums
and mix changes. Keep the `Radio` folder together if you share the song.

## 1. Make a song and print the drums

Run from the release folder or repository root after building both apps.
Use the binaries on `PATH` or replace `rizzdaw-cli` and `rizzdaw` with
`./target/debug/rizzdaw-cli` and `./target/debug/rizzdaw` (`.exe` on Windows).
Start with a new folder name.

```sh
rizzdaw-cli new-song Radio --bpm 120 --bars 4 --root 57 --scale minor
rizzdaw-cli beat breaks Radio/Breaks.wav --bpm 120
rizzdaw-cli plan Radio/Song.rizz examples/afterglow/radio-walk.recipe.json
```

**Check the plan before applying it.** The [recipe](../examples/afterglow/radio-walk.recipe.json)
describes five actions. The plan lets you check the result without changing
the song. Look for three different uses of the beat:

| Recipe entry | What you'll get |
|---|---|
| `rack` action | The **Breaks** working pattern when you open **Drums**. |
| `audio` action | Four one-bar clips on **Kit**, all playing `Breaks.wav`. |
| `rack` field inside `audio` | A copy of the pattern on each bar, so clicking one reopens its grid even if you've since changed the draft. |

The other actions turn Kit down 5 dB, use it to lower Bass on drum hits
and draw four filter points on Lead. The app reads the saved pattern from
each clip; it doesn't guess the steps from the WAV.

## 2. Open the proposed version

```sh
rizzdaw-cli apply Radio/Song.rizz examples/afterglow/radio-walk.recipe.json Radio/Mix.rizz
rizzdaw-cli inspect Radio/Mix.rizz
rizzdaw Radio/Mix.rizz
```

1. Press **Space** to play. The lead starts muffled, brightens by bar three,
   then dips before the final rise. Stop and return to the start.
2. Choose **Mix Map**. Select **Bass** and check **Make space for**. You
   should see **Kit**. The drum hits briefly turn down Bass without playing
   drum audio through it. Choose **Back**.
3. Click the first **Kit** clip once. The **Drums** grid opens. Check that
   **Swing** is **25%**. Choose **Clear steps**, then **Undo beat**.

![The restored Breaks grid with velocities and 25 percent swing](screenshots/link-radio.png)

*Each number is a hit's strength. Editing these steps leaves the four audio clips intact.*

4. Click an empty clap step and choose **Preview**. To compare it with the
   original, choose **Stop preview** and click a different **Kit** bar.
   Before editing that bar, choose **Return to draft**. Your extra clap
   should reappear.
5. To keep the new version, return to the start and choose **Print audio**.
   Mute **Kit**, click the new bar and choose **Selection** to loop it.
   Use **Ctrl+Shift+S**
   to save a separate `.rizz` copy so you can still check the original mix.

**Sampler opened?** Check that you opened `Radio/Mix.rizz` and clicked
one of the four Kit clips. Importing `Breaks.wav` by itself gives you an
ordinary audio clip without the saved steps.

## 3. Review the sound

```sh
rizzdaw-cli render Radio/Mix.rizz Radio/Listen.wav --pcm24
rizzdaw-cli analyze Radio/Listen.wav
```

The mix runs eight seconds at 120 BPM. The unchanged recipe measured
−2.52 dBFS sample peak and −14.45 LUFS on the Linux preview build. Check
the peak and listen for how the kick and bass interact. See the [meter guide](pulse.md#listen-before-sharing)
for interpreting the measurements. The CLI reads the saved project: save
desktop changes first if you want to hear them in this export.

### Trade one mix change without using the terminal

1. In a copy of the mix, click the **Chords** track header. Choose
   **Ideas → Open filter** and compare the three variations. Select **F2**
   for two bars. Check where the line reaches its highest point.

![Ideas shows an upward filter curve with the two-bar variation selected between one and four bars](screenshots/link-ideas.png)

*The preview shows the proposed change. You can save the idea before applying it.*

2. Choose **Save recipe…** and use a new JSON filename. Close Ideas. The
   song still sounds the same. Send the file to someone with the same project.
3. To try it, select **Chords** in that project, choose **Ideas → Load
   recipe…** and review the curve. Choose **Apply** to hear it in the song.
   Use **Undo** to compare.

If loading fails, reselect the original track. A matching name in another
project isn't enough. Ideas loads one saved variation; the multi-action
Radio Walk recipe belongs in `plan` and `apply`.

## 4. Give an agent a clear task

> Inspect `Radio/Mix.rizz`. Keep my printed Kit unchanged. Make a second
> version with the house drum draft so I can try it in Studio. Show me the
> plan and save as `House idea.rizz`. Tell me which file to open.

Use `rizz_inspect`, `rizz_plan` and `rizz_apply` through the [local bridge](mcp.md).
The action is `{"op":"rack","rack":"house"}`. Include the revision from
inspection and choose a new output name. The two versions should still
export the same arrangement audio. For a custom pattern, pass the JSON
object from **Export JSON** as `rack` instead of the preset name. When
working with slices, load the sample separately in Studio.

## Live or saved?

The [agent guide](agent-guide.md) covers edits to a saved song. Agent Link
is for status and optional transport in an open window. The two are
independent: a new file created with `apply` doesn't replace the open
session. Open the version you intend to audition.

To share just playback status, press **Ctrl+K**, search for **Agent Link…**
and leave **Allow transport** unchecked. Choose **Start · Status only…**
and save the pairing file privately for the [local bridge](mcp.md).

![Agent Link asks for permission with Allow transport unchecked and Start · Status only available](screenshots/link-access.png)

*Status only lets a local tool check playback, tempo, sample rate and track count.*

Keep the pairing file out of the shared song folder. **Disconnect** ends
access. Enabling transport also lets a trusted tool start playback and move
the playhead without another prompt.
