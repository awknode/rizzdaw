# Paper Satellites · Your first song in Studio

> **Requires the upcoming RizzDAW Studio 0.9.2.** The current 0.9.0 download does not include Studio or Forge. For a lesson you can play today, try [Night Market](https://daw.rizz.click/night-market.html).

Make a 16-second song in eight bars at 120 BPM. A soft chord rises under a pair of flute notes. When the chords come around again, the flute answers with a whole tune. You’ll use a mouse, three Forge instruments and a Drum Rack.

**F · G · Am · C / F · G · Am · C**

Launch `studio.exe` on Windows. In Studio, **Ctrl+8** opens **Export / output…** with **Mix + stems**. If you see **Project → Export WAV…**, you’re in Classic (`rizzdaw.exe`). Save your work before switching.

## 1. Start with Empty project

1. Turn your listening volume down. On the welcome screen, under **CREATE**, click **Empty project**. In the save dialog, choose a new writable folder and name the project `Paper Satellites.rizz`. Keep the WAV files Studio creates alongside it.
2. Look for one track, **Audio 1**, and leave the tempo at **120** beats per minute. Count four beats per bar: “one, two, three, four.” Each bar lasts two seconds.
3. Open **View → Tracks**. Select Audio 1, click **Rename…**, replace the name with **Pad** and click **Apply**. A track is a row for one instrument. A clip holds its notes.
4. Choose **View → MIDI notes** (`Ctrl+5`). Set **Bars** to **4**, then click **+ MIDI at end** once. This creates the clip at bar 1. Changing Bars alone only sets the length of the next clip.

### Read the note grid

Maximize Studio if controls are missing. Each new clip starts on **Grid 1/16**. Click **1/4** beside **Grid** for four cells per bar. The first number in **2.3** is the bar within the clip; the second is the beat. Use the time **+** to zoom in and **‹ Bar** or **Bar ›** to move along.

Higher rows play higher notes. **C4** is middle C. Use **↓ Oct** or **↑ Oct** to move by an octave, or scroll over the grid to move a few pitches. If only C labels fit, use **Keys +** where available or hold `Alt` and scroll to make the rows taller.

Click an empty cell for one grid step. For a longer note, drag horizontally from the center of the first cell to the center of the last, including both. Leave note velocity (how hard each note is struck) at the default **96**. Right-click the start of a wrong note to remove it, or undo with `Ctrl+Z`.

## 2. Stack three notes into a chord

Move down to find F3. In bar 1 drag on the F3 row from **1.1** through **1.4**. Draw the same length on A3 and C4. All three notes should start together. Repeat with the next rows of the chart.

**Check the length.** Click the start of the F3 note. One beat is 960 ticks, so a full bar is **3840**. If the bottom strip shows **=960** instead of **=3840**, click that button, type **3840** and press `Enter`.

*Pad · Grid 1/4 · one full bar per note*

| Bar | Chord | Rows to draw together |
| --- | --- | --- |
| 1 | F major | F3, A3, C4 |
| 2 | G major | G3, B3, D4 |
| 3 | A minor | E3, A3, C4 |
| 4 | C major | E3, G3, C4 |

### Give the notes a sound

With Pad selected, open **View → Browser**. Use the menu if `Ctrl+7` doesn’t work while you’re editing notes. Choose **Forge**, clear any previous search and type **Soft Focus**.

Select the preset to preview it. Check that the target says **Pad**, then click **Apply to track**. Opening the preview alone doesn’t assign the sound. In **View → Tracks**, check for **Instrument: Forge · Soft Focus** on Pad.

**Listen.** Choose **View → Arrange** (`Ctrl+1`). Use **Transport → Return to start** (`Home`), then **Transport → Play / stop** (`Space`). Expect four slow changes in eight seconds. Stop and save with `Ctrl+S`.

## 3. Put a pulse under the chords

1. In **View → Tracks**, click **+ Audio** once. Select the new row and use **Rename… → Bass → Apply**.
2. In **View → MIDI notes** choose **Bars 4 → + MIDI at end**. Set **Grid → 1/4**. Find the C2 octave with **↓ Oct**.
3. In each bar, drag the first pitch through beats 1–2 (1920 ticks). Click once on beat 3 and once on beat 4 for two shorter notes (960 ticks each). Play only one pitch at a time.

*Bass · Grid 1/4 · three notes per bar*

| Bar | Beats 1–2 | Beat 3 | Beat 4 |
| --- | --- | --- | --- |
| 1 | F2 | C2 | F2 |
| 2 | G2 | D2 | G2 |
| 3 | A2 | E2 | G2 |
| 4 | C2 | G2 | C2 |

With Bass active, open **View → Browser → Forge** again. Search for **Bowline**, select it, check the target is **Bass** and click **Apply to track**.

### Make a second section

In **View → Arrange**, find the Pad and Bass rows. Both clips can say **MIDI pattern**. Click the middle of the Pad clip once. Choose **Edit → Duplicate** (`Ctrl+D`). Click the original Bass clip and duplicate it once too. Use Arrange for this shortcut: in the note grid it duplicates selected notes.

**View → Fit song** (`Ctrl+0`) should show two adjacent clips on each row: bars 1–4 and 5–8. The second starts at bar 5, eight seconds in.

## 4. Let the flute answer

In **View → Tracks** click **+ Audio**, rename the new track **Flute** and click **Apply**. Open **MIDI notes**. This time choose **Bars 8** before pressing **+ MIDI at end** once. Set **Grid → 1/8**.

Count eight cells in each bar: **1 & 2 & 3 & 4 &**. Each cell lasts 480 ticks. Beat 2 starts at cell 3. For **5–6: D5** in bar 2, start at **2.3** and drag through the next cell, stopping before **2.4**. That makes one 960-tick note. A single number means click once. Leave all unlisted cells empty.

*Flute · Grid 1/8 · restart the cell count each bar*

| Bar | Cells: pitch |
| --- | --- |
| 1 | Rest for the whole bar |
| 2 | 5–6: D5 · 7–8: B4 |
| 3 | Rest for the whole bar |
| 4 | 5: G4 · 6: A4 · 7–8: C5 |
| 5 | 1–2: A4 · 3: C5 · 4: D5 · 5–7: C5 |
| 6 | 2: B4 · 3–4: G4 · 5–6: D5 · 7: B4 |
| 7 | 1–2: A4 · 3: C5 · 4: E5 · 5–6: D5 · 7–8: C5 |
| 8 | 1: G4 · 2: A4 · 3–6: C5 · rest on 7–8 |

Use the time **−** to zoom out until you can see the second half of the clip. Check the bar numbers before drawing the last phrase. With Flute selected, open **View → Browser → Forge**, select **Gold Finch** and click **Apply to track** for **Flute**.

**Listen from the start.** The first two flute notes arrive three seconds in. If the flute starts immediately, check that you left bar 1 empty.

## 5. Build the beat in three grids

Stop playback. Open **View → Drums** (`Ctrl+6`) and click **+ Drum Rack** once. The first clip, **Beat · Bar 1**, uses the **Pulse** preset. Under **Replace beat + kit** click **Empty** to get four silent rows. This is a drum preset, separate from the project template.

Choose **Toggle**. The 16 columns divide each beat into four steps. Beats land on 01, 05, 09 and 13. Start with column A only. Click the **100** velocity button before entering kick and snare, then **80** for hat and clap. Click each listed step once. Click again to remove a hit. With grid focus, arrows move and `Enter` toggles.

*One-bar patterns · numbers are lit steps, “none” means silence*

| Pad / velocity | A · start | B · lift | C · end |
| --- | --- | --- | --- |
| Kick / 100 | 01 09 | 01 07 09 12 | 01 07 09 |
| Snare / 100 | 05 13 | 05 13 | 05 |
| Hat / 80 | 03 07 11 15 | 03 07 11 14 15 16 | 03 07 11 |
| Clap / 80 | None | 13 | 09 |

**Find the right bar.** A, B and C are our chart labels. Copies keep the original clip name, and the **Bar 1** button refers to the single bar inside each clip. Read **At bar** for its position in the song.

1. Once A is ready, click that one drum clip in **Arrange**. Press `Ctrl+D` three times. Each copy becomes the selection. You now have four bars of A.
2. Return to **Drums**. Use **‹ Clip** or **Clip ›** if needed to reach **At bar 4**. Click **+ Variation** once. Studio varies the selected beat, appends the result at the end of the drum track and selects it. Confirm **At bar 5**. Choose **Empty** to reset the kit and generated hits, then enter B from scratch, starting at velocity **100**.
3. In **Arrange** select only the drum clip at bar 5. Duplicate twice. Back in **Drums** select bar 7, press **+ Variation** once and confirm **At bar 8**. Choose **Empty** on that clip and enter column **C**.

**Check the arrangement.** Fit the song in Arrange. From top to bottom expect 2 Pad clips, 2 Bass clips, 1 Flute clip and 8 drum clips: A A A A / B B B C. All four rows end at the start of bar 9. Save now.

## 6. Move the flute across the stereo field

Automation changes a control over time. We’ll move the melody left and right in the second half, then bring it back to the center.

1. Stop playback, choose **Transport → Return to start**, then select Flute in **View → Tracks**. Open **View → Automation**. Choose **Mixer → Pan offset**.
2. Use **At playhead** (without the plus). Press the zoom **−** until the beat labels read 1.00, 3.00, 5.00 and so on. Click **Range ›** once to start at 17.00. These labels count beats from the start of the song.
3. Click the graph at the four intersections below. Zero is halfway up. Negative values sit below the middle. Points don’t snap to beats. Drag a point while watching the tick and value below the graph. Close is fine; **−1 tick** and **+1 tick** adjust timing precisely. Select a stray point and click **Delete point**.

*Flute pan · match the ticks exactly and aim close to the pan values by dragging*

| Bar | Beat label | Tick | Pan offset |
| --- | --- | --- | --- |
| 5 | 17.00 | 15360 | 0.00 |
| 6 | 21.00 | 19200 | −0.50 |
| 7 | 25.00 | 23040 | +0.50 |
| 8 | 29.00 | 26880 | 0.00 |

Check for **Pan offset · 4**. Studio holds the first value before bar 5 and the last value from bar 8 onward, so keep both near zero. Between them, the flute glides left, then right, then back to center. The mixer’s pan control stays at its base setting.

![The Studio automation editor for the Flute track’s Mixer pan offset: a line graph with four points starting at center, dipping toward −0.50, rising toward +0.50 and returning to center, with the lane list on the left showing Pan offset with four points.](../website/preview-092/shots/approved_automation_flute_pan.png)

*The four flute pan points after saving and reopening the project*

## 7. Mix, save and reopen

Choose **View → Mixer** (`Ctrl+2`). Click the numeric volume readout on each strip, replace its value and press `Enter`. Use these starting levels in decibels (dB). Leave all pan controls centered, and turn off any lit M (mute) or S (solo) buttons.

*Starting mix · adjust after listening*

| Strip | Enter | Listen for |
| --- | --- | --- |
| Pad | -15 | Chords behind the melody |
| Bass | -10 | Distinct low notes under the kick |
| Flute | -12 | Clear answers on bars 2 and 4 |
| Drum Rack | -9 | Snare audible through the chords |
| Master | 0 | Room below the top of the meter |

1. Play all eight bars from the start with **Transport → Loop** unchecked. If a part covers the others, lower it by 2 dB and listen again. If the master clips, lower all four tracks by 3 dB and recheck.
2. Stop. Choose **File → Save** (`Ctrl+S`) and wait for **Saved project**. If saving fails, use **File → Save as…** with a fresh name before continuing.
3. Choose **File → Open…** (`Ctrl+O`) and open the saved `.rizz` file. Check the four track names, the arrangement and the four Flute pan points. Listen again from the start. Resolve missing files or silent parts before exporting.

![The Studio arrange view of the finished Paper Satellites project: Pad, Bass, Flute and Drum Rack tracks with their clips across eight bars above the four-channel mixer, with the Pad fader at −15, Bass at −10, Flute at −12, Drum Rack at −9 and master at 0 dB, and the Forge factory preset browser on the left.](../website/preview-092/shots/approved_arrangement_mix.png)

*The finished arrangement and starting mix: Pad and Bass duplicated into bars 5–8, one eight-bar flute clip, eight one-bar drum clips*

## 8. Export the mix and four stems

The mix is the song you share. A stem is one track on its own, including the silence that keeps it in time with the others. Use only Studio’s native devices here. External plugin slots prevent stem export.

![The Studio export page titled Stereo mix and stems: range choices Full song, Loop range and Clip range, format choices 32-bit float, 24-bit PCM and 16-bit PCM, the output reading 48000 Hz stereo at 16 seconds, and the Render WAV, Bounce stems and Mix + stems buttons.](../website/preview-092/shots/approved_export_mix_stems_clean.png)

*Export overview · shown here with the default 32-bit float format — this lesson selects 24-bit PCM in step 1*

1. Stop playback and choose **File → Export / output…** (`Ctrl+8`). Select **Full song** and **24-bit PCM**. Each stereo WAV should last 16 seconds (768,000 frames at 48 kHz). If the duration looks wrong, check for extra clips after bar 8.
2. Click **Mix + stems**. Choose an existing writable parent folder. Studio creates a new subfolder. If the chooser doesn’t appear, use **Enter path…** for Mix + stems, type the full path of an existing folder and confirm with **Mix + stems**.
3. Wait for the render to finish. Check the reported master peak. If you see **MASTER CLIP**, lower the master level, save and render again. If the master is silent, check mute, solo and the selected range.
4. Click **Show last export**. Look for the five WAV files below. Play the master, then each stem independently. Check that the flute stem keeps its opening silence and the final clap lands with the bass.

- `Master.wav` — stereo song
- `01 - Pad.wav` — chords
- `02 - Bass.wav` — low pulse
- `03 - Flute.wav` — melody
- `04 - Drum Rack.wav` — complete beat

**Keep the files in sync.** To remix, line up the starts of the four numbered files. Leave Master.wav out of that playback. Stems include track levels and pan, but bypass groups, returns, master effects and master gain. Keep your project folder too, so you can change the notes later.

[Back to RizzDAW](../README.md)
