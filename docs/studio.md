# Studio · first session

The strip under the transport opens **MIDI Studio**, **Sampler** and
**Record**. You can find them by name with **Ctrl+K**. The instructions
below use the [Afterglow project](../examples/afterglow/README.md), but
the sampler also has a built-in **Demo** you can try in an empty session.

**Preview** plays a snapshot of the current pattern. Choose **Repeat**
before starting it for continuous playback. Stop and start again to hear
your edits. **Print to Arrange** writes a new stereo WAV and places it on a
new track at the arrangement cursor. With the synth selected you can also
keep the notes editable. Close Studio to mix or export the song.

### Edit a clip on the timeline

Use **Piano roll → Synth → Add MIDI clip** to put the current pattern at
the arrangement cursor. Select the resulting clip or one of its duplicates
and click **Load selected MIDI** to bring its notes back into the roll.
**Update MIDI clip** commits your changes in one arrangement undo step.
Keep the same bar count when editing an already trimmed clip. Use **Add MIDI
clip** to make a different length variation on another track.

The synth follows tempo changes during timeline playback and WAV export.
Each revision also produces a backing WAV for readers that only understand
audio. Keep those files with your project. A future or unsupported pattern
can still play its backing track. **Print to Arrange** deliberately renders
a fixed performance; use it for sampler hits or to freeze the sound.

## Three things you can loop

| I want to repeat… | Use |
|---|---|
| Part of the song, with all its tracks and effects | **Selection** around selected clips, or **1 / 2 / 4 / 8** bars starting at the playhead's bar. **L** toggles playback of that range. |
| A chopped beat in the sampler | **Beat loop** and the 16-step grid, then loop the Studio preview. |
| A very short sound for the length of a held note | **Loop gate** in the sampler. Listen for a jump between the end and the start; adjust the markers before adding longer notes. |

For a custom song loop, drag across the ruler. Hold **Alt** to bypass
snap. **Selection** includes the gaps between the first and last selected
clips. Looping does not stretch audio or change the length of a WAV export.

## Chop the drums

![A recorded take with 16 detected regions and a filled beat grid](screenshots/studio-sampler.png)

1. Open **Sampler → Open sample…** and choose `examples/afterglow/break.wav`.
   This break contains two bars at 120 BPM. Select **Full sample** to start
   over if you're already editing a region.
2. Set **Divisions** to **8** and choose **Even cuts**. Play pads 01–08.
   Each is one beat. Choose **Region** to hear one slice at its tuned length.
3. Try **Detect transients** instead. This replaces the cuts inside the
   current trim. Increase **Sensitivity** for quieter hits. The detector
   keeps peaks at least 55 ms apart. Use your ears for flams and ghost notes.
4. Double-click the waveform to split. For precise placement, click once,
   edit **Cursor** in source frames and choose **Add cut**. Drag the small
   handles to move boundaries. **Remove cut** joins neighboring slices.
5. Select **Beat loop**. Each column is a sixteenth. Choose a pad and click
   a step to place it. A hit cuts off the previous voice, so leave empty
   steps where a tail should ring. **Fill** spreads the pads over **one**
   bar; it doesn't fit a two-bar recording back to its original tempo.

Try this variation: with eight even cuts, choose **Clear grid**, then
place pads **01, 02, 07, 04** on steps **1, 5, 9, 13**. You have replaced
the third beat of the first bar with the third beat of the second bar.

To start from an existing clip, select it on the timeline, open Sampler
and choose **Load selected clip · whole source**. This loads the underlying
audio file, including material outside the current timeline trim.

## Make a melody

![Two-bar, twelve-note pattern with a velocity lane](screenshots/studio-roll.png)

1. In **MIDI Studio**, use **Import** on `examples/afterglow/glass.mid`.
   This replaces the current roll. The lead has 19 notes. Mute **Glass keys**
   on the timeline to compare your performance without doubling the part.
2. Draw in empty space. Drag the note body to move it or the right edge to
   resize. Right-click to erase. Select a note in a chord before dragging
   the shared velocity stem below it. **New velocity** affects newly drawn notes.
3. Set the grid, then choose **Quantize** to align note starts. Try the
   scale tools separately: they change pitch. Use the roll's undo controls
   to compare with the original performance.
4. Try a built-in synth tone. To use the sampler instead, first select your
   favorite slice and **Pitch map**. The root plays at the original pitch
   when tuning is zero. Higher keys play the audio faster and lower keys
   play it slower. In **Slices** mode, successive notes starting at the
   root (default MIDI 60) address successive pads. Other keys are silent.
   Return to **Piano roll → Use sampler** to hear or print the mapped notes.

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

1. Set the song tempo and move the playhead to the take's starting point.
   Open **Record**. Choose a device, or **Refresh** to pick up a new input.
   Choose **Mono** and the channel for a microphone. **Stereo** uses the
   selected channel and its neighbor.
2. Set **Punch length** to **0** for manual stop or choose a fixed number
   of bars. Two bars at 120 BPM last four seconds. Start with **Offset** at
   zero. If a wired loopback test shows a late recording, apply a negative
   offset. Moving the take before project zero trims its beginning.
3. Use headphones for **Monitor this take**. The default output and input
   must run at the same rate. If you already hear the input through an
   interface's direct monitor, leave software monitoring off. **Save input
   preferences** remembers the input settings; monitoring resets to off.
4. Enable **Play arrangement on capture start** if you want backing audio.
   Choose **Record** inside the panel. Watch the meter, then **Stop** or
   let the punch finish. Wait for the WAV to finish writing. On an input
   or disk error, check the reported path for a partial take before retrying.
5. The take appears on a new audio track. Choose **Send take to sampler**
   or use **Load last take** in Sampler to cut it into playable pads.

Placement uses the chosen timeline tick and a manual offset. Starting the
input stream and starting playback aren't sample-locked. Test your interface
before overdubbing and check the first transient against the grid.

![Afterglow with a recorded take and a one-bar sampler print below the original tracks](screenshots/studio-prints.png)

## What travels with the song?

- **The roll** stores up to 4,096 notes in 1–16 bars of 4/4. **Export**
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
