# Radio Walk · a song you can hand back and forth

Make a four-bar song with a moving lead, a bass that dips on the drums
and an editable drum pattern. This exercise uses the built-in sounds.
You don't need a controller, a plugin or an agent account.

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

Read the plan. The [recipe](../examples/afterglow/radio-walk.recipe.json)
stores **Breaks** as a drum draft, adds four copies of the printed WAV to
**Kit**, lowers Kit by 5 dB, connects it as a cue for Bass, and draws four
filter points for Lead. The first two steps have different jobs: `rack`
sets the project's drum draft; `audio` puts sound on the timeline. The
`rack` field **inside** `audio` identifies the pattern that made this WAV.
That lets you click any printed bar to open its own grid, even after you
change the project draft. The pattern is supplied by the author; it isn't
inferred from the filename or transcribed from audio.

## 2. Open the proposed version

```sh
rizzdaw-cli apply Radio/Song.rizz examples/afterglow/radio-walk.recipe.json Radio/Mix.rizz
rizzdaw-cli inspect Radio/Mix.rizz
rizzdaw Radio/Mix.rizz
```

Play from the start. The lead begins muffled, opens up by bar three, then
dips before the final rise. In **Mix Map**, follow the cue from Kit to Bass.
The drums trigger a reduction in bass level without feeding audio into Bass.

![The restored Breaks grid with velocities and 25 percent swing](screenshots/link-radio.png)

Click the first clip on **Kit**. In **Drums**, choose **Clear steps**, then **Undo beat**.
The four printed clips stay as they were. Try your own pattern and use
**Preview** to hear it. To put the change on the timeline, move the cursor
to the beginning, print the new bar, and mute the old Kit when comparing.
Keep the WAVs beside the project when sharing the folder.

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
