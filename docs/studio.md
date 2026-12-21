# Studio · first session

This guide covers the classic app (`rizzdaw.exe`). For Rune Studio
(`studio.exe`), start with [First run](first-run.md).

For a first remix, open [Afterglow Live](../examples/afterglow/README.md)
with **Ctrl+O**. Save a copy with **Ctrl+Shift+S**. Try [changing the
melody](#make-a-melody) or [slicing the drums](#chop-the-drums), then
[export the song](#export-your-song). To start from silence instead,
use **Drums** or **MIDI Studio** below the playback controls.

**Two ways to listen:** **Preview** plays just the pattern in Studio.
Enable **Repeat** first to loop it. Preview again after each edit; you're
listening to a snapshot. **Stop preview**, then use the top play button
to hear the timeline. To get a draft onto that timeline, choose:

| Goal | Action |
|---|---|
| Change the selected synth part | **Update MIDI clip** edits the loaded clip in place. |
| Keep both melodies editable | **Synth → Add MIDI clip** creates a new track at the playhead. |
| Keep the sound exactly as played | **Print audio** writes a stereo WAV to a new track at the playhead. |

Drag the drawer's top edge or choose **Expand** for more room. **Float**
reveals the mixer below the tracks. See [Workspace](workspace.md) for
switching clips and returning to a draft.

### Make a beat

1. Open **Drums** and choose **Pulse**. Press **Preview**. Count four
   beats; each covers four columns in the grid.
2. Click an empty cell on the hat row. Preview again. Click the same cell
   to remove the new hit, or use **Undo beat**.
3. Choose **Print audio**. Click the new bar to reopen its saved steps.
   Changing these steps won't change the recorded sound. Print a second
   bar to compare. Try [Side Street](pulse.md) for a softer snare hit.

### Start with an idea

Open **MIDI Studio → Piano roll → Generate**. Choose **Chords** for notes
played together, **Arpeggio** to hear them one by one, or **Bass** for a
lower rhythmic line. The preview shows which notes will play and when.

1. Try **Arpeggio**, **Minor** and **Drift**. Set **Bars** to **4**.
   Select a numbered bar to audition its chord.
   Choose a different chord below to change just that bar.

![Arpeggio generator with bar three selected and the rising and falling notes shown across four bars](screenshots/create-generator.png)

*The highlighted column is the bar you're changing. The roll still holds your original notes.*

2. For Arpeggio or Bass, try **Swing** near 33%. It delays offbeats by about
   a third of an eighth note. Whole-bar chords have no offbeats to shift.
3. Choose **Create pattern** or **Replace … notes** to put the proposal into the
   piano roll. **Cancel** keeps your current pattern. **Undo** restores it
   after a replacement.
4. Press **Preview** to hear the applied pattern. Change individual notes
   in the roll and choose **Add MIDI clip** to put it in the song.

The [agent workflow](agent-guide.md) uses this same generator. You can open
the resulting clips here and keep editing.

### Edit a clip on the timeline

Click the body of an editable synth clip once. You'll see the full pattern,
even if the clip has been trimmed. Keep its bar count when updating a trim.
**Update MIDI clip** changes just this instance in one arrangement undo
step. For a longer variation, choose **Add MIDI clip** instead.

**Update unavailable?** Check that **Synth** is selected and only the
loaded clip is selected on the timeline. If you opened a different part
by mistake, use **Return to draft** before editing that part.

The synth follows tempo changes during timeline playback and WAV export.
Each revision also produces a backing WAV for readers that only understand
audio. Keep those files with your project. A future or unsupported pattern
can still play its backing track. **Print audio** deliberately renders
a fixed performance; use it for sampler hits or to freeze the sound.

Browsing clips leaves the song unchanged. WAV export requires
the current backing file, but not unreferenced older revisions.

### Print a CLAP instrument

Scan your trusted plugin folders first. Open a pattern, choose **Piano roll
→ Print CLAP…**, and select an instrument. The worker plays the notes
through its default patch and adds a new stereo audio track at the cursor.
Mute the original part to hear the new sound alone. Preview still uses the
built-in synth or sampler. To change the notes, edit the pattern and print
again. The print contains audio, not a persistent plugin instance.

**Print and remember patch** starts from defaults and stores the instrument's
state after printing. Save the project to keep it. **Print using saved patch**
loads that state for the matching scanned instrument. **Clear saved patch**
empties the single project slot. Use trusted projects and instruments for
recall. State support is required, with a 256 KiB project limit.

The instrument needs a native CLAP note input, no audio inputs and one
mono or stereo output. Rescan after updating a plugin. The worker is a
separate process for crash containment; use only plugins you trust.

### Change an instrument control during a print

Choose **Print CLAP… → Discover parameters** for a trusted instrument, or
**Discover saved patch parameters** for a matching trusted project patch.
Choose a named control and 1, 2, 4, 8 or 16 equal steps. For a four-bar
pattern choose four steps to set one value per bar. Each percentage holds
until the next step; selecting a different control resets the values.

![Four ascending level settings in the test instrument's print automation dialog](screenshots/link-print.png)

*With four steps over four bars, the level rises once per bar.*

**Print with automation** creates a new stereo track at the cursor. The
steps apply to this print only. Your patch stays intact. Only continuous
controls advertised as automatable are available. If none appear, use the
ordinary print button.

![The four-bar test instrument print appears below the editable lead](screenshots/live-instrument.png)

*Mute the original lead while judging the new audio track.*

## Three things you can loop

| I want to repeat… | Use |
|---|---|
| Part of the song, with all its tracks and effects | **Selection** around selected clips, or **1 / 2 / 4 / 8** bars starting at the playhead's bar. **L** toggles playback of that range. |
| A chopped beat in the sampler | **Beat loop** and the 16-step grid, then loop the Studio preview. |
| A very short sound for the length of a held note | **Loop gate** in the sampler. Listen for a jump between the end and the start; adjust the markers before adding longer notes. |

For a custom song loop, drag across the ruler. Hold **Alt** to bypass
snap. **Selection** includes the gaps between the first and last selected
clips. Looping does not stretch audio or change the length of a WAV export.

## Find a sample

1. In **Files**, choose **Choose folder…** and select `examples`.
   RizzDAW searches this folder and its subfolders.
2. Type `break afterglow` to find `afterglow/break.wav`. Click the name
   to audition the recording. Click again to stop.
3. Drag the file to the timeline or press **+** to add it at the playhead.
   Click the new clip to open it in Sampler. **Refresh** picks up new files.
   To edit a WAV first, drag it to **Sampler** in the strip, drop it into
   the open Sampler editor or right-click its name to choose a destination.

![The Files search narrows the list to break.wav with playback and import controls beside it](screenshots/live-library.png)

*The name previews the file; the plus button adds it to the song.*

Preview plays up to six seconds and is disabled in null-audio mode. Import
the full file if the preview is too large to decode. The index skips links
and stops at 10,000 audio files, 50,000 entries or 12 directory levels.
Choose a smaller subfolder if you get a partial index.

## Chop the drums

Borrow one beat from the second bar of the break to change the first bar.

1. Click a **Carbon break** clip in Afterglow. From an empty song at 120 BPM,
   use **Sampler → Open sample…** and select `examples/afterglow/break.wav`.

![Sampler below the arrangement showing break.wav with the Cuts tab selected and Region as the output](screenshots/workspace-sampler.png)

*The compact drawer groups controls under Cuts, Sound, Timing and Grid. Expand it to see them together.*

2. In **Cuts**, choose **Full sample**, set **Divisions** to **8**, then
   choose **Even cuts**. With **Slices** selected under **Sound**, play
   pads **01–08**. Each should play one beat.

![Eight equal sections of the Carbon break recording, with pad 07 selected](screenshots/learn-slices.png)

For a shorter hit, select a pad and choose **Halve slice**. This inserts a
cut at its midpoint. The source WAV stays intact. You need a free pad and
at least two frames in the selected slice.

*Choose Expand to see the waveform and the entire set of controls together.*

3. Open **Grid**, choose **Beat loop**, then **Clear grid**. Click pad
   **01** and then the first step. Place the remaining hits the same way:

   | Step (counting from the left) | 1 | 5 | 9 | 13 |
   |---|---|---|---|---|
   | Pad | 01 | 02 | **07** | 04 |

![The Beat loop grid plays pads 01, 02, 07 and 04 on the four beats](screenshots/learn-grid.png)

*Step 9 plays pad 07. That's the only change from the original first bar.*

4. Enable **Repeat**, then **Preview**. Listen to beat three. Try pad **03**
   there instead of **07** and preview again to hear the original first bar.
5. Choose **Stop preview**, move the playhead to the start and choose
   **Print audio**. Mute **Carbon break**, click the new one-bar clip and
   choose **Selection** to loop the variation against the bass.

Each grid step is a sixteenth note. A hit cuts off the previous one, so
leave gaps for long sounds. **Fill** spreads the pads across **one** bar.

**Try a different cut.** **Detect transients** replaces the cuts inside the
current trim. Raise **Sensitivity** for quieter attacks; detected peaks stay
at least 55 ms apart. Double-click to split, drag a handle to move a cut or
choose **Remove cut** to join slices. For a precise split, click once, edit
**Cursor** in source frames and choose **Add cut**. The WAV stays intact.

### Fit a loop to your tempo

Choose **Region** as the output, then select **Full sample** or a single
slice. In **Timing**, check **Source BPM** against the
pulse you hear. The percentage describes how well the attacks agree. A
quiet recording or irregular beat may have no estimate. Choose **½** or
**×2** to correct the beat unit, drag the value for a manual estimate, or
choose **Auto** to clear it.

Choose **Fit region**, set the destination length in beats and wait for
**Ready**. Pitch now changes the tuning while the selected duration stays
fixed. For example, four beats at 120 BPM last two seconds. Use **Preview**
to check the attacks, then **Print audio**. Fit applies to the region;
it does not change every slice in an existing sequence. Fits support ¼–16
beats within 80 ms–24 seconds and stretch ratios from ¼ to 4×.

![Fit region ready to render half a beat at 120 BPM](screenshots/live-fit.png)

*Wait for Ready before comparing pitches at the new length.*

## Make a melody

1. In **Afterglow Live**, click **MIDI · Glass keys**. To start in an
   empty project instead, open **MIDI Studio** and **Import**
   `examples/afterglow/glass.mid`. Import replaces the current roll.

![The Glass keys piano roll with note rectangles above a row of velocity stems](screenshots/workspace-midi.png)

*A taller stem means a stronger hit. In the compact roll, find Import and Voice under MIDI and Quantize under Edit.*

2. Draw in empty space. Drag the note body to move it or the right edge to
   resize. Right-click a note for its actions or **Alt+click** to erase it.
   Select a note in a chord before dragging
   the shared velocity stem below it. **Vel** (**New velocity** when
   expanded) affects newly drawn notes.
3. Set the grid, then choose **Quantize** to align note starts. Try the
   scale tools separately: they change pitch. Use the roll's undo controls
   to compare with the original performance.
4. Choose a **Voice** and press **Preview**. Choose **Update MIDI clip**
   for the Live clip or **Add MIDI clip** for the imported pattern.

**Play the melody with a sample:** In **Sampler → Sound**, select your
favorite slice and **Pitch map**. The root plays at the original pitch
when tuning is zero. Higher keys play faster, lower keys slower. In
**Slices** mode, successive notes starting at the root (default MIDI 60)
play successive pads. Other keys are silent. Return to **Piano roll →
Use sampler** to preview or print the mapped notes.

### Record MIDI

Enable **Keys A–K** for a computer keyboard. Play a chromatic octave with
`A W S E D F T G Y H U J K`. For hardware, choose **Scan**, then select
your MIDI input. Start **Overdub**, play through the loop and choose
**Stop take** before saving. A held note crossing the end becomes two
notes, one on each side of the seam. Undo removes the take as a unit.
**Panic** releases held keys and ends the take. Use the preview stop control
to silence audio already playing.

The recorder follows the project BPM on a monotonic clock. Starting
Overdub during preview uses the current preview position. Starting it
without preview begins at zero. A long live performance may drift relative
to the audio device clock.

## Record a take

For a first test, use headphones and record a short phrase. If the app
shows **Null audio**, restart with an audio device before recording.

1. Set the song tempo and move the playhead to the take's starting point.
   Open **Record** (**Alt+4**) to prepare a new track. Check the destination
   and start marker on the timeline. To layer audio instead, right-click the
   spot on an existing track and choose **Overdub here**. Choose a device,
   or **Refresh** to pick up a new input. If a saved input is missing,
   reconnect it and refresh, or choose another input to enable Record.
   Choose **Mono** and the channel for a microphone. **Stereo** uses the
   selected channel and its neighbor.
2. Set **Punch** to **2** bars and **Passes** to **1**. At 120 BPM you'll
   record four seconds. For manual stop, set Punch to **0**. Start with **Offset** at
   zero. If a wired loopback test shows a late recording, apply a negative
   offset. Moving the take before project zero trims its beginning.
3. Choose **Count-in → 1 bar** or **2 bars** for a lead-in. Beat one has a
   higher click. Set **Click volume** to zero for a visual count, or enable
   **During take** to keep the click going. **Cancel** during the countdown
   abandons the take. The click uses the default output even with input
   monitoring off; use headphones
   to keep it from bleeding into a microphone.

![Record audio counting down one bar before capture with the input level shown](screenshots/timeline-count.png)

*The click isn't mixed into the WAV. After an output gap, follow the visual
count: the click can skip missed beats. If output is unavailable, the count
continues visually and recording still starts on time according to the input
clock. Choose **Cancel** during the count if you need to retry.*

4. Use headphones for **Monitor this take**. The default output and input
   must run at the same rate for monitoring. Different rates disable monitoring
   for this take; the click can still play. If you already hear the input through an
   interface's direct monitor, leave software monitoring off. **Save input
   preferences** remembers the input settings; monitoring resets to off.
5. Enable **Play along** if you want backing audio.
   Choose **Record** inside the panel. Watch the take grow in the timeline.
   Click **Stop**, press **Space** during recording, or
   let the punch finish. Wait for the WAV to finish writing. On an input
   or disk error, check the reported path for a partial take before retrying.
6. The take appears as a clip on the chosen track. Choose **Send last take to sampler**
   or **Sampler → Load last take** to cut it into playable pads.

### Overdub at a particular bar

Stop the song. Right-click a clip or an empty part of its lane at the spot
you want, then choose **Overdub here**. Check **Record to** and the bar and
beat before starting. The menu remembers where you clicked, using the current
snap setting. Hold **Alt** while right-clicking to bypass snap. Choose
**Record here on new track** to use the same spot with a separate fader.

![Recording a second layer at bar 3 over Carbon break. The live trace grows to the right; the input meter is below.](screenshots/timeline-overdub.png)

The original clips stay in the song. On one track the later audio clip
normally wins the overlap. To hear both performances together, choose
**New track** and mix them independently.
Right-click an overlapping clip and choose **Open layer…** to access a
covered clip. Use **Ctrl+Z** in the arrangement to undo the addition.
After the take, the next recording defaults to a new track again.

Placement uses the chosen timeline tick and a recording offset. Separate
input and output devices can drift. Test your interface
before overdubbing and check the first transient against the grid.

![Afterglow with a recorded take and a one-bar sampler print below the original tracks](screenshots/studio-prints.png)

*Mute the recording to hear just the sliced version against the song.*

### Check the timing of a recording

With a wired or digital loopback, you can [measure two cues directly](performance.md#measure-a-fixed-delay).
To compare existing recordings instead, follow the steps below.

Use two WAVs at the same sample rate. Choose a reference with one distinct
sound in the first two seconds, then record the same cue at **Offset 0 ms**.
Keep both starts aligned and retain leading silence. Repeating clicks can
give several plausible matches.

In **Record audio → Check timing**, select the reference first and the
recorded return second. Choose **Measure delay**. A positive lag means
the take arrived late. A 600-frame delay at 48 kHz means 12.5 ms late;
the whole-millisecond control suggests moving future takes 13 ms earlier.

![Check timing reports a lag of 600 frames and suggests a negative 13 millisecond offset](screenshots/link-timing.png)

*A late return needs an earlier start. Check the sign before applying the correction.*

Choose **Use correction** to replace the manual offset or **Back to input**
to leave it alone. Save input preferences separately to keep the change.
Earlier takes stay intact. On future takes, audio shifted before the start
of the project will be trimmed. Check a fresh take after changing devices
or buffer sizes.

`rizzdaw-cli align reference.wav recorded.wav` and `rizz_align` in
[MCP](mcp.md) use the same measurement. It estimates a fixed time difference
between files, including any performance delay. Clock drift requires a
separate check over a longer recording.

### Compare consecutive takes

Choose **Punch** in bars and set **Passes** to 2–8 for multiple takes.
Setting Punch to zero selects a single recording with manual stop. You can
record up to 128 bars total. One count-in precedes the whole run. The
input continues while the writer starts each new WAV. **Play along**
repeats a pre-rendered guide with built-in effects, bypassing CLAP. To
record between specific loop edges, choose [Punch loop range](performance.md#record-a-passage).

![Two passes listed under Session takes, with the second selected and its preview and add controls below](screenshots/timeline-passes.png)

*Each pass has its own WAV. The session label helps you remember which one to keep.*

After a successful run, complete passes share one track. The last one plays
until you [pick regions from the other takes](performance.md#pick-the-best-phrases).
In **Session takes**, pick another take, give it a short label and preview its first ten seconds.
**Add as new track** puts it at the original recording position. Mute one
of the two tracks to compare them. The latest 64 takes and their labels
are listed for the current session; the WAVs remain on disk afterward.

**Interrupted?** Check **Session takes** before recording again. Look for
completed passes and any **Partial** WAV. A pass stopped early can appear
as **Short**. Preview the take, then use **Add as new track** if it's worth
keeping. If nothing appears, try **Recover takes…** in the recording panel,
then check the reported path and **Takes folder**.

## Export your song

1. Stop any preview. Play the song from the start and check for muted or
   doubled parts. Apply your MIDI edits or print your beat before exporting.
2. Choose **Project → Export WAV…**. Use **Browse…** to give the file a new
   name, for example `Afterglow-variation.wav`. Existing files aren't replaced.
3. For this example choose **48000 Hz** and **PCM24 · TPDF dither**. Use
   **Match engine** to copy the current audio rate when that is the rate
   you want. Choose **Start export** and wait for the level report. The original four bars
   should last eight seconds. [Read the meters](pulse.md#listen-before-sharing)
   and listen to the WAV from start to finish.

![A finished PCM24 export of Afterglow Mix, eight seconds long with zero samples at the limit](screenshots/learn-export.png)

*Start with the duration and peak count. Your loudness reading depends on your mix.*

The desktop exports the stereo mix from the start through the last clip,
including unsaved timeline changes. A loop selection won't shorten it.
If a part is missing, check that you can hear it with the top play button
and that the current MIDI backing WAVs are available. Save the `.rizz`
project separately to keep editing.

## What travels with the song?

- **The roll** stores up to 4,096 notes in 1–64 bars of 4/4. **Export**
  in MIDI Studio writes a type 0 Standard MIDI File. Import accepts metrical
  type 0/1 files up to 2 MiB and combines the note tracks at project tempo.
  Controllers, programs and tempo maps aren't preserved. Keep your original.
- **The sampler** stores an editable recipe. Keep the source file: the
  sampler checks its content before using it again. If it goes offline,
  restore the identical file at the recorded location and use **Retry saved
  source**. The source limit is 32 MiB and six million decoded frames at
  8–192 kHz. For long recordings, export a shorter excerpt first.
- **The timeline** plays synth clips and audio. Print a pattern to freeze it.
  Changes in the roll or sampler don't rewrite clips already printed. Use
  **Project → Collect and Save…** to gather timeline media. Keep a separate
  copy of any sampler source that isn't on the timeline.

For the timing and detection algorithms see the [design notes](studio-design.md).
For repeatable listening and hardware checks see [Studio acceptance](studio-acceptance.md).
